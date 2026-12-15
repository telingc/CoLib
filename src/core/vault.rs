use crate::core::db::{Db, MemberRecord, WikiNodeInput};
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated: String,
    // Legacy / raw optional fields (accepted on read, never emitted on canonical wiki writes)
    #[serde(default, skip_serializing)]
    pub title: String,
    #[serde(default, rename = "type", skip_serializing)]
    pub doc_type: String,
    #[serde(default, skip_serializing)]
    pub summary: String,
    #[serde(default, skip_serializing)]
    pub contributors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ScannedWikiPage {
    pub slug: String,
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub sources: Vec<String>,
    pub citations: Vec<String>,
    pub contributors: Vec<String>,
    pub updated: String,
    pub body: String,
    pub raw_text: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrateReport {
    pub migrated_pages: Vec<String>,
    pub removed_legacy_files: usize,
    pub removed_source_wrappers: usize,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookSummary {
    pub id: String,
    pub title: String,
    pub uploader_id: String,
    pub pages: u32,
    pub kind: String,
    pub readers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub contributors: Vec<String>,
    #[serde(default)]
    pub citation: Option<String>,
    #[serde(default)]
    pub meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_dates: Vec<String>,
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
pub struct ActivityItem {
    pub date: String,
    pub member_id: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardData {
    #[serde(default)]
    pub schema_version: u32,
    pub today: String,
    pub streak: usize,
    pub members: Vec<DashboardMember>,
    pub heatmap: Vec<HeatmapDay>,
    #[serde(default)]
    pub activities: Vec<ActivityItem>,
    pub bounties: Vec<BountyEntry>,
    pub books: Vec<BookSummary>,
    pub latest_receipt: Option<LatestReceipt>,
    #[serde(default)]
    pub graph: DashboardGraph,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolishedNoteView {
    pub slug: String,
    pub path: String,
    pub title: String,
    pub contributors: Vec<String>,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub citations: Vec<String>,
    pub updated: String,
    pub citation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawSourceMeta {
    pub path: String,
    pub member_id: String,
    pub title: String,
    pub updated: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawNoteView {
    pub path: String,
    pub member_id: String,
    pub title: String,
    pub updated: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectPayload {
    pub mode: String,
    pub polished: Option<PolishedNoteView>,
    #[serde(default)]
    pub raw_sources: Vec<RawSourceMeta>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    pub members: Vec<DashboardMember>,
}

pub const DEFAULT_SCHEMA_MD: &str = r#"# CoLib 知识库结构规范（SCHEMA.md）

## 1. 目录与不变性原则
- `raw/<member>/YYYY/YYYY-MM-DD-<slug>.md`：成员投递的原始笔记与讲义存档，**绝对只读**，严禁覆写或删除。
- `wiki/<slug>.md`：扁平共享概念页（不再拆分 concepts/topics/sources 子目录），由各成员的本地 Agent 检索定位并在用户确认后通过 `commit` 工具写入或合并。
- `library/books/<book_slug>/`：PDF 馆藏目录与章节进度。

## 2. 极简 5 字段 YAML Frontmatter（`wiki/<slug>.md`）
仅保留以下 5 个字段（`title` 由正文首行 `# H1` 决定，`contributors` 由 `sources` 自动推导）：
- `tags`: 中英文关键词与别名列表（用于精确检索）
- `links`: 关联概念页 slug 列表（用于图谱连边与缺口识别）
- `sources`: 溯源路径列表（指向 `raw/<member>/...` 或 `library/...`）
- `citations`: 教材/论文权威出处列表（例如 `"《Griffiths 4e》§2.3, pp.78-84"`）
- `updated`: 最近更新日期 `YYYY-MM-DD`

## 3. 双层引证格式
- **馆藏权威出处**：`[《书名》§章节, p.页码]`（例如 `[《Griffiths 4e》§2.3.1, p.81]`）
- **小组共学理解**：`[@成员id, YYYY-MM-DD · raw/<成员>/...]`

## 4. 悬赏墙（OPEN_QUESTIONS.md）
- 成员投递的问题可通过 `commit(bounty={action:"open", ...})` 编号为 `Q-NNN` 上墙。
- 解决问题时可通过 `commit(bounty={action:"solve", bounty_id:"Q-NNN"})` 标明揭榜成员。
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

pub fn normalize_wiki_slug(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    s = s.trim_start_matches('/').to_string();
    for prefix in ["wiki/concepts/", "wiki/topics/", "wiki/"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
            break;
        }
    }
    if let Some(stem) = s.strip_suffix(".md") {
        s = stem.to_string();
    }
    s.trim().to_string()
}

pub fn validate_wiki_slug(raw: &str) -> Result<String> {
    let slug = normalize_wiki_slug(raw);
    if slug.is_empty()
        || slug.contains("..")
        || slug.contains('/')
        || slug.contains('\\')
        || slug.eq_ignore_ascii_case("OPEN_QUESTIONS")
        || slug.eq_ignore_ascii_case("INDEX")
        || slug.eq_ignore_ascii_case("SCHEMA")
        || slug.eq_ignore_ascii_case("LOG")
        || slug.eq_ignore_ascii_case("maintenance")
    {
        bail!("invalid wiki slug '{raw}'");
    }
    Ok(slug)
}

pub fn is_ignored_wiki_target(target: &str) -> bool {
    let lower = target.trim().trim_start_matches('/').to_lowercase();
    matches!(
        lower.as_str(),
        "" | "index" | "index.md" | "log" | "log.md" | "schema" | "schema.md" | "open_questions" | "open_questions.md"
    ) || lower.starts_with("wiki/sources/")
        || lower.starts_with("library/")
        || lower.starts_with("raw/")
        || lower.starts_with("wiki/maintenance/")
}

pub fn resolve_github_blob_url(
    git_remote: Option<&str>,
    git_branch: &str,
    rel_path: &str,
) -> Option<String> {
    let remote = git_remote?.trim();
    if remote.is_empty() {
        return None;
    }
    let repo_web = if let Some(rest) = remote.strip_prefix("git@github.com:") {
        format!("https://github.com/{}", rest.trim_end_matches(".git"))
    } else if remote.starts_with("https://github.com/") || remote.starts_with("http://github.com/") {
        remote.trim_end_matches(".git").trim_end_matches('/').to_string()
    } else {
        return None;
    };

    let clean_rel = rel_path.trim().trim_start_matches('/');
    if clean_rel.is_empty() {
        return None;
    }
    let encoded_segments: Vec<String> = clean_rel
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_encode_segment)
        .collect();
    if encoded_segments.is_empty() {
        return None;
    }
    let branch = if git_branch.trim().is_empty() {
        "main"
    } else {
        git_branch.trim()
    };
    Some(format!(
        "{repo_web}/blob/{}/{}",
        percent_encode_segment(branch),
        encoded_segments.join("/")
    ))
}

fn percent_encode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for b in seg.as_bytes() {
        let is_unreserved =
            b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn init_vault(vault_dir: &Path) -> Result<()> {
    let dirs = [
        vault_dir.join("raw"),
        vault_dir.join("library").join("books"),
        vault_dir.join("wiki"),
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
    if let Some(rest) = normalized
        .strip_prefix("---\n")
        .or_else(|| normalized.strip_prefix("---\r\n"))
    {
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

pub fn render_wiki_markdown(fm: &DocFrontmatter, body: &str) -> Result<String> {
    let canonical = DocFrontmatter {
        tags: dedupe_preserving_order(&fm.tags),
        links: dedupe_preserving_order(
            &fm.links
                .iter()
                .map(|l| normalize_wiki_slug(l))
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>(),
        ),
        sources: dedupe_preserving_order(&fm.sources),
        citations: dedupe_preserving_order(&fm.citations),
        updated: fm.updated.trim().to_string(),
        title: String::new(),
        doc_type: String::new(),
        summary: String::new(),
        contributors: Vec::new(),
    };
    let yaml = serde_yaml::to_string(&canonical)?;
    let yaml = yaml.trim_start_matches("---\n").trim();
    if yaml.is_empty() || yaml == "{}" {
        Ok(format!("{}\n", body.trim()))
    } else {
        Ok(format!("---\n{yaml}\n---\n\n{}\n", body.trim()))
    }
}

pub fn render_raw_markdown(
    title: &str,
    member_id: &str,
    kind: &str,
    updated: &str,
    body: &str,
) -> String {
    let trimmed_body = body.trim();
    let has_h1 = trimmed_body
        .lines()
        .any(|l| l.trim_start().starts_with("# "));
    let content_block = if has_h1 {
        trimmed_body.to_string()
    } else {
        format!("# {}\n\n{}", title.trim(), trimmed_body)
    };
    format!(
        "---\ntags: [\"{}\"]\ncontributors: [\"{}\"]\nupdated: \"{}\"\n---\n\n{}\n",
        kind.replace('"', "\\\""),
        member_id.replace('"', "\\\""),
        updated,
        content_block
    )
}

pub fn extract_title(fm: &DocFrontmatter, body: &str, fallback_path: &str) -> String {
    for line in body.lines() {
        let t = line.trim();
        if let Some(h) = t.strip_prefix("# ") {
            let title = h.trim();
            if !title.is_empty() {
                return title.to_string();
            }
        }
    }
    if !fm.title.trim().is_empty() {
        return fm.title.trim().to_string();
    }
    Path::new(fallback_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| fallback_path.to_string())
}

pub fn derive_contributors(sources: &[String], legacy: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for src in sources {
        if let Some(rest) = src.trim().strip_prefix("raw/") {
            if let Some(member) = rest.split('/').next() {
                let m = member.trim();
                if !m.is_empty() && !out.iter().any(|x| x == m) {
                    out.push(m.to_string());
                }
            }
        }
    }
    if out.is_empty() {
        for c in legacy {
            let clean = c.trim();
            if !clean.is_empty() && !out.iter().any(|x| x == clean) {
                out.push(clean.to_string());
            }
        }
    }
    out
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

pub fn derive_wiki_links(fm_links: &[String], body: &str, self_slug: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_norm = |raw: &str| {
        if is_ignored_wiki_target(raw) {
            return;
        }
        let norm = normalize_wiki_slug(raw);
        if !norm.is_empty() && !norm.eq_ignore_ascii_case(self_slug) && !out.contains(&norm) {
            out.push(norm);
        }
    };
    for l in fm_links {
        push_norm(l);
    }
    for l in extract_wikilinks(body) {
        push_norm(&l);
    }
    out
}

fn dedupe_preserving_order(items: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        let clean = item.trim();
        if !clean.is_empty() && !out.iter().any(|x| x == clean) {
            out.push(clean.to_string());
        }
    }
    out
}

fn extract_citations_from_body(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bracket_re = Regex::new(r"\[(《[^\]\r\n]+》[^\]]*)\]").unwrap();
    for cap in bracket_re.captures_iter(body) {
        let c = cap[1].trim().to_string();
        if !c.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    }
    if out.is_empty() {
        if let Some(one) = extract_citation_from_body(body) {
            out.push(one);
        }
    }
    out
}

fn resolve_legacy_source_wrappers(vault_dir: &Path, body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for link in extract_wikilinks(body) {
        let clean = link.trim().trim_start_matches('/');
        if clean.starts_with("wiki/sources/") {
            let rel = if clean.ends_with(".md") {
                clean.to_string()
            } else {
                format!("{clean}.md")
            };
            if let Ok(full) = safe_vault_path(vault_dir, &rel) {
                if full.is_file() {
                    if let Ok(txt) = fs::read_to_string(&full) {
                        for r in extract_raw_paths_from_source(&txt) {
                            if !out.contains(&r) {
                                out.push(r);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn scan_wiki_pages(vault_dir: &Path) -> Vec<ScannedWikiPage> {
    let wiki_dir = vault_dir.join("wiki");
    if !wiki_dir.exists() {
        return Vec::new();
    }

    let mut by_slug: BTreeMap<String, (bool, ScannedWikiPage)> = BTreeMap::new();
    for entry in WalkDir::new(&wiki_dir).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        if !p.is_file() || p.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
        if rel == "wiki/OPEN_QUESTIONS.md"
            || rel.starts_with("wiki/maintenance/")
            || rel.starts_with("wiki/sources/")
        {
            continue;
        }
        let is_flat = !rel.starts_with("wiki/concepts/") && !rel.starts_with("wiki/topics/");
        let slug = normalize_wiki_slug(&rel);
        if slug.is_empty() {
            continue;
        }

        let raw_text = match fs::read_to_string(p) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let hash = content_sha256(&raw_text);
        let (fm, body_raw) = parse_frontmatter(&raw_text);
        let title = extract_title(&fm, body_raw, &rel);
        let mut sources = dedupe_preserving_order(&fm.sources);
        if sources.is_empty() {
            sources = resolve_legacy_source_wrappers(vault_dir, body_raw);
        }
        let citations = if !fm.citations.is_empty() {
            dedupe_preserving_order(&fm.citations)
        } else {
            extract_citations_from_body(body_raw)
        };
        let tags = dedupe_preserving_order(&fm.tags);
        let links = derive_wiki_links(&fm.links, body_raw, &slug);
        let contributors = derive_contributors(&sources, &fm.contributors);
        let updated = fm.updated.trim().to_string();

        let page = ScannedWikiPage {
            slug: slug.clone(),
            path: rel,
            title,
            tags,
            links,
            sources,
            citations,
            contributors,
            updated,
            body: body_raw.trim().to_string(),
            raw_text,
            content_hash: hash,
        };

        match by_slug.get(&slug) {
            Some((existing_flat, _)) if *existing_flat && !is_flat => {}
            _ => {
                by_slug.insert(slug, (is_flat, page));
            }
        }
    }

    by_slug.into_values().map(|(_, p)| p).collect()
}

pub fn migrate_flat_wiki(vault_dir: &Path) -> Result<MigrateReport> {
    init_vault(vault_dir)?;
    let wiki_dir = vault_dir.join("wiki");

    // 1. Index all wiki/sources/*.md wrapper files -> underlying raw/ or library/ paths
    let mut wrapper_to_raw: HashMap<String, Vec<String>> = HashMap::new();
    let mut source_wrappers_to_remove: Vec<PathBuf> = Vec::new();
    let sources_dir = wiki_dir.join("sources");
    if sources_dir.exists() {
        for entry in WalkDir::new(&sources_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
                let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                let txt = fs::read_to_string(p).unwrap_or_default();
                let paths = extract_raw_paths_from_source(&txt);
                wrapper_to_raw.insert(rel, paths);
                source_wrappers_to_remove.push(p.to_path_buf());
            }
        }
    }

    // 2. Scan raw/ files by stem for fallback resolution when concept page omitted source link
    let mut raw_by_slug: HashMap<String, Vec<String>> = HashMap::new();
    let raw_dir = vault_dir.join("raw");
    if raw_dir.exists() {
        for entry in WalkDir::new(&raw_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
                let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                let stem = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let trimmed = stem
                    .get(11..)
                    .filter(|_| stem.len() > 11 && stem.as_bytes().get(10) == Some(&b'-'))
                    .unwrap_or(&stem)
                    .to_string();
                raw_by_slug.entry(stem).or_default().push(rel.clone());
                if !trimmed.is_empty() {
                    raw_by_slug.entry(trimmed).or_default().push(rel);
                }
            }
        }
    }

    let mut migrated_pages = Vec::new();
    let mut legacy_files_to_remove: Vec<PathBuf> = Vec::new();

    for subdir in ["concepts", "topics"] {
        let dir = wiki_dir.join(subdir);
        if !dir.exists() {
            continue;
        }
        for entry in WalkDir::new(&dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_file() || p.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            let slug = normalize_wiki_slug(&rel);
            if slug.is_empty() {
                continue;
            }
            let flat_rel = format!("wiki/{slug}.md");
            let flat_full = safe_vault_path(vault_dir, &flat_rel)?;

            let raw_txt = fs::read_to_string(p)?;
            let (fm, body) = parse_frontmatter(&raw_txt);
            let title = extract_title(&fm, body, &rel);

            let mut sources = dedupe_preserving_order(&fm.sources);
            for link in extract_wikilinks(body) {
                let clean = link.trim().trim_start_matches('/');
                if clean.starts_with("wiki/sources/") {
                    let key = if clean.ends_with(".md") {
                        clean.to_string()
                    } else {
                        format!("{clean}.md")
                    };
                    if let Some(paths) = wrapper_to_raw.get(&key) {
                        for rp in paths {
                            if !sources.contains(rp) {
                                sources.push(rp.clone());
                            }
                        }
                    }
                }
            }
            if sources.is_empty() {
                if let Some(cands) = raw_by_slug.get(&slug.to_lowercase()) {
                    for rp in cands {
                        if !sources.contains(rp) {
                            sources.push(rp.clone());
                        }
                    }
                }
            }

            let citations = if !fm.citations.is_empty() {
                dedupe_preserving_order(&fm.citations)
            } else {
                extract_citations_from_body(body)
            };

            let mut tags = dedupe_preserving_order(
                &fm.tags
                    .iter()
                    .filter(|t| !matches!(t.trim().to_lowercase().as_str(), "note" | "concept" | "topic"))
                    .cloned()
                    .collect::<Vec<_>>(),
            );
            if tags.is_empty() {
                tags.push(title.clone());
            }

            let links = derive_wiki_links(&fm.links, body, &slug);
            let updated = if fm.updated.trim().is_empty() {
                Utc::now().format("%Y-%m-%d").to_string()
            } else {
                fm.updated.trim().to_string()
            };

            let mut clean_body = body.trim().to_string();
            let has_h1 = clean_body
                .lines()
                .any(|l| l.trim_start().starts_with("# "));
            if !has_h1 {
                clean_body = format!("# {title}\n\n{clean_body}");
            }

            if !flat_full.exists() {
                let out_fm = DocFrontmatter {
                    tags,
                    links,
                    sources,
                    citations,
                    updated,
                    ..Default::default()
                };
                fs::write(&flat_full, render_wiki_markdown(&out_fm, &clean_body)?)?;
            }
            migrated_pages.push(flat_rel);
            legacy_files_to_remove.push(p.to_path_buf());
        }
    }

    let removed_legacy_files = legacy_files_to_remove.len();
    for old in legacy_files_to_remove {
        let _ = fs::remove_file(old);
    }

    let removed_source_wrappers = source_wrappers_to_remove.len();
    for w in source_wrappers_to_remove {
        let _ = fs::remove_file(w);
    }

    for subdir in ["concepts", "topics", "sources"] {
        let dir = wiki_dir.join(subdir);
        if dir.is_dir() {
            let is_empty = fs::read_dir(&dir)
                .map(|mut rd| rd.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = fs::remove_dir(&dir);
            }
        }
    }

    Ok(MigrateReport {
        migrated_pages,
        removed_legacy_files,
        removed_source_wrappers,
    })
}

pub fn append_log_entry(
    vault_dir: &Path,
    timestamp: &str,
    member_id: &str,
    ref_id: &str,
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
        "- `{timestamp}` **@{member_id}** (`{ref_id}`): {summary}\n"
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
    fs::create_dir_all(&book_dir)?;

    let mut md = format!(
        "---\ntitle: \"{}\"\ntype: book_catalog\nuploader: \"{}\"\npages: {}\nkind: \"{}\"\nupdated: \"{}\"\n---\n\n# {}\n\n- 上传者：@{}\n- 总页数：{}\n- 类型：{}\n",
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
    if !chapters.is_empty() {
        md.push_str("\n## 书签目录\n\n| # | 章节 | 页码 |\n| --- | --- | --- |\n");
        for ch in chapters {
            md.push_str(&format!(
                "| {} | {} | pp. {}-{} |\n",
                ch.num,
                ch.title.replace('|', "/"),
                ch.start_page,
                ch.end_page,
            ));
        }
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
    let mut kind = "pdf".to_string();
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
        readers,
        download_url: None,
    }))
}

pub fn rebuild_derived_files(vault_dir: &Path, db: &Db) -> Result<DashboardData> {
    let scanned = scan_wiki_pages(vault_dir);

    // Sync SQLite pure-logic graph index in the same pass
    let inputs: Vec<WikiNodeInput> = scanned
        .iter()
        .map(|p| WikiNodeInput {
            slug: p.slug.clone(),
            path: p.path.clone(),
            title: p.title.clone(),
            tags: p.tags.clone(),
            links: p.links.clone(),
            sources: p.sources.clone(),
            citations: p.citations.clone(),
            contributors: p.contributors.clone(),
            updated: p.updated.clone(),
            body: p.body.clone(),
            content_hash: p.content_hash.clone(),
        })
        .collect();
    let _ = db.replace_wiki_graph_index(&inputs);

    // Build graph backlinks
    let mut slug_to_path: HashMap<String, String> = HashMap::new();
    let mut title_to_path: HashMap<String, String> = HashMap::new();
    for p in &scanned {
        slug_to_path.insert(p.slug.to_lowercase(), p.path.clone());
        title_to_path.insert(p.title.to_lowercase(), p.path.clone());
    }

    let mut backlinks_map: HashMap<String, BTreeSet<String>> = HashMap::new();
    for p in &scanned {
        for target in &p.links {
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
                    .insert(p.path.clone());
            }
        }
    }

    let nodes: Vec<GraphNode> = scanned
        .iter()
        .map(|p| GraphNode {
            path: p.path.clone(),
            slug: p.slug.clone(),
            title: p.title.clone(),
            doc_type: "concept".to_string(),
            links: p.links.clone(),
            backlinks: backlinks_map
                .get(&p.path)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default(),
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

    // Flat deterministic INDEX.md
    let mut index_md = String::from("# CoLib 知识库总目录\n\n");
    if scanned.is_empty() {
        index_md.push_str("_暂无概念页。_\n\n");
    } else {
        for p in &scanned {
            let tags_str = if p.tags.is_empty() {
                String::new()
            } else {
                format!("`{}`", p.tags.iter().take(4).cloned().collect::<Vec<_>>().join(" · "))
            };
            let contribs = if p.contributors.is_empty() {
                String::new()
            } else {
                format!(
                    " · {}",
                    p.contributors
                        .iter()
                        .map(|c| format!("@{c}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let sep = if tags_str.is_empty() { "" } else { " — " };
            index_md.push_str(&format!(
                "- [[{}|{}]]{}{}{}\n",
                p.slug, p.title, sep, tags_str, contribs
            ));
        }
        index_md.push('\n');
    }
    fs::write(vault_dir.join("INDEX.md"), index_md)?;

    // Scan library/books/*/CATALOG.md -> rebuild SHELF.md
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
                "- [[library/books/{}/CATALOG.md|{}]] · {} 页 · 上传者 @{}\n",
                b.id, b.title, b.pages, b.uploader_id
            ));
        }
    }
    fs::write(vault_dir.join("library").join("SHELF.md"), shelf_md)?;

    // Build sanitized dashboard-data.json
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

    let mut raw_to_wiki: HashMap<String, String> = HashMap::new();
    for p in &scanned {
        for src in &p.sources {
            raw_to_wiki.entry(src.clone()).or_insert_with(|| p.path.clone());
        }
    }

    let today_date = Utc::now().date_naive();
    let start_date = today_date - Duration::days(251);

    let mut day_map: BTreeMap<String, Vec<HeatmapEntry>> = BTreeMap::new();
    let mut activities: Vec<ActivityItem> = Vec::new();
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
                        if !entries
                            .iter()
                            .any(|e| e.member_id == member_id && e.summary == summary)
                        {
                            entries.push(HeatmapEntry {
                                member_id: member_id.clone(),
                                summary: summary.clone(),
                            });
                            let target_path = raw_to_wiki.get(&rel).cloned().or_else(|| Some(rel.clone()));
                            activities.push(ActivityItem {
                                date: candidate_date.to_string(),
                                member_id,
                                summary,
                                target_path,
                            });
                        }
                    }
                }
            }
        }
    }

    for b in &bounties {
        let entries = day_map.entry(b.created_at.clone()).or_default();
        let sum = format!("悬赏 {}", b.id);
        if !entries
            .iter()
            .any(|e| e.member_id == b.author_id && e.summary == sum)
        {
            entries.push(HeatmapEntry {
                member_id: b.author_id.clone(),
                summary: sum.clone(),
            });
            if NaiveDate::parse_from_str(&b.created_at, "%Y-%m-%d").is_ok() {
                activities.push(ActivityItem {
                    date: b.created_at.clone(),
                    member_id: b.author_id.clone(),
                    summary: format!("{} · {}", sum, b.title),
                    target_path: None,
                });
            }
        }
    }

    let recent_jobs = db.list_recent_jobs(20).unwrap_or_default();
    for j in &recent_jobs {
        if j.status == "done" {
            let dt = j.updated_at.get(..10).unwrap_or("").to_string();
            if NaiveDate::parse_from_str(&dt, "%Y-%m-%d").is_ok() {
                let entries = day_map.entry(dt.clone()).or_default();
                let label = match j.kind.as_str() {
                    "ingest_pdf" | "catalog_pdf" => "上传讲义 PDF",
                    "commit" => "更新共享 Wiki",
                    "lint" => "知识库巡检",
                    _ => "投递笔记",
                };
                if !entries.iter().any(|e| e.member_id == j.member_id) {
                    entries.push(HeatmapEntry {
                        member_id: j.member_id.clone(),
                        summary: label.to_string(),
                    });
                    activities.push(ActivityItem {
                        date: dt,
                        member_id: j.member_id.clone(),
                        summary: label.to_string(),
                        target_path: None,
                    });
                }
            }
        }
    }

    activities.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| a.member_id.cmp(&b.member_id))
            .then_with(|| a.summary.cmp(&b.summary))
    });
    activities.truncate(120);

    let mut heatmap = Vec::with_capacity(252);
    for offset in 0..252 {
        let d = (start_date + Duration::days(offset))
            .format("%Y-%m-%d")
            .to_string();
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
                "ingest_pdf" | "catalog_pdf" => "PDF 编目入库".to_string(),
                "commit" => "共享 Wiki 提交".to_string(),
                "lint" => "知识库巡检".to_string(),
                _ => "归档原始笔记".to_string(),
            };
            LatestReceipt {
                commit_hash: j.commit_hash.unwrap_or_default(),
                member_id: j.member_id,
                text,
                reverted: j.status == "reverted",
            }
        });

    let today_str = today_date.format("%Y-%m-%d").to_string();
    let dash_graph = build_dashboard_graph(&scanned, &graph.nodes, &books, &bounties, &today_str);

    let dashboard = DashboardData {
        schema_version: 2,
        today: today_str,
        streak,
        members,
        heatmap,
        activities,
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
                if parsed.schema_version >= 2
                    && (!parsed.graph.nodes.is_empty() || !vault_dir.join("graph.json").is_file())
                {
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
    if text_lower.contains(&book.id.to_lowercase()) || text_lower.contains(&book.title.to_lowercase())
    {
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
                "introduction"
                    | "electrodynamics"
                    | "electromagnetism"
                    | "quantum"
                    | "physics"
                    | "david"
                    | "edition"
                    | "press"
            )
            && text_lower.contains(&t)
        {
            return true;
        }
    }
    false
}

fn is_valid_iso_date(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 10 && NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_ok()
}

fn extract_date_from_raw_path(rel_path: &str) -> Option<String> {
    let fname = rel_path.rsplit('/').next().unwrap_or(rel_path);
    if fname.len() >= 10 {
        let cand = &fname[..10];
        if is_valid_iso_date(cand) {
            return Some(cand.to_string());
        }
    }
    None
}

fn build_dashboard_graph(
    scanned: &[ScannedWikiPage],
    graph_nodes: &[GraphNode],
    books: &[BookSummary],
    bounties: &[BountyEntry],
    today_str: &str,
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

    let mut concept_paths: HashSet<String> = HashSet::new();
    let mut slug_to_concept: HashMap<String, String> = HashMap::new();
    let mut title_to_concept: HashMap<String, String> = HashMap::new();
    let mut section_buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut concept_texts: HashMap<String, String> = HashMap::new();
    let mut concept_meta_by_id: HashMap<String, (Option<String>, Vec<String>, Vec<String>)> =
        HashMap::new();
    let mut book_dates: HashMap<String, BTreeSet<String>> = HashMap::new();

    for p in scanned {
        let cid = format!("concept:{}", p.path);
        let citation = p
            .citations
            .first()
            .cloned()
            .or_else(|| extract_citation_from_body(&p.body));
        concept_paths.insert(p.path.clone());

        slug_to_concept.insert(p.slug.to_lowercase(), cid.clone());
        title_to_concept.insert(p.title.to_lowercase(), cid.clone());

        let mut dates_set: BTreeSet<String> = BTreeSet::new();
        for src in &p.sources {
            if let Some(dt) = extract_date_from_raw_path(src) {
                dates_set.insert(dt);
            }
        }
        if is_valid_iso_date(&p.updated) {
            dates_set.insert(p.updated.trim().to_string());
        }
        let active_dates: Vec<String> = dates_set.into_iter().collect();
        let created_at = active_dates
            .first()
            .cloned()
            .or_else(|| is_valid_iso_date(&p.updated).then(|| p.updated.trim().to_string()));

        concept_meta_by_id.insert(
            cid.clone(),
            (created_at.clone(), active_dates.clone(), p.contributors.clone()),
        );

        let search_blob = format!(
            "{} {} {} {}",
            p.title,
            p.tags.join(" "),
            citation.as_deref().unwrap_or(""),
            p.body
        )
        .to_lowercase();
        concept_texts.insert(cid.clone(), search_blob);

        let mut cited_books: HashSet<String> = HashSet::new();
        for cstr in &p.citations {
            if let Some(sec) = extract_section_key(cstr) {
                section_buckets.entry(sec).or_default().push(cid.clone());
            }
            let clower = cstr.to_lowercase();
            for bk in books {
                if text_matches_book(&clower, bk) {
                    cited_books.insert(bk.id.clone());
                    add_edge(cid.clone(), format!("book:{}", bk.id), "cites");
                }
            }
        }
        if p.citations.is_empty() {
            if let Some(ref cstr) = citation {
                if let Some(sec) = extract_section_key(cstr) {
                    section_buckets.entry(sec).or_default().push(cid.clone());
                }
                let clower = cstr.to_lowercase();
                for bk in books {
                    if text_matches_book(&clower, bk) {
                        cited_books.insert(bk.id.clone());
                        add_edge(cid.clone(), format!("book:{}", bk.id), "cites");
                    }
                }
            }
        }
        for bk_id in cited_books {
            let entry = book_dates.entry(bk_id).or_default();
            for d in &active_dates {
                entry.insert(d.clone());
            }
        }

        nodes.push(DashboardGraphNode {
            id: cid,
            kind: "concept".to_string(),
            label: p.title.clone(),
            slug: Some(p.slug.clone()),
            path: Some(p.path.clone()),
            contributors: p.contributors.clone(),
            citation,
            meta: Some(p.updated.clone()),
            created_at,
            active_dates,
        });
    }

    for bk in books {
        let dates_set = book_dates.remove(&bk.id).unwrap_or_default();
        let active_dates: Vec<String> = dates_set.into_iter().collect();
        let created_at = active_dates
            .first()
            .cloned()
            .unwrap_or_else(|| today_str.to_string());
        nodes.push(DashboardGraphNode {
            id: format!("book:{}", bk.id),
            kind: "book".to_string(),
            label: bk.title.clone(),
            slug: Some(bk.id.clone()),
            path: Some(format!("library/books/{}/CATALOG.md", bk.id)),
            contributors: bk.readers.clone(),
            citation: None,
            meta: Some(format!("{} pp", bk.pages)),
            created_at: Some(created_at),
            active_dates,
        });
    }

    struct GapAcc {
        referencing_cids: Vec<String>,
        contributors: Vec<String>,
        active_dates: BTreeSet<String>,
    }
    let mut gap_map: BTreeMap<String, GapAcc> = BTreeMap::new();

    for gn in graph_nodes {
        if !concept_paths.contains(&gn.path) {
            continue;
        }
        let src = format!("concept:{}", gn.path);
        for l in &gn.links {
            let key = normalize_wiki_slug(l).to_lowercase();
            let tail = key.rsplit('/').next().unwrap_or(&key);
            if let Some(dst) = slug_to_concept
                .get(&key)
                .or_else(|| title_to_concept.get(&key))
                .or_else(|| slug_to_concept.get(tail))
            {
                add_edge(src.clone(), dst.clone(), "wikilink");
            } else {
                let gap_slug = normalize_wiki_slug(l);
                if gap_slug.is_empty()
                    || gap_slug.eq_ignore_ascii_case("OPEN_QUESTIONS")
                    || gap_slug.eq_ignore_ascii_case("INDEX")
                    || gap_slug.eq_ignore_ascii_case("SCHEMA")
                    || gap_slug.eq_ignore_ascii_case("LOG")
                    || gap_slug.eq_ignore_ascii_case("SHELF")
                    || gap_slug.eq_ignore_ascii_case("CATALOG")
                {
                    continue;
                }
                let acc = gap_map.entry(gap_slug).or_insert_with(|| GapAcc {
                    referencing_cids: Vec::new(),
                    contributors: Vec::new(),
                    active_dates: BTreeSet::new(),
                });
                if !acc.referencing_cids.contains(&src) {
                    acc.referencing_cids.push(src.clone());
                }
                if let Some((_created, c_dates, c_contribs)) = concept_meta_by_id.get(&src) {
                    for c in c_contribs {
                        if !acc.contributors.contains(c) {
                            acc.contributors.push(c.clone());
                        }
                    }
                    for d in c_dates {
                        acc.active_dates.insert(d.clone());
                    }
                }
            }
        }
    }

    let mut gap_slugs: Vec<String> = Vec::new();
    for (gap_slug, acc) in gap_map {
        let gap_id = format!("gap:{gap_slug}");
        gap_slugs.push(gap_slug.clone());
        let active_dates: Vec<String> = acc.active_dates.into_iter().collect();
        let created_at = active_dates.first().cloned();
        for ref_cid in &acc.referencing_cids {
            add_edge(ref_cid.clone(), gap_id.clone(), "gap");
        }
        nodes.push(DashboardGraphNode {
            id: gap_id,
            kind: "gap".to_string(),
            label: gap_slug.clone(),
            slug: Some(gap_slug),
            path: None,
            contributors: acc.contributors,
            citation: None,
            meta: Some(format!("被 {} 篇引用", acc.referencing_cids.len())),
            created_at,
            active_dates,
        });
    }

    for (_sec, mut group) in section_buckets {
        group.sort();
        group.dedup();
        for pair in group.windows(2) {
            add_edge(pair[0].clone(), pair[1].clone(), "section");
        }
    }

    for b in bounties {
        if b.status == "solved" {
            continue;
        }
        let bid = format!("bounty:{}", b.id);
        let b_cite_lower = b.citation.to_lowercase();
        let b_text_lower = format!("{} {}", b.title, b.citation).to_lowercase();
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
        for gs in &gap_slugs {
            let gs_lower = gs.to_lowercase();
            let gs_spaced = gs_lower.replace('-', " ");
            if b_text_lower.contains(&gs_lower) || b_text_lower.contains(&gs_spaced) {
                add_edge(bid.clone(), format!("gap:{gs}"), "bounty");
            }
        }
        let b_date = is_valid_iso_date(&b.created_at).then(|| b.created_at.trim().to_string());
        nodes.push(DashboardGraphNode {
            id: bid,
            kind: "bounty".to_string(),
            label: format!("{} {}", b.id, b.title),
            slug: Some(b.id.clone()),
            path: Some("wiki/OPEN_QUESTIONS.md".to_string()),
            contributors: vec![b.author_id.clone()],
            citation: Some(b.citation.clone()),
            meta: Some(b.status.clone()),
            created_at: b_date.clone(),
            active_dates: b_date.into_iter().collect(),
        });
    }

    DashboardGraph { nodes, edges }
}

fn extract_raw_paths_from_source(source_md: &str) -> Vec<String> {
    let re = Regex::new(r"`?((?:raw|library)/[^`\r\n\s)]+\.md)`?").unwrap();
    let mut out = Vec::new();
    for cap in re.captures_iter(source_md) {
        let p = cap[1].trim().to_string();
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

pub fn member_from_raw_path(rel_path: &str, fallback_contributors: &[String]) -> String {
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

pub fn read_raw_source_meta(
    vault_dir: &Path,
    rel_path: &str,
    git_remote: Option<&str>,
    git_branch: &str,
) -> RawSourceMeta {
    let norm = normalize_rel_path(Path::new(rel_path.trim().trim_start_matches('/')));
    let mut title = Path::new(&norm)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| norm.clone());
    let mut updated = String::new();
    let mut member_id = member_from_raw_path(&norm, &[]);

    if let Ok(full) = safe_vault_path(vault_dir, &norm) {
        if full.is_file() {
            if let Ok(txt) = fs::read_to_string(&full) {
                let (fm, body) = parse_frontmatter(&txt);
                title = extract_title(&fm, body, &norm);
                updated = fm.updated.trim().to_string();
                member_id = member_from_raw_path(&norm, &fm.contributors);
            }
        }
    }

    RawSourceMeta {
        url: resolve_github_blob_url(git_remote, git_branch, &norm),
        path: norm,
        member_id,
        title,
        updated,
    }
}

pub fn read_raw_note_on_demand(
    vault_dir: &Path,
    rel_path: &str,
    git_remote: Option<&str>,
    git_branch: &str,
) -> Result<RawNoteView> {
    let norm = normalize_rel_path(Path::new(rel_path.trim().trim_start_matches('/')));
    if !norm.starts_with("raw/") && !norm.starts_with("library/") {
        bail!("only raw/ or library/ paths can be fetched via app_raw_note");
    }
    let full = safe_vault_path(vault_dir, &norm)?;
    if !full.is_file() {
        bail!("raw source '{norm}' not found");
    }
    let raw_txt = fs::read_to_string(&full)?;
    let (fm, body) = parse_frontmatter(&raw_txt);
    let title = extract_title(&fm, body, &norm);
    let member_id = member_from_raw_path(&norm, &fm.contributors);
    Ok(RawNoteView {
        url: resolve_github_blob_url(git_remote, git_branch, &norm),
        path: norm,
        member_id,
        title,
        updated: fm.updated,
        markdown: body.trim().to_string(),
    })
}

pub fn resolve_wiki_file_path(vault_dir: &Path, target: &str) -> Option<(String, PathBuf)> {
    let slug = normalize_wiki_slug(target);
    if slug.is_empty() {
        return None;
    }
    let candidates = [
        format!("wiki/{slug}.md"),
        format!("wiki/concepts/{slug}.md"),
        format!("wiki/topics/{slug}.md"),
    ];
    for rel in candidates {
        if let Ok(full) = safe_vault_path(vault_dir, &rel) {
            if full.is_file() {
                return Some((rel, full));
            }
        }
    }
    None
}

pub fn inspect_note_on_demand(
    vault_dir: &Path,
    db: &Db,
    git_remote: Option<&str>,
    git_branch: &str,
    target_path: &str,
) -> Result<InspectPayload> {
    let clean_target = normalize_rel_path(Path::new(target_path.trim().trim_start_matches('/')));
    let mut resolved_wiki: Option<(String, PathBuf)> = None;
    let mut source_paths: Vec<String> = Vec::new();

    if clean_target.starts_with("raw/") || clean_target.starts_with("library/") {
        source_paths.push(clean_target.clone());
        if let Ok(slugs) = db.find_wiki_slugs_for_raw(&clean_target) {
            if let Some(first_slug) = slugs.first() {
                resolved_wiki = resolve_wiki_file_path(vault_dir, first_slug);
            }
        }
        if resolved_wiki.is_none() {
            for p in scan_wiki_pages(vault_dir) {
                if p.sources.iter().any(|s| s == &clean_target) {
                    if let Ok(full) = safe_vault_path(vault_dir, &p.path) {
                        resolved_wiki = Some((p.path, full));
                        break;
                    }
                }
            }
        }
    } else {
        resolved_wiki = resolve_wiki_file_path(vault_dir, &clean_target);
        if resolved_wiki.is_none() {
            let full = safe_vault_path(vault_dir, &clean_target)?;
            if !full.is_file() {
                bail!("page '{clean_target}' not found");
            }
            resolved_wiki = Some((clean_target.clone(), full));
        }
    }

    let mut polished: Option<PolishedNoteView> = None;
    let mut wiki_rel_for_graph: Option<String> = None;

    if let Some((wrel, wfull)) = resolved_wiki {
        let raw_txt = fs::read_to_string(&wfull)?;
        let (fm, body) = parse_frontmatter(&raw_txt);
        let slug = normalize_wiki_slug(&wrel);
        let title = extract_title(&fm, body, &wrel);
        let mut sources = dedupe_preserving_order(&fm.sources);
        if sources.is_empty() {
            sources = resolve_legacy_source_wrappers(vault_dir, body);
        }
        for s in &sources {
            if !source_paths.contains(s) {
                source_paths.push(s.clone());
            }
        }
        let citations = if !fm.citations.is_empty() {
            dedupe_preserving_order(&fm.citations)
        } else {
            extract_citations_from_body(body)
        };
        let links = derive_wiki_links(&fm.links, body, &slug);
        let contributors = derive_contributors(&sources, &fm.contributors);
        wiki_rel_for_graph = Some(wrel.clone());
        polished = Some(PolishedNoteView {
            slug,
            url: resolve_github_blob_url(git_remote, git_branch, &wrel),
            path: wrel,
            title,
            contributors,
            tags: dedupe_preserving_order(&fm.tags),
            links,
            citations: citations.clone(),
            updated: fm.updated,
            citation: citations.into_iter().next(),
            markdown: body.trim().to_string(),
        });
    }

    let raw_sources: Vec<RawSourceMeta> = source_paths
        .iter()
        .map(|s| read_raw_source_meta(vault_dir, s, git_remote, git_branch))
        .collect();

    let dash = load_or_build_dashboard(vault_dir, db)?;
    let focus_id = wiki_rel_for_graph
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
        raw_sources,
        related,
        members: dash.members,
    })
}

pub fn parse_catalog_chapters(catalog_path: &Path) -> Result<Vec<CatalogChapter>> {
    let text = fs::read_to_string(catalog_path)?;
    // Matches both the 3-column jump table and legacy 5-column chapter table
    let row_re = Regex::new(
        r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*pp\.\s*(\d+)-(\d+)\s*\|",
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
    download_url: Option<String>,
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

    let dash = load_or_build_dashboard(vault_dir, db)?;
    Ok(PdfViewPayload {
        mode: "pdf".to_string(),
        book_slug: book.id,
        title: book.title,
        page,
        total_pages,
        chapters,
        download_url,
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
