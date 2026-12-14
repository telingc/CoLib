use crate::db::{Db, MemberRecord};
use anyhow::{bail, Context, Result};
use chrono::{Duration, NaiveDate, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DocFrontmatter {
    #[serde(default)]
    pub title: String,
    #[serde(default, rename = "type")]
    pub doc_type: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub contributors: Vec<String>,
    #[serde(default)]
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    pub path: String,
    pub slug: String,
    pub title: String,
    pub doc_type: String,
    pub links: Vec<String>,
    pub backlinks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphData {
    pub generated_at: String,
    pub nodes: Vec<GraphNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BountyEntry {
    pub id: String,
    pub status: String,
    pub author_id: String,
    pub solved_by: Option<String>,
    pub title: String,
    pub citation: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogChapter {
    pub num: u32,
    pub title: String,
    pub start_page: u32,
    pub end_page: u32,
    pub status: String,
    pub concepts_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookSummary {
    pub id: String,
    pub title: String,
    pub uploader_id: String,
    pub pages: u32,
    pub kind: String,
    pub done_chapters: usize,
    pub total_chapters: usize,
    pub readers: Vec<String>,
    pub next_chapter: Option<CatalogChapter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardMember {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub light_color: String,
    pub dark_color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapEntry {
    pub member_id: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeatmapDay {
    pub date: String,
    pub entries: Vec<HeatmapEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatestReceipt {
    pub commit_hash: String,
    pub member_id: String,
    pub text: String,
    pub reverted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardData {
    pub today: String,
    pub streak: usize,
    pub members: Vec<DashboardMember>,
    pub heatmap: Vec<HeatmapDay>,
    pub bounties: Vec<BountyEntry>,
    pub books: Vec<BookSummary>,
    pub latest_receipt: Option<LatestReceipt>,
}

#[derive(Debug, Clone)]
pub struct ParsedChunk {
    pub heading: String,
    pub page_anchor: Option<u32>,
    pub content: String,
}

pub const DEFAULT_SCHEMA_MD: &str = r#"# CoLib 图书管理员规范（SCHEMA.md）

## 1. 核心原则
- `raw/` 下的成员原始笔记与讲义 **绝对只读**，严禁修改或删除。
- `wiki/` 是唯一共享知识区；所有概念页必须可溯源，不能把成员猜想和教材定理混为一谈。
- 当两位成员观点或推导路线有分歧时，禁止强行抹平，必须保留在 `## 不同视角与待讨论` 并引用各自 `sources/`。

## 2. 双层引证格式
- **馆藏权威出处**：`[《书名》§章节, p.页码]`（例如 `[《Griffiths 4e》§2.3.1, p.81]`）
- **小组共学理解**：`[@成员id, YYYY-MM-DD · [[sources/xxx]]]`

## 3. 悬赏墙（OPEN_QUESTIONS.md）
- 成员投递的问题或发现的概念冲突会自动编号为 `Q-NNN` 上墙。
- 后续投稿若解决对应悬赏，应把条目移至已解决并标明揭榜成员。
"#;

pub fn normalize_rel_path(p: &Path) -> String {
    p.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub fn safe_vault_path(vault_dir: &Path, rel: &str) -> Result<PathBuf> {
    let trimmed = rel.trim().trim_start_matches(['/', '\\']);
    if trimmed.is_empty() {
        bail!("relative path must not be empty");
    }
    let rel_path = Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(s) => clean.push(s),
            Component::CurDir => {}
            _ => bail!("invalid path component in '{rel}'"),
        }
    }
    if clean.as_os_str().is_empty() {
        bail!("invalid path '{rel}'");
    }
    Ok(vault_dir.join(clean))
}

pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if ch.is_alphanumeric() {
            // Keep Unicode/CJK letters cleanly so Chinese titles produce readable slugs
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        let mut h = Sha256::new();
        h.update(input.as_bytes());
        format!("note-{}", &hex::encode(h.finalize())[..8])
    } else {
        trimmed.chars().take(64).collect()
    }
}

pub fn content_sha256(text: &str) -> String {
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    hex::encode(h.finalize())
}

pub fn init_vault(vault_dir: &Path) -> Result<()> {
    let dirs = [
        vault_dir.join("raw"),
        vault_dir.join("library").join("books"),
        vault_dir.join("wiki").join("sources"),
        vault_dir.join("wiki").join("concepts"),
        vault_dir.join("wiki").join("topics"),
        vault_dir.join("wiki").join("maintenance"),
    ];
    for d in &dirs {
        fs::create_dir_all(d)?;
    }

    write_if_missing(&vault_dir.join("SCHEMA.md"), DEFAULT_SCHEMA_MD)?;
    write_if_missing(&vault_dir.join("INDEX.md"), "# CoLib 知识库总目录\n\n_暂无概念页。_\n")?;
    write_if_missing(&vault_dir.join("LOG.md"), "# CoLib 变更日志\n\n")?;
    write_if_missing(
        &vault_dir.join("library").join("SHELF.md"),
        "# CoLib 图书馆书架\n\n_暂无馆藏教材或讲义。_\n",
    )?;
    write_if_missing(
        &vault_dir.join("wiki").join("OPEN_QUESTIONS.md"),
        "# 悬赏墙 Open Questions\n\n## 待解\n\n## 已解决\n",
    )?;
    write_if_missing(
        &vault_dir.join("graph.json"),
        "{\n  \"generated_at\": \"\",\n  \"nodes\": []\n}\n",
    )?;
    write_if_missing(
        &vault_dir.join("dashboard-data.json"),
        "{\n  \"today\": \"\",\n  \"streak\": 0,\n  \"members\": [],\n  \"heatmap\": [],\n  \"bounties\": [],\n  \"books\": [],\n  \"latest_receipt\": null\n}\n",
    )?;
    Ok(())
}

fn write_if_missing(path: &Path, content: &str) -> Result<()> {
    if !path.exists() {
        fs::write(path, content)?;
    }
    Ok(())
}

pub fn parse_frontmatter(raw: &str) -> (DocFrontmatter, &str) {
    let normalized = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if let Some(rest) = normalized.strip_prefix("---\n").or_else(|| normalized.strip_prefix("---\r\n")) {
        if let Some(end_idx) = rest.find("\n---") {
            let yaml_part = &rest[..end_idx];
            let after = &rest[end_idx + 4..];
            let body = after.strip_prefix('\r').unwrap_or(after);
            let body = body.strip_prefix('\n').unwrap_or(body);
            if let Ok(fm) = serde_yaml::from_str::<DocFrontmatter>(yaml_part) {
                return (fm, body);
            }
        }
    }
    (DocFrontmatter::default(), normalized)
}

pub fn render_with_frontmatter(fm: &DocFrontmatter, body: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(fm)?;
    let yaml = yaml.trim_start_matches("---\n").trim();
    Ok(format!("---\n{yaml}\n---\n\n{}\n", body.trim()))
}

pub fn extract_title(fm: &DocFrontmatter, body: &str, fallback_path: &str) -> String {
    if !fm.title.trim().is_empty() {
        return fm.title.trim().to_string();
    }
    for line in body.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("# ") {
            let title = h.trim();
            if !title.is_empty() {
                return title.to_string();
            }
        }
    }
    Path::new(fallback_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| fallback_path.to_string())
}

pub fn extract_wikilinks(text: &str) -> Vec<String> {
    let re = Regex::new(r"\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|[^\]]+)?\]\]").unwrap();
    let mut seen = BTreeSet::new();
    for cap in re.captures_iter(text) {
        let target = cap[1].trim().to_string();
        if !target.is_empty() {
            seen.insert(target);
        }
    }
    seen.into_iter().collect()
}

pub fn split_markdown_chunks(body: &str, doc_title: &str) -> Vec<ParsedChunk> {
    let page_re = Regex::new(r"<!--\s*p\.(\d+)\s*-->").unwrap();
    let mut chunks = Vec::new();
    let mut current_heading = doc_title.to_string();
    let mut current_page: Option<u32> = None;
    let mut current_lines: Vec<String> = Vec::new();

    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(cap) = page_re.captures(trimmed) {
            if let Ok(p) = cap[1].parse::<u32>() {
                current_page = Some(p);
            }
        }

        let is_heading = trimmed.starts_with("## ") || trimmed.starts_with("### ");
        if is_heading {
            let text = current_lines.join("\n").trim().to_string();
            if !text.is_empty() {
                chunks.push(ParsedChunk {
                    heading: current_heading.clone(),
                    page_anchor: current_page,
                    content: text,
                });
            }
            current_heading = trimmed.trim_start_matches('#').trim().to_string();
            current_lines.clear();
        } else {
            current_lines.push(line.to_string());
        }
    }

    let tail = current_lines.join("\n").trim().to_string();
    if !tail.is_empty() {
        chunks.push(ParsedChunk {
            heading: current_heading,
            page_anchor: current_page,
            content: tail,
        });
    }

    if chunks.is_empty() {
        chunks.push(ParsedChunk {
            heading: doc_title.to_string(),
            page_anchor: current_page,
            content: body.trim().to_string(),
        });
    }

    chunks
}

pub fn append_log_entry(
    vault_dir: &Path,
    timestamp: &str,
    member_id: &str,
    job_id: &str,
    summary: &str,
) -> Result<()> {
    let log_path = vault_dir.join("LOG.md");
    let mut existing = if log_path.exists() {
        fs::read_to_string(&log_path)?
    } else {
        "# CoLib 变更日志\n\n".to_string()
    };
    if !existing.ends_with('\n') {
        existing.push('\n');
    }
    existing.push_str(&format!(
        "- `{timestamp}` **@{member_id}** (`{job_id}`): {summary}\n"
    ));
    fs::write(log_path, existing)?;
    Ok(())
}

pub fn parse_open_questions(vault_dir: &Path) -> Result<Vec<BountyEntry>> {
    let path = vault_dir.join("wiki").join("OPEN_QUESTIONS.md");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(path)?;
    // Format: - [ ] **Q-001** | @member | 2026-12-14 | citation | title
    // or      - [x] **Q-001** | @member | 2026-12-14 | solved:@solver | citation | title
    let line_re = Regex::new(r"^- \[( |x|X)\] \*\*(Q-\d+)\*\* \| (.+)$").unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(cap) = line_re.captures(trimmed) {
            let checked = &cap[1] != " ";
            let id = cap[2].to_string();
            let parts: Vec<&str> = cap[3].split('|').map(str::trim).collect();
            if parts.len() >= 4 {
                let author_id = parts[0].trim_start_matches('@').to_string();
                let created_at = parts[1].to_string();
                let mut solved_by = None;
                let (citation, title) = if checked && parts.len() >= 5 && parts[2].starts_with("solved:") {
                    solved_by = Some(parts[2].trim_start_matches("solved:").trim_start_matches('@').to_string());
                    (parts[3].to_string(), parts[4..].join(" | "))
                } else {
                    (parts[2].to_string(), parts[3..].join(" | "))
                };
                out.push(BountyEntry {
                    id,
                    status: if checked { "solved" } else { "open" }.to_string(),
                    author_id,
                    solved_by,
                    title,
                    citation,
                    created_at,
                });
            }
        }
    }
    Ok(out)
}

pub fn next_bounty_id(bounties: &[BountyEntry]) -> String {
    let max_num = bounties
        .iter()
        .filter_map(|b| b.id.strip_prefix("Q-")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("Q-{:03}", max_num + 1)
}

pub fn write_open_questions(vault_dir: &Path, bounties: &[BountyEntry]) -> Result<()> {
    let mut open_lines = Vec::new();
    let mut solved_lines = Vec::new();
    for b in bounties {
        if b.status == "solved" {
            let solver = b.solved_by.as_deref().unwrap_or(&b.author_id);
            solved_lines.push(format!(
                "- [x] **{}** | @{} | {} | solved:@{} | {} | {}",
                b.id, b.author_id, b.created_at, solver, b.citation, b.title
            ));
        } else {
            open_lines.push(format!(
                "- [ ] **{}** | @{} | {} | {} | {}",
                b.id, b.author_id, b.created_at, b.citation, b.title
            ));
        }
    }

    let mut content = String::from("# 悬赏墙 Open Questions\n\n## 待解\n\n");
    for l in &open_lines {
        content.push_str(l);
        content.push('\n');
    }
    content.push_str("\n## 已解决\n\n");
    for l in &solved_lines {
        content.push_str(l);
        content.push('\n');
    }
    fs::write(vault_dir.join("wiki").join("OPEN_QUESTIONS.md"), content)?;
    Ok(())
}

pub fn add_bounty(
    vault_dir: &Path,
    author_id: &str,
    title: &str,
    citation: &str,
) -> Result<BountyEntry> {
    let mut all = parse_open_questions(vault_dir)?;
    let entry = BountyEntry {
        id: next_bounty_id(&all),
        status: "open".to_string(),
        author_id: author_id.to_string(),
        solved_by: None,
        title: title.replace('\n', " ").trim().to_string(),
        citation: if citation.trim().is_empty() {
            "待关联出处".to_string()
        } else {
            citation.trim().to_string()
        },
        created_at: Utc::now().format("%Y-%m-%d").to_string(),
    };
    all.insert(0, entry.clone());
    write_open_questions(vault_dir, &all)?;
    Ok(entry)
}

pub fn solve_bounty(vault_dir: &Path, bounty_id: &str, solver_id: &str) -> Result<bool> {
    let mut all = parse_open_questions(vault_dir)?;
    let mut changed = false;
    for b in &mut all {
        if b.id.eq_ignore_ascii_case(bounty_id) && b.status != "solved" {
            b.status = "solved".to_string();
            b.solved_by = Some(solver_id.to_string());
            changed = true;
        }
    }
    if changed {
        write_open_questions(vault_dir, &all)?;
    }
    Ok(changed)
}

pub fn write_book_catalog(
    vault_dir: &Path,
    slug: &str,
    title: &str,
    uploader_id: &str,
    pages: u32,
    kind: &str,
    chapters: &[CatalogChapter],
) -> Result<PathBuf> {
    let book_dir = vault_dir.join("library").join("books").join(slug);
    fs::create_dir_all(book_dir.join("chapters"))?;

    let mut md = format!(
        "---\ntitle: \"{}\"\ntype: book_catalog\nuploader: \"{}\"\npages: {}\nkind: \"{}\"\nupdated: \"{}\"\n---\n\n# {}\n\n- 上传者：@{}\n- 总页数：{}\n- 类型：{}\n\n## 章节目录\n\n| Ch | 章节 | 页码 | 状态 | 提炼概念数 |\n| --- | --- | --- | --- | --- |\n",
        title.replace('"', "\\\""),
        uploader_id,
        pages,
        kind,
        Utc::now().format("%Y-%m-%d"),
        title,
        uploader_id,
        pages,
        kind
    );
    for ch in chapters {
        md.push_str(&format!(
            "| {} | {} | pp. {}-{} | {} | {} |\n",
            ch.num,
            ch.title.replace('|', "/"),
            ch.start_page,
            ch.end_page,
            ch.status,
            ch.concepts_count
        ));
    }
    let catalog_path = book_dir.join("CATALOG.md");
    fs::write(&catalog_path, md)?;
    Ok(catalog_path)
}

pub fn parse_book_catalog(catalog_path: &Path) -> Result<Option<BookSummary>> {
    if !catalog_path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(catalog_path)?;
    let (fm, body) = parse_frontmatter(&text);
    let slug = catalog_path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut uploader_id = fm.contributors.first().cloned().unwrap_or_default();
    let mut pages = 0u32;
    let mut kind = "textbook".to_string();
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("uploader:") {
            uploader_id = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = t.strip_prefix("pages:") {
            pages = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = t.strip_prefix("kind:") {
            kind = v.trim().trim_matches('"').to_string();
        }
    }

    let row_re = Regex::new(r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*pp\.\s*(\d+)-(\d+)\s*\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|$").unwrap();
    let mut chapters = Vec::new();
    for line in body.lines() {
        if let Some(cap) = row_re.captures(line.trim()) {
            chapters.push(CatalogChapter {
                num: cap[1].parse().unwrap_or(1),
                title: cap[2].trim().to_string(),
                start_page: cap[3].parse().unwrap_or(1),
                end_page: cap[4].parse().unwrap_or(1),
                status: cap[5].trim().to_string(),
                concepts_count: cap[6].parse().unwrap_or(0),
            });
        }
    }

    let done_chapters = chapters.iter().filter(|c| c.status == "integrated").count();
    let next_chapter = chapters.iter().find(|c| c.status != "integrated").cloned();
    let mut readers = Vec::new();
    if !uploader_id.is_empty() {
        readers.push(uploader_id.clone());
    }
    for c in &fm.contributors {
        if !readers.contains(c) {
            readers.push(c.clone());
        }
    }

    Ok(Some(BookSummary {
        id: slug.clone(),
        title: extract_title(&fm, body, &slug),
        uploader_id,
        pages,
        kind,
        done_chapters,
        total_chapters: chapters.len(),
        readers,
        next_chapter,
    }))
}

pub fn update_catalog_chapter_status(
    catalog_path: &Path,
    chapter_num: u32,
    new_status: &str,
    concepts_count: u32,
    reader_id: Option<&str>,
) -> Result<Option<CatalogChapter>> {
    let text = fs::read_to_string(catalog_path)?;
    let (fm, body) = parse_frontmatter(&text);
    let mut uploader_id = String::new();
    let mut pages = 0u32;
    let mut kind = "textbook".to_string();
    for line in text.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("uploader:") {
            uploader_id = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = t.strip_prefix("pages:") {
            pages = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = t.strip_prefix("kind:") {
            kind = v.trim().trim_matches('"').to_string();
        }
    }

    let row_re = Regex::new(r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*pp\.\s*(\d+)-(\d+)\s*\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|$").unwrap();
    let mut chapters = Vec::new();
    let mut matched = None;
    for line in body.lines() {
        if let Some(cap) = row_re.captures(line.trim()) {
            let mut ch = CatalogChapter {
                num: cap[1].parse().unwrap_or(1),
                title: cap[2].trim().to_string(),
                start_page: cap[3].parse().unwrap_or(1),
                end_page: cap[4].parse().unwrap_or(1),
                status: cap[5].trim().to_string(),
                concepts_count: cap[6].parse().unwrap_or(0),
            };
            if ch.num == chapter_num {
                ch.status = new_status.to_string();
                ch.concepts_count = concepts_count;
                matched = Some(ch.clone());
            }
            chapters.push(ch);
        }
    }

    if matched.is_some() {
        let slug = catalog_path
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = extract_title(&fm, body, &slug);
        let mut readers = fm.contributors.clone();
        if let Some(r) = reader_id {
            if !readers.iter().any(|x| x == r) {
                readers.push(r.to_string());
            }
        }
        let mut md = format!(
            "---\ntitle: \"{}\"\ntype: book_catalog\nuploader: \"{}\"\npages: {}\nkind: \"{}\"\ncontributors: [{}]\nupdated: \"{}\"\n---\n\n# {}\n\n- 上传者：@{}\n- 总页数：{}\n- 类型：{}\n\n## 章节目录\n\n| Ch | 章节 | 页码 | 状态 | 提炼概念数 |\n| --- | --- | --- | --- | --- |\n",
            title.replace('"', "\\\""),
            uploader_id,
            pages,
            kind,
            readers.iter().map(|r| format!("\"{r}\"")).collect::<Vec<_>>().join(", "),
            Utc::now().format("%Y-%m-%d"),
            title,
            uploader_id,
            pages,
            kind
        );
        for ch in &chapters {
            md.push_str(&format!(
                "| {} | {} | pp. {}-{} | {} | {} |\n",
                ch.num,
                ch.title.replace('|', "/"),
                ch.start_page,
                ch.end_page,
                ch.status,
                ch.concepts_count
            ));
        }
        fs::write(catalog_path, md)?;
    }
    Ok(matched)
}

pub fn rebuild_derived_files(vault_dir: &Path, db: &Db) -> Result<DashboardData> {
    // 1. Scan wiki pages to build INDEX.md & graph.json
    let wiki_dir = vault_dir.join("wiki");
    let mut wiki_items: Vec<(String, DocFrontmatter, String, Vec<String>)> = Vec::new();

    if wiki_dir.exists() {
        for entry in WalkDir::new(&wiki_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_file() || p.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            if rel == "wiki/OPEN_QUESTIONS.md" || rel.starts_with("wiki/maintenance/") {
                continue;
            }
            let content = fs::read_to_string(p).unwrap_or_default();
            let (mut fm, body) = parse_frontmatter(&content);
            fm.title = extract_title(&fm, body, &rel);
            if fm.doc_type.is_empty() {
                fm.doc_type = if rel.starts_with("wiki/concepts/") {
                    "concept"
                } else if rel.starts_with("wiki/topics/") {
                    "topic"
                } else {
                    "source"
                }
                .to_string();
            }
            let links = extract_wikilinks(body);
            wiki_items.push((rel, fm, body.to_string(), links));
        }
    }

    wiki_items.sort_by(|a, b| a.0.cmp(&b.0));

    // Build graph backlinks
    let mut slug_to_path: HashMap<String, String> = HashMap::new();
    let mut title_to_path: HashMap<String, String> = HashMap::new();
    for (rel, fm, _, _) in &wiki_items {
        let slug = Path::new(rel)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        slug_to_path.insert(slug.to_lowercase(), rel.clone());
        title_to_path.insert(fm.title.to_lowercase(), rel.clone());
    }

    let mut backlinks_map: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (rel, _, _, links) in &wiki_items {
        for target in links {
            let key = target.to_lowercase();
            let resolved = slug_to_path
                .get(&key)
                .or_else(|| title_to_path.get(&key))
                .or_else(|| {
                    let tail = key.rsplit('/').next().unwrap_or(&key);
                    slug_to_path.get(tail)
                });
            if let Some(target_path) = resolved {
                backlinks_map
                    .entry(target_path.clone())
                    .or_default()
                    .insert(rel.clone());
            }
        }
    }

    let nodes: Vec<GraphNode> = wiki_items
        .iter()
        .map(|(rel, fm, _, links)| {
            let slug = Path::new(rel)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            GraphNode {
                path: rel.clone(),
                slug,
                title: fm.title.clone(),
                doc_type: fm.doc_type.clone(),
                links: links.clone(),
                backlinks: backlinks_map
                    .get(rel)
                    .map(|s| s.iter().cloned().collect())
                    .unwrap_or_default(),
            }
        })
        .collect();

    let graph = GraphData {
        generated_at: Utc::now().to_rfc3339(),
        nodes,
    };
    fs::write(
        vault_dir.join("graph.json"),
        serde_json::to_string_pretty(&graph)?,
    )?;

    // Deterministic INDEX.md
    let mut index_md = String::from("# CoLib 知识库总目录\n\n");
    for (section_label, prefix) in [
        ("## 主题脉络 (Topics)", "wiki/topics/"),
        ("## 核心概念 (Concepts)", "wiki/concepts/"),
        ("## 资料导读 (Sources)", "wiki/sources/"),
    ] {
        index_md.push_str(section_label);
        index_md.push_str("\n\n");
        let matched: Vec<_> = wiki_items
            .iter()
            .filter(|(rel, _, _, _)| rel.starts_with(prefix))
            .collect();
        if matched.is_empty() {
            index_md.push_str("_暂无条目_\n\n");
        } else {
            for (rel, fm, _, _) in matched {
                let summary = if fm.summary.trim().is_empty() {
                    "—".to_string()
                } else {
                    fm.summary.trim().to_string()
                };
                let contribs = if fm.contributors.is_empty() {
                    String::new()
                } else {
                    format!(
                        " · {}",
                        fm.contributors
                            .iter()
                            .map(|c| format!("@{c}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                index_md.push_str(&format!("- [[{}|{}]] — {}{}\n", rel, fm.title, summary, contribs));
            }
            index_md.push('\n');
        }
    }
    fs::write(vault_dir.join("INDEX.md"), index_md)?;

    // 2. Scan library/books/*/CATALOG.md -> rebuild SHELF.md
    let books_dir = vault_dir.join("library").join("books");
    let mut books = Vec::new();
    if books_dir.exists() {
        for entry in fs::read_dir(&books_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                if let Some(book) = parse_book_catalog(&path.join("CATALOG.md"))? {
                    books.push(book);
                }
            }
        }
    }
    books.sort_by(|a, b| a.title.cmp(&b.title));

    let mut shelf_md = String::from("# CoLib 图书馆书架\n\n");
    if books.is_empty() {
        shelf_md.push_str("_暂无馆藏教材或讲义。_\n");
    } else {
        for b in &books {
            shelf_md.push_str(&format!(
                "- [[library/books/{}/CATALOG.md|{}]] · {}/{} 章 · {} 页 · 上传者 @{}\n",
                b.id, b.title, b.done_chapters, b.total_chapters, b.pages, b.uploader_id
            ));
        }
    }
    fs::write(vault_dir.join("library").join("SHELF.md"), shelf_md)?;

    // 3. Build sanitized dashboard-data.json (18-week / 126-day dynamic N-member heatmap)
    let bounties = parse_open_questions(vault_dir)?;
    let db_members = db.list_members().unwrap_or_default();
    let members: Vec<DashboardMember> = db_members
        .iter()
        .filter(|m| !m.revoked)
        .map(|m| DashboardMember {
            id: m.id.clone(),
            display_name: m.display_name.clone(),
            role: m.role.clone(),
            light_color: m.light_color.clone(),
            dark_color: m.dark_color.clone(),
        })
        .collect();

    let today_date = Utc::now().date_naive();
    let start_date = today_date - Duration::days(125);

    // Collect sanitized activity per (date, member) from raw/ filenames + recent jobs + catalogs
    let mut day_map: BTreeMap<String, Vec<HeatmapEntry>> = BTreeMap::new();
    let raw_dir = vault_dir.join("raw");
    if raw_dir.exists() {
        for entry in WalkDir::new(&raw_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            let parts: Vec<&str> = rel.split('/').collect();
            if parts.len() >= 3 {
                let member_id = parts[1].to_string();
                let fname = parts.last().copied().unwrap_or("");
                if fname.len() >= 10 {
                    let candidate_date = &fname[..10];
                    if NaiveDate::parse_from_str(candidate_date, "%Y-%m-%d").is_ok() {
                        let short_label = fname[10..]
                            .trim_start_matches('-')
                            .trim_end_matches(".md")
                            .replace('-', " ");
                        let summary = if short_label.is_empty() {
                            "投递学习笔记".to_string()
                        } else {
                            short_label
                        };
                        let entries = day_map.entry(candidate_date.to_string()).or_default();
                        if !entries.iter().any(|e| e.member_id == member_id && e.summary == summary) {
                            entries.push(HeatmapEntry { member_id, summary });
                        }
                    }
                }
            }
        }
    }

    for b in &bounties {
        let entries = day_map.entry(b.created_at.clone()).or_default();
        let sum = format!("悬赏 {}", b.id);
        if !entries.iter().any(|e| e.member_id == b.author_id && e.summary == sum) {
            entries.push(HeatmapEntry {
                member_id: b.author_id.clone(),
                summary: sum,
            });
        }
    }

    let recent_jobs = db.list_recent_jobs(20).unwrap_or_default();
    for j in &recent_jobs {
        if j.status == "done" {
            let dt = j.updated_at.get(..10).unwrap_or("").to_string();
            if NaiveDate::parse_from_str(&dt, "%Y-%m-%d").is_ok() {
                let entries = day_map.entry(dt).or_default();
                let label = match j.kind.as_str() {
                    "ingest_pdf" => "上传讲义 PDF",
                    "ingest_chapter" => "精读教材章节",
                    "lint" => "知识库巡检",
                    _ => "投递笔记",
                };
                if !entries.iter().any(|e| e.member_id == j.member_id) {
                    entries.push(HeatmapEntry {
                        member_id: j.member_id.clone(),
                        summary: label.to_string(),
                    });
                }
            }
        }
    }

    let mut heatmap = Vec::with_capacity(126);
    for offset in 0..126 {
        let d = (start_date + Duration::days(offset)).format("%Y-%m-%d").to_string();
        let entries = day_map.remove(&d).unwrap_or_default();
        heatmap.push(HeatmapDay { date: d, entries });
    }

    let mut streak = 0usize;
    for day in heatmap.iter().rev() {
        if !day.entries.is_empty() {
            streak += 1;
        } else {
            break;
        }
    }

    let latest_receipt = recent_jobs
        .into_iter()
        .find(|j| (j.status == "done" || j.status == "reverted") && j.commit_hash.is_some())
        .map(|j| {
            let text = match j.kind.as_str() {
                "ingest_pdf" => "PDF 入库整理".to_string(),
                "ingest_chapter" => "教材章节精读".to_string(),
                "lint" => "自愈巡检".to_string(),
                _ => "整合笔记".to_string(),
            };
            LatestReceipt {
                commit_hash: j.commit_hash.unwrap_or_default(),
                member_id: j.member_id,
                text,
                reverted: j.status == "reverted",
            }
        });

    let dashboard = DashboardData {
        today: today_date.format("%Y-%m-%d").to_string(),
        streak,
        members,
        heatmap,
        bounties,
        books,
        latest_receipt,
    };

    fs::write(
        vault_dir.join("dashboard-data.json"),
        serde_json::to_string_pretty(&dashboard)?,
    )?;

    Ok(dashboard)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberRecordView {
    pub id: String,
    pub display_name: String,
}

impl From<&MemberRecord> for MemberRecordView {
    fn from(m: &MemberRecord) -> Self {
        Self {
            id: m.id.clone(),
            display_name: m.display_name.clone(),
        }
    }
}

pub fn count_distinct_members(entries: &[HeatmapEntry]) -> usize {
    let mut ids: HashSet<&str> = HashSet::new();
    for e in entries {
        ids.insert(e.member_id.as_str());
    }
    ids.len()
}

pub fn load_or_build_dashboard(vault_dir: &Path, db: &Db) -> Result<DashboardData> {
    let path = vault_dir.join("dashboard-data.json");
    if path.is_file() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<DashboardData>(&raw) {
                return Ok(parsed);
            }
        }
    }
    rebuild_derived_files(vault_dir, db)
}

pub fn load_graph(vault_dir: &Path) -> Result<GraphData> {
    let p = vault_dir.join("graph.json");
    if !p.exists() {
        return Ok(GraphData {
            generated_at: String::new(),
            nodes: Vec::new(),
        });
    }
    let text = fs::read_to_string(p).context("failed to read graph.json")?;
    Ok(serde_json::from_str(&text)?)
}
