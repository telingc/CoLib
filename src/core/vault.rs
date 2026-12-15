use crate::core::db::{Db, MemberRecord};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DashboardGraphNode {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub contributors: Vec<String>,
    #[serde(default)]
    pub citation: Option<String>,
    #[serde(default)]
    pub meta: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DashboardGraphEdge {
    pub source: String,
    pub target: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DashboardGraph {
    #[serde(default)]
    pub nodes: Vec<DashboardGraphNode>,
    #[serde(default)]
    pub edges: Vec<DashboardGraphEdge>,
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
    #[serde(default)]
    pub graph: DashboardGraph,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolishedNoteView {
    pub path: String,
    pub title: String,
    pub summary: String,
    pub contributors: Vec<String>,
    pub tags: Vec<String>,
    pub updated: String,
    pub citation: Option<String>,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawNoteView {
    pub path: String,
    pub member_id: String,
    pub title: String,
    pub updated: String,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectPayload {
    pub mode: String,
    pub polished: Option<PolishedNoteView>,
    pub raw_notes: Vec<RawNoteView>,
    pub related: Vec<DashboardGraphNode>,
    pub members: Vec<DashboardMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfViewPayload {
    pub mode: String,
    pub book_slug: String,
    pub title: String,
    pub page: u32,
    pub total_pages: u32,
    pub chapters: Vec<CatalogChapter>,
    pub ingested_markdown: Option<String>,
    pub members: Vec<DashboardMember>,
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
                let (citation, tail_parts) =
                    if checked && parts.len() >= 5 && parts[2].starts_with("solved:") {
                        solved_by = Some(
                            parts[2]
                                .trim_start_matches("solved:")
                                .trim_start_matches('@')
                                .to_string(),
                        );
                        (parts[3].to_string(), &parts[4..])
                    } else {
                        (parts[2].to_string(), &parts[3..])
                    };
                let (title, image) = if let Some((last, rest)) = tail_parts.split_last() {
                    if let Some(img_val) = last.strip_prefix("img:") {
                        let clean_img = img_val.trim();
                        let img_opt = if clean_img.is_empty() {
                            None
                        } else {
                            Some(clean_img.to_string())
                        };
                        (rest.join(" | "), img_opt)
                    } else {
                        (tail_parts.join(" | "), None)
                    }
                } else {
                    (String::new(), None)
                };
                out.push(BountyEntry {
                    id,
                    status: if checked { "solved" } else { "open" }.to_string(),
                    author_id,
                    solved_by,
                    title,
                    citation,
                    created_at,
                    image,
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
        let img_suffix = b
            .image
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!(" | img:{s}"))
            .unwrap_or_default();
        if b.status == "solved" {
            let solver = b.solved_by.as_deref().unwrap_or(&b.author_id);
            solved_lines.push(format!(
                "- [x] **{}** | @{} | {} | solved:@{} | {} | {}{}",
                b.id, b.author_id, b.created_at, solver, b.citation, b.title, img_suffix
            ));
        } else {
            open_lines.push(format!(
                "- [ ] **{}** | @{} | {} | {} | {}{}",
                b.id, b.author_id, b.created_at, b.citation, b.title, img_suffix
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
        image: None,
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

    let dash_graph = build_dashboard_graph(&wiki_items, &graph.nodes, &books, &bounties);

    let dashboard = DashboardData {
        today: today_date.format("%Y-%m-%d").to_string(),
        streak,
        members,
        heatmap,
        bounties,
        books,
        latest_receipt,
        graph: dash_graph,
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
                if !parsed.graph.nodes.is_empty() || !vault_dir.join("graph.json").is_file() {
                    return Ok(parsed);
                }
            }
        }
    }
    rebuild_derived_files(vault_dir, db)
}

fn extract_citation_from_body(body: &str) -> Option<String> {
    let cite_re = Regex::new(r"(?m)^-\s*\[([^\]]+)\]").unwrap();
    for cap in cite_re.captures_iter(body) {
        let cand = cap[1].trim();
        if !cand.is_empty() && !cand.starts_with('@') && !cand.starts_with('_') {
            return Some(cand.to_string());
        }
    }
    None
}

fn extract_section_key(text: &str) -> Option<String> {
    let sec_re = Regex::new(r"§\s*(\d+(?:\.\d+)?)").unwrap();
    sec_re.captures(text).map(|c| format!("§{}", &c[1]))
}

fn text_matches_book(text_lower: &str, book: &BookSummary) -> bool {
    if text_lower.contains(&book.id.to_lowercase()) || text_lower.contains(&book.title.to_lowercase()) {
        return true;
    }
    for tok in book
        .id
        .split('-')
        .chain(book.title.split(|c: char| !c.is_alphanumeric()))
    {
        let t = tok.trim().to_lowercase();
        if t.len() >= 4
            && !matches!(
                t.as_str(),
                "introduction" | "electrodynamics" | "electromagnetism" | "quantum" | "physics" | "david" | "edition" | "press"
            )
            && text_lower.contains(&t)
        {
            return true;
        }
    }
    false
}

fn build_dashboard_graph(
    wiki_items: &[(String, DocFrontmatter, String, Vec<String>)],
    graph_nodes: &[GraphNode],
    books: &[BookSummary],
    bounties: &[BountyEntry],
) -> DashboardGraph {
    let mut nodes: Vec<DashboardGraphNode> = Vec::new();
    let mut edges: Vec<DashboardGraphEdge> = Vec::new();
    let mut seen_edges: HashSet<(String, String, String)> = HashSet::new();

    let mut add_edge = |src: String, dst: String, kind: &str| {
        if src == dst {
            return;
        }
        let k = kind.to_string();
        let key = if k == "section" || k == "wikilink" {
            if src < dst {
                (src.clone(), dst.clone(), k.clone())
            } else {
                (dst.clone(), src.clone(), k.clone())
            }
        } else {
            (src.clone(), dst.clone(), k.clone())
        };
        if seen_edges.insert(key) {
            edges.push(DashboardGraphEdge {
                source: src,
                target: dst,
                kind: k,
            });
        }
    };

    for bk in books {
        nodes.push(DashboardGraphNode {
            id: format!("book:{}", bk.id),
            kind: "book".to_string(),
            label: bk.title.clone(),
            path: Some(format!("library/books/{}/CATALOG.md", bk.id)),
            contributors: bk.readers.clone(),
            citation: None,
            meta: Some(format!("{}/{}", bk.done_chapters, bk.total_chapters)),
        });
    }

    let mut concept_paths: HashSet<String> = HashSet::new();
    let mut slug_to_concept: HashMap<String, String> = HashMap::new();
    let mut title_to_concept: HashMap<String, String> = HashMap::new();
    let mut section_buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut concept_texts: HashMap<String, String> = HashMap::new();

    for (rel, fm, body, _) in wiki_items {
        if !rel.starts_with("wiki/concepts/") && !rel.starts_with("wiki/topics/") {
            continue;
        }
        let cid = format!("concept:{rel}");
        let citation = extract_citation_from_body(body);
        concept_paths.insert(rel.clone());

        let slug = Path::new(rel)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        slug_to_concept.insert(slug.to_lowercase(), cid.clone());
        title_to_concept.insert(fm.title.to_lowercase(), cid.clone());
        let search_blob = format!(
            "{} {} {}",
            fm.title,
            citation.as_deref().unwrap_or(""),
            body
        )
        .to_lowercase();
        concept_texts.insert(cid.clone(), search_blob.clone());

        if let Some(ref cstr) = citation {
            if let Some(sec) = extract_section_key(cstr) {
                section_buckets.entry(sec).or_default().push(cid.clone());
            }
            let clower = cstr.to_lowercase();
            for bk in books {
                if text_matches_book(&clower, bk) {
                    add_edge(cid.clone(), format!("book:{}", bk.id), "cites");
                }
            }
        }

        nodes.push(DashboardGraphNode {
            id: cid,
            kind: "concept".to_string(),
            label: fm.title.clone(),
            path: Some(rel.clone()),
            contributors: fm.contributors.clone(),
            citation,
            meta: Some(fm.updated.clone()),
        });
    }

    // Wikilink edges between concept/topic nodes
    for gn in graph_nodes {
        if !concept_paths.contains(&gn.path) {
            continue;
        }
        let src = format!("concept:{}", gn.path);
        for l in &gn.links {
            let key = l.to_lowercase();
            let tail = key.rsplit('/').next().unwrap_or(&key);
            if let Some(dst) = slug_to_concept
                .get(&key)
                .or_else(|| title_to_concept.get(&key))
                .or_else(|| slug_to_concept.get(tail))
            {
                add_edge(src.clone(), dst.clone(), "wikilink");
            }
        }
    }

    // Chain concepts sharing the same textbook section prefix so clusters appear cleanly
    for (_sec, mut group) in section_buckets {
        group.sort();
        for pair in group.windows(2) {
            add_edge(pair[0].clone(), pair[1].clone(), "section");
        }
    }

    // Open bounties & links to books / concepts
    for b in bounties {
        if b.status == "solved" {
            continue;
        }
        let bid = format!("bounty:{}", b.id);
        let b_cite_lower = b.citation.to_lowercase();
        for bk in books {
            if text_matches_book(&b_cite_lower, bk) {
                add_edge(bid.clone(), format!("book:{}", bk.id), "cites");
            }
        }
        let b_sec = extract_section_key(&b.citation);
        let b_id_lower = b.id.to_lowercase();
        for (cid, blob) in &concept_texts {
            let matches_id = blob.contains(&b_id_lower);
            let matches_sec = b_sec
                .as_ref()
                .map(|s| blob.contains(&s.to_lowercase()))
                .unwrap_or(false);
            if matches_id || matches_sec {
                add_edge(bid.clone(), cid.clone(), "bounty");
            }
        }
        nodes.push(DashboardGraphNode {
            id: bid,
            kind: "bounty".to_string(),
            label: format!("{} {}", b.id, b.title),
            path: Some("wiki/OPEN_QUESTIONS.md".to_string()),
            contributors: vec![b.author_id.clone()],
            citation: Some(b.citation.clone()),
            meta: Some(b.status.clone()),
        });
    }

    DashboardGraph { nodes, edges }
}

fn extract_raw_paths_from_source(source_md: &str) -> Vec<String> {
    let re = Regex::new(r"`((?:raw|library)/[^`\r\n]+\.md)`").unwrap();
    let mut out = Vec::new();
    for cap in re.captures_iter(source_md) {
        let p = cap[1].trim().to_string();
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn member_from_raw_path(rel_path: &str, fallback_contributors: &[String]) -> String {
    if rel_path.starts_with("raw/") {
        if let Some(m) = rel_path.split('/').nth(1) {
            if !m.is_empty() {
                return m.to_string();
            }
        }
    }
    fallback_contributors
        .first()
        .cloned()
        .unwrap_or_else(|| "unknown".to_string())
}

fn find_source_files_referencing_raw(vault_dir: &Path, raw_rel: &str) -> Vec<String> {
    let sources_dir = vault_dir.join("wiki").join("sources");
    let mut found = Vec::new();
    if !sources_dir.exists() {
        return found;
    }
    for entry in WalkDir::new(&sources_dir).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            if let Ok(txt) = fs::read_to_string(p) {
                if txt.contains(raw_rel) {
                    found.push(rel);
                }
            }
        }
    }
    found.sort();
    found
}

fn find_polished_concept_for_source(vault_dir: &Path, source_rel: &str) -> Option<String> {
    let stem = Path::new(source_rel)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let trimmed_slug = stem
        .get(11..)
        .filter(|_| stem.len() > 11 && stem.as_bytes().get(10) == Some(&b'-'))
        .unwrap_or(&stem)
        .to_lowercase();

    let mut fallback_slug_match = None;
    for dir in ["concepts", "topics"] {
        let base = vault_dir.join("wiki").join(dir);
        if !base.exists() {
            continue;
        }
        for entry in WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
                let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                if let Ok(txt) = fs::read_to_string(p) {
                    if txt.contains(source_rel) || (!stem.is_empty() && txt.contains(&stem)) {
                        return Some(rel);
                    }
                }
                let c_stem = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if !trimmed_slug.is_empty() && c_stem == trimmed_slug {
                    fallback_slug_match = Some(rel);
                }
            }
        }
    }
    fallback_slug_match
}

pub fn inspect_note_pair(vault_dir: &Path, db: &Db, target_path: &str) -> Result<InspectPayload> {
    let norm = normalize_rel_path(Path::new(target_path.trim().trim_start_matches('/')));
    let full = safe_vault_path(vault_dir, &norm)?;
    if !full.is_file() {
        bail!("page '{norm}' not found");
    }

    let mut concept_rel: Option<String> = None;
    let mut source_rels: Vec<String> = Vec::new();
    let mut raw_rels: Vec<String> = Vec::new();

    if norm.starts_with("wiki/concepts/") || norm.starts_with("wiki/topics/") {
        concept_rel = Some(norm.clone());
        let txt = fs::read_to_string(&full)?;
        for link in extract_wikilinks(&txt) {
            let clean = link.trim_start_matches('/');
            if clean.starts_with("wiki/sources/") {
                let with_ext = if clean.ends_with(".md") {
                    clean.to_string()
                } else {
                    format!("{clean}.md")
                };
                if !source_rels.contains(&with_ext) {
                    source_rels.push(with_ext);
                }
            }
        }
        // Fallback match by concept slug if concept body didn't link directly
        if source_rels.is_empty() {
            let c_slug = Path::new(&norm)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let sources_dir = vault_dir.join("wiki").join("sources");
            if sources_dir.exists() && !c_slug.is_empty() {
                for entry in WalkDir::new(&sources_dir).into_iter().filter_map(|e| e.ok()) {
                    let p = entry.path();
                    if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
                        let s_stem = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        if s_stem == c_slug || s_stem.ends_with(&format!("-{c_slug}")) {
                            let srel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                            if !source_rels.contains(&srel) {
                                source_rels.push(srel);
                            }
                        }
                    }
                }
            }
        }
    } else if norm.starts_with("wiki/sources/") {
        source_rels.push(norm.clone());
        concept_rel = find_polished_concept_for_source(vault_dir, &norm);
    } else if norm.starts_with("raw/") || norm.starts_with("library/") {
        raw_rels.push(norm.clone());
        for srel in find_source_files_referencing_raw(vault_dir, &norm) {
            if !source_rels.contains(&srel) {
                source_rels.push(srel.clone());
            }
            if concept_rel.is_none() {
                concept_rel = find_polished_concept_for_source(vault_dir, &srel);
            }
        }
    }

    let polished = if let Some(ref crel) = concept_rel {
        if let Ok(cfull) = safe_vault_path(vault_dir, crel) {
            if cfull.is_file() {
                let raw_txt = fs::read_to_string(&cfull)?;
                let (fm, body) = parse_frontmatter(&raw_txt);
                // Pick up any additional source links from the resolved concept page
                for link in extract_wikilinks(body) {
                    let clean = link.trim_start_matches('/');
                    if clean.starts_with("wiki/sources/") {
                        let with_ext = if clean.ends_with(".md") {
                            clean.to_string()
                        } else {
                            format!("{clean}.md")
                        };
                        if !source_rels.contains(&with_ext) {
                            source_rels.push(with_ext);
                        }
                    }
                }
                let title = extract_title(&fm, body, crel);
                Some(PolishedNoteView {
                    path: crel.clone(),
                    title,
                    summary: fm.summary,
                    contributors: fm.contributors,
                    tags: fm.tags,
                    updated: fm.updated,
                    citation: extract_citation_from_body(body),
                    markdown: body.trim().to_string(),
                })
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    for srel in &source_rels {
        if let Ok(sfull) = safe_vault_path(vault_dir, srel) {
            if sfull.is_file() {
                if let Ok(stxt) = fs::read_to_string(&sfull) {
                    for r in extract_raw_paths_from_source(&stxt) {
                        if !raw_rels.contains(&r) {
                            raw_rels.push(r);
                        }
                    }
                }
            }
        }
    }

    let mut raw_notes = Vec::new();
    for rrel in &raw_rels {
        if let Ok(rfull) = safe_vault_path(vault_dir, rrel) {
            if rfull.is_file() {
                if let Ok(rtxt) = fs::read_to_string(&rfull) {
                    let (fm, body) = parse_frontmatter(&rtxt);
                    let title = extract_title(&fm, body, rrel);
                    let member_id = member_from_raw_path(rrel, &fm.contributors);
                    raw_notes.push(RawNoteView {
                        path: rrel.clone(),
                        member_id,
                        title,
                        updated: fm.updated,
                        markdown: body.trim().to_string(),
                    });
                }
            }
        }
    }

    let dash = load_or_build_dashboard(vault_dir, db)?;
    let focus_id = concept_rel
        .as_ref()
        .map(|p| format!("concept:{p}"))
        .unwrap_or_default();
    let mut neighbor_ids: HashSet<String> = HashSet::new();
    for edge in &dash.graph.edges {
        if edge.source == focus_id {
            neighbor_ids.insert(edge.target.clone());
        } else if edge.target == focus_id {
            neighbor_ids.insert(edge.source.clone());
        }
    }
    let related = dash
        .graph
        .nodes
        .into_iter()
        .filter(|n| neighbor_ids.contains(&n.id))
        .collect();

    Ok(InspectPayload {
        mode: "note".to_string(),
        polished,
        raw_notes,
        related,
        members: dash.members,
    })
}

pub fn parse_catalog_chapters(catalog_path: &Path) -> Result<Vec<CatalogChapter>> {
    let text = fs::read_to_string(catalog_path)?;
    let row_re = Regex::new(
        r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*pp\.\s*(\d+)-(\d+)\s*\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|$",
    )
    .unwrap();
    let mut chapters = Vec::new();
    for line in text.lines() {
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
    Ok(chapters)
}

pub fn build_pdf_view(
    vault_dir: &Path,
    db: &Db,
    book_slug: &str,
    requested_page: Option<u32>,
    requested_chapter: Option<u32>,
) -> Result<PdfViewPayload> {
    if book_slug.is_empty()
        || book_slug.contains("..")
        || book_slug.contains('/')
        || book_slug.contains('\\')
    {
        bail!("invalid book_slug '{book_slug}'");
    }
    let catalog_path = vault_dir
        .join("library")
        .join("books")
        .join(book_slug)
        .join("CATALOG.md");
    let book = parse_book_catalog(&catalog_path)?
        .with_context(|| format!("book '{book_slug}' not found in library"))?;
    let chapters = parse_catalog_chapters(&catalog_path)?;

    let mut page = requested_page.unwrap_or(1);
    if let Some(ch_num) = requested_chapter {
        if let Some(ch) = chapters.iter().find(|c| c.num == ch_num) {
            page = ch.start_page;
        }
    }
    let total_pages = book.pages.max(1);
    page = page.clamp(1, total_pages);

    // Find ingested chapter markdown if available
    let active_ch = chapters
        .iter()
        .find(|c| page >= c.start_page && page <= c.end_page);
    let chapters_dir = vault_dir
        .join("library")
        .join("books")
        .join(book_slug)
        .join("chapters");
    let mut ingested_markdown: Option<String> = None;
    if chapters_dir.exists() {
        let mut candidate_file = None;
        if let Some(ch) = active_ch {
            let prefix = format!("ch{:02}-", ch.num);
            if let Ok(rd) = fs::read_dir(&chapters_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                        if fname.starts_with(&prefix) && fname.ends_with(".md") {
                            candidate_file = Some(p);
                            break;
                        }
                    }
                }
            }
        }
        if candidate_file.is_none() {
            let full_md = chapters_dir.join("full.md");
            if full_md.is_file() {
                candidate_file = Some(full_md);
            }
        }
        if let Some(cf) = candidate_file {
            if let Ok(raw_md) = fs::read_to_string(cf) {
                let (_, body) = parse_frontmatter(&raw_md);
                ingested_markdown = Some(crate::core::search::truncate_chars(body.trim(), 12000));
            }
        }
    }

    let dash = load_or_build_dashboard(vault_dir, db)?;
    Ok(PdfViewPayload {
        mode: "pdf".to_string(),
        book_slug: book.id,
        title: book.title,
        page,
        total_pages,
        chapters,
        ingested_markdown,
        members: dash.members,
    })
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
