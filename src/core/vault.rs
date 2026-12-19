pub use crate::core::bounty::{next_bounty_id, parse_open_questions, BountyEntry};
use crate::core::db::{Db, MemberRecord, WikiNodeInput};
use anyhow::{bail, Context, Result};
use chrono::{Duration, NaiveDate, Utc};
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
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
    #[serde(default, skip_serializing)]
    pub colib_revision: Option<RawRevision>,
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

pub use super::revisions::RawRevision;
pub type ScannedWikiPage = WikiNodeInput;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrateReport {
    pub migrated_pages: Vec<String>,
    pub removed_legacy_files: usize,
    pub removed_source_wrappers: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub path: String,
    pub slug: String,
    #[serde(default)]
    pub content_hash: String,
    #[serde(default)]
    pub revision: u64,
    pub title: String,
    pub doc_type: String,
    pub links: Vec<String>,
    pub backlinks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GraphData {
    pub generated_at: String,
    pub nodes: Vec<GraphNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogChapter {
    pub num: u32,
    pub title: String,
    pub start_page: u32,
    pub end_page: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BookSummary {
    pub id: String,
    pub title: String,
    pub uploader_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated: String,
    pub pages: u32,
    pub kind: String,
    pub readers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardMember {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub light_color: String,
    pub dark_color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeatmapEntry {
    pub member_id: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeatmapDay {
    pub date: String,
    pub entries: Vec<HeatmapEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LatestReceipt {
    pub commit_hash: String,
    pub member_id: String,
    pub text: String,
    pub reverted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_dates: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DashboardGraphEdge {
    pub source: String,
    pub target: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DashboardGraph {
    #[serde(default)]
    pub nodes: Vec<DashboardGraphNode>,
    #[serde(default)]
    pub edges: Vec<DashboardGraphEdge>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityItem {
    pub date: String,
    pub member_id: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardData {
    #[serde(default)]
    pub schema_version: u32,
    pub today: String,
    pub members: Vec<DashboardMember>,
    pub heatmap: Vec<HeatmapDay>,
    /// Before the rolling window, keep only days with actual activity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier_days: Vec<HeatmapDay>,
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
    #[serde(default)]
    pub base_sha: String,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub withdrawn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<RawRevision>,
    pub path: String,
    pub member_id: String,
    pub title: String,
    pub updated: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawNoteView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<RawRevision>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raw_history: Vec<RawSourceMeta>,
    pub related: Vec<DashboardGraphNode>,
    pub members: Vec<DashboardMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfViewPayload {
    pub mode: String,
    pub book_slug: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated: String,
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
- 作者修订须用 `raw.revision_of` 指向本人最新版，服务端另存 `--v2.md` 等完整原稿，在原稿头部的 `colib_revision` 保留前版、首稿与修订日。首稿日期只计算一次。
- 手写稿只归档作者核对后的转写文字。用 `raw.kind="handwritten"` 和 `raw.transcription_confirmed=true`，正文不可遗留待核标记。
- 导入旧笔记用 `raw.note_date` 指定已核实的原稿日期（YYYY-MM-DD）。省略时使用 UTC 当天。Git 和操作回执仍保留实际提交时间。
- `wiki/<slug>.md` 为扁平共享概念页。每份投稿都要关联至少一页中文 Wiki。一句想法也可以，原稿按原样保存。成员的本地 Agent 整理或合并 Wiki，提交到个人待确认区，由本人在看板核对后发布。
- `library/books/<book_slug>/`：PDF 馆藏编目，按需下载或按页预览。

## 2. 极简 5 字段 YAML Frontmatter（`wiki/<slug>.md`）
仅保留以下 5 个字段（`title` 由正文首行 `# H1` 决定，`contributors` 由 `sources` 自动推导）：
- `tags`: 至少 4 个不同的检索词，建议 4–8 个中英文关键词与别名（用于精确检索）
- `links`: 关联概念页 slug 列表（用于图谱连边与缺口识别）
- `sources`: 溯源路径列表（指向 `raw/<member>/...` 或 `library/...`）
- `citations` 存放已有的教材或论文出处。新稿没有相关引文时填写 `[]`，更新时保留原有有效记录。
- `updated` 为最近学习或修订日期 `YYYY-MM-DD`。补入旧稿不会调早已有日期。

## 3. 以原稿为依据
- 默认只核对笔记，标明 `[@成员id, YYYY-MM-DD · raw/<成员>/...]`。本次原稿与 Wiki 同交可使用 `{{colib:raw-citation}}`。
- 原稿已有的教材引文注明「原稿所引」。不要为补引证查书架、下载或解析 PDF。仅在成员明确要求核对教材原页时访问对应内容，按所见填写 `[《书名》§章节, p.页码]`。

## 4. 悬赏墙（OPEN_QUESTIONS.md）
- 成员投递的问题可通过 `commit(bounty={action:"open", ...})` 编号为 `Q-NNN` 上墙。
- 查看详情不会接榜。用 `claim` 接榜，提交前可用 `release` 退出。多人可同时作答。发榜时可选奖品与奖励范围，线下兑现。
- 用单个题号读取题面和讨论。接榜人用 `bounty={action:"submit", bounty_id:"Q-NNN", message:"方案"}` 提交。已有题面时携带 `body_sha`，补充时携带本人的上一轮 `submission_id`。Agent 的 `review` 只提供参考。
- 发榜人可反复请求补充或采纳多份方案。采纳后保持开放，只有发榜人可在采纳至少一份后归档。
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

// Readers of a shared vault must see a complete old or new file during a
// refresh. Use a sibling so the rename is on the same filesystem.
pub(super) fn replace_file(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Result<()> {
    let path = path.as_ref();
    let tmp = path.with_file_name(format!(".colib-{:016x}.tmp", rand::random::<u64>()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = file.write_all(contents.as_ref());
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
    }
    Ok(())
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
            Component::Normal(s) => {
                if s.to_string_lossy().eq_ignore_ascii_case(".git") {
                    bail!("repository metadata is not a vault document");
                }
                clean.push(s);
                if vault_dir.join(&clean).is_symlink() {
                    bail!("vault documents cannot follow symbolic links");
                }
            }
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
        "" | "index"
            | "index.md"
            | "log"
            | "log.md"
            | "schema"
            | "schema.md"
            | "open_questions"
            | "open_questions.md"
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
    } else if remote.starts_with("https://github.com/") || remote.starts_with("http://github.com/")
    {
        remote
            .trim_end_matches(".git")
            .trim_end_matches('/')
            .to_string()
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
        let is_unreserved = b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~');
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
    write_if_missing(
        &vault_dir.join("INDEX.md"),
        "# CoLib 知识库总目录\n\n_暂无概念页。_\n",
    )?;
    write_if_missing(&vault_dir.join("LOG.md"), "# CoLib 变更日志\n\n")?;
    write_if_missing(
        &vault_dir.join("library").join("SHELF.md"),
        "# CoLib 图书馆书架\n\n_暂无馆藏教材或讲义。_\n",
    )?;
    write_if_missing(
        &vault_dir.join("wiki").join("OPEN_QUESTIONS.md"),
        "# 悬赏墙 Open Questions\n\n## 待解\n\n## 解答中\n\n## 已解决\n",
    )?;
    write_if_missing(
        &vault_dir.join("graph.json"),
        "{\n  \"generated_at\": \"\",\n  \"nodes\": []\n}\n",
    )?;
    write_if_missing(
        &vault_dir.join("dashboard-data.json"),
        "{\n  \"today\": \"\",\n  \"members\": [],\n  \"heatmap\": [],\n  \"bounties\": [],\n  \"books\": [],\n  \"latest_receipt\": null\n}\n",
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

/// A single blank line separates our metadata from the archive. Do not
/// trim the author's code indentation or Markdown hard breaks.
pub(super) fn parse_raw_markdown(raw: &str) -> (DocFrontmatter, &str) {
    let (fm, body) = parse_frontmatter(raw);
    let body = if body.len() < raw.trim_start_matches('\u{feff}').len() {
        body.strip_prefix("\r\n")
            .or_else(|| body.strip_prefix('\n'))
            .unwrap_or(body)
    } else {
        body
    };
    (fm, body)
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
        colib_revision: None,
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
    render_raw_with_revision(title, member_id, kind, updated, body, None)
}

pub(super) fn render_raw_with_revision(
    title: &str,
    member_id: &str,
    kind: &str,
    updated: &str,
    body: &str,
    revision: Option<&RawRevision>,
) -> String {
    // Preserve the submitted text verbatim, including Markdown indentation
    // and hard line breaks. The archive supplies metadata and a missing H1.
    let header = if body.lines().any(|line| line.trim_start().starts_with("# ")) {
        String::new()
    } else {
        format!("# {}\n\n", title.trim())
    };
    let kind = serde_json::to_string(kind).expect("string serialization");
    let owner = serde_json::to_string(member_id).expect("string serialization");
    let version = revision
        .map(|r| {
            format!(
                "colib_revision: {}\n",
                serde_json::to_string(r).expect("raw revision")
            )
        })
        .unwrap_or_default();
    format!("---\ntags: [{kind}]\ncontributors: [{owner}]\nupdated: \"{updated}\"\n{version}---\n\n{header}{body}")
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

static WIKILINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\]|#]+)(?:#[^\]|]+)?(?:\|([^\]]+))?\]\]").unwrap());

// Only explicit Chinese aliases are display candidates. Never invent a
// translation, expose a paragraph as a label, or rewrite the actual link.
fn wiki_gap_labels(body: &str) -> HashMap<String, &str> {
    let mut labels = HashMap::new();
    if !body.contains('|') {
        return labels;
    }
    for cap in WIKILINK.captures_iter(body) {
        let Some(alias) = cap.get(2).map(|m| m.as_str().trim()) else {
            continue;
        };
        if alias.contains(['\r', '\n', '<', '>', '['])
            || alias.chars().take(49).count() > 48
            || !alias
                .chars()
                .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        {
            continue;
        }
        labels.entry(normalize_wiki_slug(&cap[1])).or_insert(alias);
    }
    labels
}

pub fn extract_wikilinks(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    for cap in WIKILINK.captures_iter(text) {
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
    static BRACKET_CITATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[(《[^\]\r\n]+》[^\]]*)\]").unwrap());
    for cap in BRACKET_CITATION.captures_iter(body) {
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

    // Files are read afresh, so external edits, title aliases and deletes
    // are never inferred solely from a timestamp. Bound large scans to a
    // handful of parallel chunks using the pool already used for PDFs.
    let paths: Vec<_> = WalkDir::new(&wiki_dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|s| s == "md"))
        .map(|e| e.into_path())
        .collect();
    let read = |p: PathBuf| -> Option<(bool, ScannedWikiPage)> {
        let p = p.as_path();
        let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
        if rel == "wiki/OPEN_QUESTIONS.md"
            || rel.starts_with("wiki/maintenance/")
            || rel.starts_with("wiki/sources/")
        {
            return None;
        }
        let is_flat = !rel.starts_with("wiki/concepts/") && !rel.starts_with("wiki/topics/");
        let slug = normalize_wiki_slug(&rel);
        if slug.is_empty() {
            return None;
        }

        let raw_text = fs::read_to_string(p).ok()?;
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
            slug,
            path: rel,
            title,
            tags,
            links,
            sources,
            citations,
            contributors,
            updated,
            body: body_raw.trim().to_string(),
            content_hash: hash,
        };

        Some((is_flat, page))
    };
    let chunk_size = paths.len().div_ceil(8).max(48);
    let parsed: Vec<_> = if paths.len() < 96 {
        paths.into_iter().filter_map(read).collect()
    } else {
        paths
            .into_par_iter()
            .with_min_len(chunk_size)
            .filter_map(read)
            .collect()
    };
    let mut by_slug: BTreeMap<String, (bool, ScannedWikiPage)> = BTreeMap::new();
    for (is_flat, page) in parsed {
        match by_slug.get(&page.slug) {
            Some((existing_flat, _)) if *existing_flat && !is_flat => {}
            _ => {
                by_slug.insert(page.slug.clone(), (is_flat, page));
            }
        }
    }

    let mut pages: Vec<_> = by_slug.into_values().map(|(_, p)| p).collect();
    resolve_graph_links(&mut pages);
    pages
}

// Resolve once on the in-memory snapshot. SQLite, backlinks and both visual
// views then agree on exactly which targets exist. The source files stay intact.
fn resolve_graph_links(pages: &mut [ScannedWikiPage]) {
    let mut slugs = HashMap::with_capacity(pages.len());
    let mut titles = HashMap::with_capacity(pages.len());
    for page in pages.iter() {
        slugs.insert(page.slug.to_lowercase(), page.slug.clone());
        titles
            .entry(page.title.to_lowercase())
            .and_modify(|value| *value = None) // An ambiguous title cannot identify a page.
            .or_insert_with(|| Some(page.slug.clone()));
    }
    for page in pages {
        let mut seen = HashSet::new();
        page.links.retain_mut(|link| {
            let key = link.to_lowercase();
            let resolved = slugs
                .get(&key)
                .or_else(|| titles.get(&key).and_then(Option::as_ref))
                .or_else(|| key.rsplit_once('/').and_then(|(_, tail)| slugs.get(tail)));
            let Some(slug) = resolved else {
                return !matches!(
                    key.as_str(),
                    "" | "index" | "open_questions" | "schema" | "log" | "shelf" | "catalog"
                );
            };
            if *slug == page.slug || !seen.insert(slug) {
                return false;
            }
            if slug != link {
                link.clone_from(slug);
            }
            true
        });
    }
}

pub fn migrate_flat_wiki(vault_dir: &Path) -> Result<MigrateReport> {
    init_vault(vault_dir)?;
    let wiki_dir = vault_dir.join("wiki");

    // 1. Index all wiki/sources/*.md wrapper files -> underlying raw/ or library/ paths
    let mut wrapper_to_raw: HashMap<String, Vec<String>> = HashMap::new();
    let mut source_wrappers_to_remove: Vec<PathBuf> = Vec::new();
    let sources_dir = wiki_dir.join("sources");
    if sources_dir.exists() {
        for entry in WalkDir::new(&sources_dir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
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
                    .filter(|t| {
                        !matches!(
                            t.trim().to_lowercase().as_str(),
                            "note" | "concept" | "topic"
                        )
                    })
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
            let has_h1 = clean_body.lines().any(|l| l.trim_start().starts_with("# "));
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
    replace_file(log_path, existing)?;
    Ok(())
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
        "---\ntitle: {}\ntype: book_catalog\nuploader: {}\npages: {}\nkind: {}\nupdated: \"{}\"\n---\n\n# {}\n\n- 上传者：@{}\n- 总页数：{}\n- 类型：{}\n",
        serde_json::to_string(title)?,
        serde_json::to_string(uploader_id)?,
        pages,
        serde_json::to_string(kind)?,
        Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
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
    replace_file(&catalog_path, md)?;
    Ok(catalog_path)
}

pub fn parse_book_catalog(catalog_path: &Path) -> Result<Option<BookSummary>> {
    if !catalog_path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(catalog_path)?;
    Ok(Some(book_metadata(catalog_path, &text)))
}

fn book_metadata(catalog_path: &Path, text: &str) -> BookSummary {
    let (fm, body) = parse_frontmatter(text);
    let slug = catalog_path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut uploader_id = fm.contributors.first().cloned().unwrap_or_default();
    let mut pages = 0u32;
    let mut kind = "pdf".to_string();
    // Metadata precedes the first heading. Bookmarks and body examples cannot override it.
    for line in text
        .lines()
        .take_while(|line| !line.trim_start().starts_with("# "))
    {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("uploader:") {
            uploader_id = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = t.strip_prefix("pages:") {
            pages = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = t.strip_prefix("kind:") {
            kind = serde_json::from_str(v.trim())
                .unwrap_or_else(|_| v.trim().trim_matches('"').to_string());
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

    BookSummary {
        id: slug.clone(),
        title: extract_title(&fm, body, &slug),
        uploader_id,
        updated: fm.updated,
        pages,
        kind,
        readers,
        download_url: None,
    }
}

pub(super) fn list_book_catalogs(vault_dir: &Path) -> Result<Vec<BookSummary>> {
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
    books.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));

    Ok(books)
}

fn write_shelf(vault_dir: &Path, books: &[BookSummary]) -> Result<()> {
    let mut shelf_md = String::from("# CoLib 图书馆书架\n\n");
    if books.is_empty() {
        shelf_md.push_str("_暂无馆藏教材或讲义。_\n");
    } else {
        for b in books {
            shelf_md.push_str(&format!(
                "- [[library/books/{}/CATALOG.md|{}]] · {} 页 · 上传者 @{}\n",
                b.id, b.title, b.pages, b.uploader_id
            ));
        }
    }
    let library = safe_vault_path(vault_dir, "library")?;
    fs::create_dir_all(&library)?;
    replace_file(library.join("SHELF.md"), shelf_md)?;

    Ok(())
}

fn dashboard_members(db: &Db) -> Vec<DashboardMember> {
    let db_members = db.list_members().unwrap_or_default();
    db_members
        .into_iter()
        .filter(|m| !m.revoked)
        .map(|m| DashboardMember {
            id: m.id,
            display_name: m.display_name,
            role: m.role,
            light_color: m.light_color,
            dark_color: m.dark_color,
        })
        .collect()
}

/// A PDF has no Wiki edges. Replace one catalogue row and leave the graph,
/// search index, and raw activity scan untouched for bulk library imports.
pub(super) fn refresh_book_snapshot(vault_dir: &Path, db: &Db, catalog: &Path) -> Result<()> {
    let book = parse_book_catalog(catalog)?.context("new catalogue missing")?;
    let mut dash = load_or_build_dashboard(vault_dir, db)?;
    dash.books.retain(|b| b.id != book.id);
    dash.books.push(book);
    dash.books
        .sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));
    write_shelf(vault_dir, &dash.books)?;
    save_dashboard_snapshot(vault_dir, db, &mut dash)
}

pub fn rebuild_derived_files(vault_dir: &Path, db: &Db) -> Result<DashboardData> {
    rebuild_vault(vault_dir, db).map(|(dashboard, _)| dashboard)
}

/// Update the index and all derived files from the same Markdown snapshot.
pub fn rebuild_vault(vault_dir: &Path, db: &Db) -> Result<(DashboardData, usize)> {
    rebuild_scanned(vault_dir, db, &scan_wiki_pages(vault_dir))
}

pub(super) fn rebuild_scanned(
    vault_dir: &Path,
    db: &Db,
    scanned: &[ScannedWikiPage],
) -> Result<(DashboardData, usize)> {
    fs::create_dir_all(vault_dir)?;
    let indexed = db.replace_wiki_graph_index(scanned)?;

    let mut backlinks_map: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for page in scanned {
        for target in &page.links {
            backlinks_map.entry(target).or_default().insert(&page.path);
        }
    }
    // A wiki date has day precision. Keep a tie-breaker in the Git snapshot
    // so reindexing, copying the vault, or touching a file cannot reorder it.
    // Pages written together share a revision. An old graph starts as one batch.
    let mut graph = load_graph(vault_dir).unwrap_or_default();
    let previous: HashMap<_, _> = graph.nodes.iter().map(|n| (n.slug.as_str(), n)).collect();
    let next = previous
        .values()
        .map(|n| n.revision)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let nodes: Vec<GraphNode> = scanned
        .iter()
        .map(|p| GraphNode {
            path: p.path.clone(),
            slug: p.slug.clone(),
            content_hash: p.content_hash.clone(),
            revision: previous
                .get(p.slug.as_str())
                .filter(|n| n.content_hash == p.content_hash)
                .map_or(next, |n| n.revision),
            title: p.title.clone(),
            doc_type: "concept".to_string(),
            links: p.links.clone(),
            backlinks: backlinks_map
                .remove(p.slug.as_str())
                .unwrap_or_default()
                .into_iter()
                .map(str::to_owned)
                .collect(),
        })
        .collect();

    // A startup reindex must leave the tracked snapshot clean. The timestamp
    // belongs to the last graph change, even when the SQLite index is new.
    let graph_changed = graph.generated_at.is_empty() || graph.nodes != nodes;
    if graph_changed {
        graph.nodes = nodes;
        graph.generated_at = Utc::now().to_rfc3339();
        replace_file(
            vault_dir.join("graph.json"),
            serde_json::to_string_pretty(&graph)?,
        )?;
    }

    // Flat deterministic INDEX.md
    let mut index_md = String::from("# CoLib 知识库总目录\n\n");
    if scanned.is_empty() {
        index_md.push_str("_暂无概念页。_\n\n");
    } else {
        for p in scanned {
            let tags_str = if p.tags.is_empty() {
                String::new()
            } else {
                format!(
                    "`{}`",
                    p.tags
                        .iter()
                        .take(4)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" · ")
                )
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
    replace_file(vault_dir.join("INDEX.md"), index_md)?;

    let books = list_book_catalogs(vault_dir)?;
    write_shelf(vault_dir, &books)?;
    let bounties = parse_open_questions(vault_dir)?;
    let members = dashboard_members(db);

    let mut raw_to_wiki: HashMap<String, String> = HashMap::new();
    for p in scanned {
        for src in &p.sources {
            raw_to_wiki
                .entry(src.clone())
                .or_insert_with(|| p.path.clone());
        }
    }

    let today_date = Utc::now().date_naive();

    let mut day_map: BTreeMap<String, Vec<HeatmapEntry>> = BTreeMap::new();
    let mut activities: Vec<ActivityItem> = Vec::new();
    let raw_dir = vault_dir.join("raw");
    if raw_dir.exists() {
        for entry in WalkDir::new(&raw_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            if super::revisions::is_revision(vault_dir, &rel) {
                continue;
            }
            if let Some(item) = raw_activity(&rel, raw_to_wiki.get(&rel)) {
                add_activity(
                    day_map.entry(item.date.clone()).or_default(),
                    &mut activities,
                    item,
                    None,
                );
            }
        }
    }
    for entry in &bounties {
        let (item, label) = bounty_activity(entry);
        add_activity(
            day_map.entry(item.date.clone()).or_default(),
            &mut activities,
            item,
            Some(label),
        );
    }

    let today_str = today_date.format("%Y-%m-%d").to_string();
    let dash_graph = build_dashboard_graph(scanned, &graph.nodes);

    let (heatmap, earlier_days) = rolling_heatmap(today_date, day_map);
    let mut dashboard = DashboardData {
        schema_version: 3,
        today: today_str,
        members,
        heatmap,
        earlier_days,
        activities,
        bounties,
        books,
        latest_receipt: None,
        graph: dash_graph,
    };
    // Compare both projections as a reader would see them. A new calendar
    // day, the previous Git commit landing, or device registration alone
    // must not dirty a clean vault on startup. Still repair stale sources.
    refresh_dashboard_activity(&mut dashboard, db)?;
    if !graph_changed {
        if let Some(mut prior) = read_dashboard_snapshot(vault_dir) {
            refresh_dashboard_activity(&mut prior, db)?;
            if prior == dashboard {
                return Ok((dashboard, indexed));
            }
        }
    }
    write_dashboard_snapshot(vault_dir, &dashboard)?;
    Ok((dashboard, indexed))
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

fn raw_activity(path: &str, target: Option<&String>) -> Option<ActivityItem> {
    let member = path.strip_prefix("raw/")?.split_once('/')?.0;
    let file = path.rsplit('/').next()?.strip_suffix(".md")?;
    let date = file.get(..10)?;
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let label = file[10..].trim_start_matches('-').replace('-', " ");
    Some(ActivityItem {
        date: date.into(),
        member_id: member.into(),
        summary: if label.is_empty() {
            "投递学习笔记".into()
        } else {
            label
        },
        target_path: Some(target.map(String::as_str).unwrap_or(path).into()),
    })
}

fn bounty_activity(b: &BountyEntry) -> (ActivityItem, String) {
    let label = format!("悬赏 {}", b.id);
    (
        ActivityItem {
            date: b.created_at.clone(),
            member_id: b.author_id.clone(),
            summary: format!("{label} · {}", b.title),
            target_path: None,
        },
        label,
    )
}

fn add_activity(
    entries: &mut Vec<HeatmapEntry>,
    activities: &mut Vec<ActivityItem>,
    item: ActivityItem,
    short: Option<String>,
) {
    let summary = short.unwrap_or_else(|| item.summary.clone());
    if entries
        .iter()
        .any(|e| e.member_id == item.member_id && e.summary == summary)
    {
        return;
    }
    entries.push(HeatmapEntry {
        member_id: item.member_id.clone(),
        summary,
        target_path: None,
    });
    activities.push(item);
}

pub fn count_distinct_members(entries: &[HeatmapEntry]) -> usize {
    let mut ids: HashSet<&str> = HashSet::new();
    for e in entries {
        ids.insert(e.member_id.as_str());
    }
    ids.len()
}

fn rolling_heatmap(
    today: NaiveDate,
    mut entries: BTreeMap<String, Vec<HeatmapEntry>>,
) -> (Vec<HeatmapDay>, Vec<HeatmapDay>) {
    let recent = (0..252)
        .rev()
        .map(|days_ago| {
            let date = (today - Duration::days(days_ago)).to_string();
            HeatmapDay {
                entries: entries.remove(&date).unwrap_or_default(),
                date,
            }
        })
        .collect();
    let end = today.to_string();
    let earlier = entries
        .into_iter()
        .filter(|(date, entries)| date < &end && !entries.is_empty())
        .map(|(date, entries)| HeatmapDay { date, entries })
        .collect();
    (recent, earlier)
}

// Git determines the commit hash after dashboard-data.json has been staged.
// Overlay receipts on live reads without rewriting the vault or rebuilding the graph.
pub fn refresh_dashboard_activity(dashboard: &mut DashboardData, db: &Db) -> Result<()> {
    // Joining or revoking an account is a DB-only operation. Keep it out of
    // Git history until the next normal snapshot and show it on live reads.
    dashboard.members = dashboard_members(db);
    advance_calendar(dashboard);
    overlay_jobs(dashboard, db)
}

fn advance_calendar(dashboard: &mut DashboardData) {
    let today = Utc::now().date_naive();
    if dashboard.today != today.to_string() {
        let old = std::mem::take(&mut dashboard.heatmap)
            .into_iter()
            .chain(std::mem::take(&mut dashboard.earlier_days))
            .map(|day| (day.date, day.entries))
            .collect();
        (dashboard.heatmap, dashboard.earlier_days) = rolling_heatmap(today, old);
        dashboard.today = today.to_string();
    }
}

fn overlay_jobs(dashboard: &mut DashboardData, db: &Db) -> Result<()> {
    let recent_jobs = db.list_recent_jobs(20)?;
    for job in recent_jobs.iter().filter(|job| job.status == "done") {
        // The original already contributes on its study day. Receipt times
        // are audit information and must not light up the day of import.
        if matches!(job.kind.as_str(), "raw_archive" | "raw_commit") {
            continue;
        }
        let Some(date) = job.updated_at.get(..10) else {
            continue;
        };
        let Ok(index) = dashboard
            .heatmap
            .binary_search_by(|day| day.date.as_str().cmp(date))
        else {
            continue;
        };
        let entries = &mut dashboard.heatmap[index].entries;
        if entries.iter().any(|entry| entry.member_id == job.member_id) {
            continue;
        }
        let label = match job.kind.as_str() {
            "ingest_pdf" | "catalog_pdf" => "上传讲义 PDF",
            "commit" => "更新共享 Wiki",
            "bounty" => "悬赏更新",
            "lint" => "知识库巡检",
            _ => "投递笔记",
        };
        entries.push(HeatmapEntry {
            member_id: job.member_id.clone(),
            summary: label.to_string(),
            target_path: None,
        });
        dashboard.activities.push(ActivityItem {
            date: date.to_string(),
            member_id: job.member_id.clone(),
            summary: label.to_string(),
            target_path: None,
        });
    }
    dashboard.activities.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| a.member_id.cmp(&b.member_id))
            .then_with(|| a.summary.cmp(&b.summary))
    });
    // An old note must remain clickable after leaving the 120-item feed.
    // Store its target only once, on the matching calendar entry.
    let cutoff = dashboard.activities.len().min(120);
    for item in dashboard.activities.drain(cutoff..) {
        let Some(target) = item.target_path else {
            continue;
        };
        let days = if dashboard
            .heatmap
            .first()
            .is_some_and(|first| item.date < first.date)
        {
            &mut dashboard.earlier_days
        } else {
            &mut dashboard.heatmap
        };
        if let Ok(index) = days.binary_search_by(|day| day.date.cmp(&item.date)) {
            if let Some(entry) = days[index]
                .entries
                .iter_mut()
                .find(|entry| entry.member_id == item.member_id && entry.summary == item.summary)
            {
                entry.target_path = Some(target);
            }
        }
    }

    dashboard.latest_receipt = recent_jobs
        .into_iter()
        .find(|j| (j.status == "done" || j.status == "reverted") && j.commit_hash.is_some())
        .map(|j| {
            let text = match j.kind.as_str() {
                "ingest_pdf" | "catalog_pdf" => "PDF 编目入库".to_string(),
                "commit" | "raw_commit" => "共享 Wiki 提交".to_string(),
                "bounty" => "悬赏更新".to_string(),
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

    Ok(())
}

/// Neither a new immutable original nor a ticket changes the Wiki graph.
/// Reuse the same activity helpers as a full rebuild, including UTC rollover.
pub(super) fn refresh_activity_snapshot(
    vault_dir: &Path,
    db: &Db,
    raw: Option<&str>,
    bounty: Option<&BountyEntry>,
) -> Result<()> {
    let mut dash = load_or_build_dashboard(vault_dir, db)?;
    advance_calendar(&mut dash);
    let mut items = Vec::with_capacity(2);
    if let Some(item) = raw
        .filter(|path| !super::revisions::is_revision(vault_dir, path))
        .and_then(|path| raw_activity(path, None))
    {
        items.push((item, None));
    }
    if let Some(entry) = bounty {
        dash.bounties = parse_open_questions(vault_dir)?;
        let (item, label) = bounty_activity(entry);
        items.push((item, Some(label)));
    }
    for (item, summary) in items {
        let day = match dash.heatmap.binary_search_by(|d| d.date.cmp(&item.date)) {
            Ok(i) => &mut dash.heatmap[i],
            Err(0) => {
                let earlier = &mut dash.earlier_days;
                let index = earlier
                    .binary_search_by(|d| d.date.cmp(&item.date))
                    .unwrap_or_else(|i| {
                        earlier.insert(
                            i,
                            HeatmapDay {
                                date: item.date.clone(),
                                entries: Vec::new(),
                            },
                        );
                        i
                    });
                &mut earlier[index]
            }
            Err(_) => continue,
        };
        add_activity(&mut day.entries, &mut dash.activities, item, summary);
    }
    save_dashboard_snapshot(vault_dir, db, &mut dash)
}

fn save_dashboard_snapshot(vault_dir: &Path, db: &Db, dash: &mut DashboardData) -> Result<()> {
    refresh_dashboard_activity(dash, db)?;
    write_dashboard_snapshot(vault_dir, dash)
}

fn write_dashboard_snapshot(vault_dir: &Path, dash: &DashboardData) -> Result<()> {
    replace_file(
        vault_dir.join("dashboard-data.json"),
        serde_json::to_vec_pretty(dash)?,
    )?;
    Ok(())
}

fn read_dashboard_snapshot(vault_dir: &Path) -> Option<DashboardData> {
    let bytes = fs::read(vault_dir.join("dashboard-data.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn load_or_build_dashboard(vault_dir: &Path, db: &Db) -> Result<DashboardData> {
    if let Some(parsed) = read_dashboard_snapshot(vault_dir) {
        if parsed.schema_version >= 3 && (!parsed.graph.nodes.is_empty() || !db.has_wiki_nodes()?) {
            return Ok(parsed);
        }
    }
    rebuild_derived_files(vault_dir, db)
}

fn extract_citation_from_body(body: &str) -> Option<String> {
    static LIST_CITATION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^-\s*\[([^\]]+)\]").unwrap());
    for cap in LIST_CITATION.captures_iter(body) {
        let cand = cap[1].trim();
        if !cand.is_empty() && !cand.starts_with('@') && !cand.starts_with('_') {
            return Some(cand.to_string());
        }
    }
    None
}

fn extract_section_key(text: &str) -> Option<String> {
    // A section number alone is not a shared reference: two textbooks can
    // both have §1.4.2, and §1.4.2 and §1.4.3 name different subsections.
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*(\d+(?:\.\d+)*[a-zA-Z]?)").unwrap());
    let (prefix, rest) = text.split_once('§')?;
    let book = match prefix.rsplit_once('《') {
        Some((_, title)) => title.split_once('》')?.0,
        None => prefix.trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '[' | ',' | '，' | ':' | '：')
        }),
    };
    let title = book.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return None;
    }
    let section = NUMBER.captures(rest)?;
    Some(format!("{}§{}", title.to_lowercase(), &section[1]))
}

pub(super) fn is_valid_iso_date(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.len() == 10 && NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_ok()
}

fn extract_date_from_raw_path(rel_path: &str) -> Option<String> {
    let fname = rel_path.rsplit('/').next().unwrap_or(rel_path);
    if let Some(cand) = fname.get(..10) {
        if is_valid_iso_date(cand) {
            return Some(cand.to_string());
        }
    }
    None
}

fn build_dashboard_graph(scanned: &[ScannedWikiPage], indexed: &[GraphNode]) -> DashboardGraph {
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

    let mut slug_to_concept = HashMap::with_capacity(scanned.len());
    let mut section_buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (p, index) in scanned.iter().zip(indexed) {
        let cid = format!("concept:{}", p.path);
        let citation = p
            .citations
            .first()
            .cloned()
            .or_else(|| extract_citation_from_body(&p.body));

        slug_to_concept.insert(p.slug.as_str(), nodes.len());

        let mut dates_set: BTreeSet<String> = BTreeSet::new();
        for src in &p.sources {
            if let Some(dt) = extract_date_from_raw_path(src) {
                dates_set.insert(dt);
            }
        }
        let updated_at = is_valid_iso_date(&p.updated).then(|| p.updated.trim().to_string());
        if let Some(date) = &updated_at {
            dates_set.insert(date.clone());
        }
        let active_dates: Vec<String> = dates_set.into_iter().collect();
        let created_at = active_dates.first().cloned();

        let citations = if p.citations.is_empty() {
            citation.as_slice()
        } else {
            &p.citations
        };
        for section in citations.iter().filter_map(|s| extract_section_key(s)) {
            section_buckets
                .entry(section)
                .or_default()
                .push(cid.clone());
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
            updated_at: updated_at.or_else(|| active_dates.last().cloned()),
            revision: index.revision,
            active_dates,
        });
    }

    struct GapAcc {
        label: Option<String>,
        referencing_cids: Vec<String>,
        contributors: Vec<String>,
        active_dates: BTreeSet<String>,
        latest: (Option<String>, u64),
    }
    let mut gap_map: BTreeMap<String, GapAcc> = BTreeMap::new();

    // Concept nodes follow the same slug-sorted order as the scanned pages.
    // The first usable alias wins deterministically across different authors.
    for (page, concept) in scanned.iter().zip(&nodes) {
        let src = &concept.id;
        let mut labels = None;
        for gap_slug in &page.links {
            if let Some(&index) = slug_to_concept.get(gap_slug.as_str()) {
                add_edge(src.clone(), nodes[index].id.clone(), "wikilink");
            } else {
                let acc = gap_map.entry(gap_slug.clone()).or_insert_with(|| GapAcc {
                    label: None,
                    referencing_cids: Vec::new(),
                    contributors: Vec::new(),
                    active_dates: BTreeSet::new(),
                    latest: (None, 0),
                });
                if acc.label.is_none() {
                    acc.label = labels
                        .get_or_insert_with(|| wiki_gap_labels(&page.body))
                        .get(gap_slug)
                        .map(|s| (*s).to_string());
                }
                acc.referencing_cids.push(src.clone());
                if (concept.updated_at.as_ref(), concept.revision)
                    > (acc.latest.0.as_ref(), acc.latest.1)
                {
                    acc.latest = (concept.updated_at.clone(), concept.revision);
                }
                for c in &concept.contributors {
                    if !acc.contributors.contains(c) {
                        acc.contributors.push(c.clone());
                    }
                }
                acc.active_dates
                    .extend(concept.active_dates.iter().cloned());
            }
        }
    }

    for (gap_slug, acc) in gap_map {
        let gap_id = format!("gap:{gap_slug}");
        let active_dates: Vec<String> = acc.active_dates.into_iter().collect();
        let created_at = active_dates.first().cloned();
        for ref_cid in &acc.referencing_cids {
            add_edge(ref_cid.clone(), gap_id.clone(), "gap");
        }
        nodes.push(DashboardGraphNode {
            id: gap_id,
            kind: "gap".to_string(),
            label: acc.label.unwrap_or_else(|| gap_slug.clone()),
            slug: Some(gap_slug),
            path: None,
            contributors: acc.contributors,
            citation: None,
            meta: Some(format!("被 {} 篇引用", acc.referencing_cids.len())),
            created_at,
            updated_at: acc.latest.0,
            revision: acc.latest.1,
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

    DashboardGraph { nodes, edges }
}

fn extract_raw_paths_from_source(source_md: &str) -> Vec<String> {
    static SOURCE_PATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"`?((?:raw|library)/[^`\r\n\s)]+\.md)`?").unwrap());
    let mut out = Vec::new();
    for cap in SOURCE_PATH.captures_iter(source_md) {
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

// Most archives begin with a short frontmatter block and an H1. Read
// complete UTF-8 lines through that heading, not the entire derivation.
// Legacy files without a heading still use the normal title fallback.
pub(super) fn source_header(full: &Path) -> std::io::Result<String> {
    let mut reader = BufReader::new(fs::File::open(full)?);
    let mut header = String::new();
    let mut in_yaml = false;
    loop {
        let start = header.len();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        let line = header[start..].trim_start_matches('\u{feff}').trim_end();
        if start == 0 && line == "---" {
            in_yaml = true;
        } else if in_yaml {
            if line == "---" {
                in_yaml = false;
            }
        } else if line.trim_start().starts_with("# ") {
            break;
        }
    }
    Ok(header)
}

pub fn read_raw_source_meta(
    vault_dir: &Path,
    rel_path: &str,
    git_remote: Option<&str>,
    git_branch: &str,
) -> RawSourceMeta {
    let norm = normalize_rel_path(Path::new(rel_path.trim().trim_start_matches('/')));
    let header = safe_vault_path(vault_dir, &norm)
        .ok()
        .filter(|path| path.is_file())
        .and_then(|path| source_header(&path).ok())
        .unwrap_or_default();
    let (fm, body) = parse_frontmatter(&header);
    RawSourceMeta {
        withdrawn: false,
        url: resolve_github_blob_url(git_remote, git_branch, &norm),
        title: extract_title(&fm, body, &norm),
        revision: fm.colib_revision,
        member_id: member_from_raw_path(&norm, &fm.contributors),
        path: norm,
        updated: fm.updated.trim().to_string(),
    }
}

pub fn read_raw_note_on_demand(
    vault_dir: &Path,
    rel_path: &str,
    git_remote: Option<&str>,
    git_branch: &str,
) -> Result<RawNoteView> {
    let norm = normalize_rel_path(Path::new(rel_path.trim().trim_start_matches('/')));
    if !norm.ends_with(".md") || (!norm.starts_with("raw/") && !norm.starts_with("library/")) {
        bail!("only raw/ or library/ paths can be fetched via app_raw_note");
    }
    let full = safe_vault_path(vault_dir, &norm)?;
    if !full.is_file() {
        bail!("raw source '{norm}' not found");
    }
    let raw_txt = fs::read_to_string(&full)?;
    let (fm, body) = parse_raw_markdown(&raw_txt);
    let title = extract_title(&fm, body, &norm);
    let member_id = member_from_raw_path(&norm, &fm.contributors);
    Ok(RawNoteView {
        revision: fm.colib_revision,
        url: resolve_github_blob_url(git_remote, git_branch, &norm),
        path: norm,
        member_id,
        title,
        updated: fm.updated,
        markdown: body.to_string(),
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

pub(super) fn inspect_note_on_demand(
    vault_dir: &Path,
    db: &Db,
    snapshot: &super::snapshot::Snapshot,
    git_remote: Option<&str>,
    git_branch: &str,
    target_path: &str,
) -> Result<InspectPayload> {
    let clean_target = normalize_rel_path(Path::new(target_path.trim().trim_start_matches('/')));
    let mut resolved_wiki: Option<(String, PathBuf)> = None;
    let mut source_paths: Vec<String> = Vec::new();

    if clean_target.starts_with("raw/") || clean_target.starts_with("library/") {
        source_paths.push(clean_target.clone());
        if let Some(first) = db.find_wiki_slugs_for_raw(&clean_target)?.first() {
            resolved_wiki = resolve_wiki_file_path(vault_dir, first);
        }
        if !clean_target.ends_with(".md") || !safe_vault_path(vault_dir, &clean_target)?.is_file() {
            bail!("source '{clean_target}' is not a Markdown document");
        }
    } else {
        resolved_wiki = resolve_wiki_file_path(vault_dir, &clean_target);
        if resolved_wiki.is_none() {
            if !matches!(
                clean_target.as_str(),
                "SCHEMA.md" | "INDEX.md" | "LOG.md" | "wiki/OPEN_QUESTIONS.md"
            ) {
                bail!("page '{clean_target}' not found");
            }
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
            base_sha: content_sha256(&raw_txt),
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

    let mut raw_sources: Vec<RawSourceMeta> = source_paths
        .iter()
        .map(|s| read_raw_source_meta(vault_dir, s, git_remote, git_branch))
        .collect();

    for source in &mut raw_sources {
        if source.updated.is_empty() && db.is_withdrawn(&source.path)? {
            source.withdrawn = true;
            source.url = None;
            source.title = "原稿已撤回".to_owned();
        }
    }
    // Keep uncited versions out of the Wiki's citation list and export.
    let mut raw_history =
        super::revisions::related_editions(vault_dir, &raw_sources, git_remote, git_branch);
    if polished.is_none() && !raw_history.is_empty() {
        // An original-only page is one family. A direct link stays selected
        // via preferred_raw, even if a more recent edition is available.
        raw_sources.append(&mut raw_history);
        raw_sources.sort_by_key(|s| std::cmp::Reverse(s.revision.as_ref().map(|v| v.number)));
    }

    let related = wiki_rel_for_graph
        .map(|path| snapshot.related(&format!("concept:{path}")))
        .unwrap_or_default();
    Ok(InspectPayload {
        mode: "note".to_string(),
        polished,
        raw_sources,
        raw_history,
        related,
        members: dashboard_members(db),
    })
}

pub fn parse_catalog_chapters(catalog_path: &Path) -> Result<Vec<CatalogChapter>> {
    Ok(catalog_chapters(&fs::read_to_string(catalog_path)?))
}

fn catalog_chapters(text: &str) -> Vec<CatalogChapter> {
    // Matches both the 3-column jump table and legacy 5-column chapter table
    static CHAPTER_ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*pp\.\s*(\d+)-(\d+)\s*\|").unwrap()
    });
    let mut chapters = Vec::new();
    for line in text.lines() {
        if let Some(cap) = CHAPTER_ROW.captures(line.trim()) {
            chapters.push(CatalogChapter {
                num: cap[1].parse().unwrap_or(1),
                title: cap[2].trim().to_string(),
                start_page: cap[3].parse().unwrap_or(1),
                end_page: cap[4].parse().unwrap_or(1),
            });
        }
    }
    chapters
}

pub(super) fn validate_book_slug(book_slug: &str) -> Result<()> {
    if book_slug.is_empty()
        || book_slug == "."
        || book_slug.contains("..")
        || book_slug.contains(['/', '\\', ':'])
        || book_slug.chars().any(char::is_control)
    {
        bail!("invalid book_slug '{book_slug}'");
    }
    Ok(())
}

pub fn build_pdf_view(
    vault_dir: &Path,
    db: &Db,
    book_slug: &str,
    requested_page: Option<u32>,
    requested_chapter: Option<u32>,
    download_url: Option<String>,
) -> Result<PdfViewPayload> {
    validate_book_slug(book_slug)?;
    let catalog_path = vault_dir
        .join("library")
        .join("books")
        .join(book_slug)
        .join("CATALOG.md");
    let raw = fs::read_to_string(&catalog_path)
        .with_context(|| format!("book '{book_slug}' not found in library"))?;
    let book = book_metadata(&catalog_path, &raw);
    let chapters = catalog_chapters(&raw);

    let mut page = requested_page.unwrap_or(1);
    if let Some(ch_num) = requested_chapter {
        if let Some(ch) = chapters.iter().find(|c| c.num == ch_num) {
            page = ch.start_page;
        }
    }
    let total_pages = book.pages.max(1);
    page = page.clamp(1, total_pages);

    Ok(PdfViewPayload {
        mode: "pdf".to_string(),
        book_slug: book.id,
        title: book.title,
        updated: book.updated,
        page,
        total_pages,
        chapters,
        download_url,
        members: dashboard_members(db),
    })
}

pub fn load_graph(vault_dir: &Path) -> Result<GraphData> {
    let p = vault_dir.join("graph.json");
    if !p.exists() {
        return Ok(GraphData::default());
    }
    let text = fs::read_to_string(p).context("failed to read graph.json")?;
    Ok(serde_json::from_str(&text)?)
}
