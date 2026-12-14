use crate::config::AppConfig;
use crate::db::{Db, MemberRecord};
use crate::gemini::AiBackend;
use crate::librarian::{
    revert_commit_safe, run_lint, IngestChapterPayload, LibrarianHandle, SubmitMdPayload,
};
use crate::polaris::render_mcp_panel_html;
use crate::search::{find_study_peers, search_library};
use crate::vault::{
    extract_wikilinks, load_graph, normalize_rel_path, parse_book_catalog, parse_frontmatter,
    rebuild_derived_files, safe_vault_path, slugify, DocFrontmatter,
};
use anyhow::{anyhow, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use walkdir::WalkDir;

const PANEL_URI: &str = "ui://colib/panel.html";
const PROTOCOL_VERSION: &str = "2025-03-26";

const SERVER_INSTRUCTIONS: &str = r#"CoLib 是多人共学小组的 AI 图书管理员知识库。
请遵循以下工作习惯：
1. 三层渐进检索：先用 `library_overview` 看总目录与书架，再用 `search_library` 混合检索定位相关页面与页码，最后用 `read_page` 读取完整概念页。
2. 回答同伴学习动态：当用户问“谁在和我学一样的东西/最近大家在看什么”时，调用 `find_study_peers` 与 `get_recent_activity`，用自然语言清晰回答。
3. 双层引证规范：回答学习问题时必须明确区分 [馆藏权威出处: 《书名》§章节, p.页码] 与 [小组共学理解: @成员, 日期]。
4. 投稿与回写：把用户笔记、推导结论或未解问题归档时调用 `submit_markdown`；大体积 PDF 请走 `curl -F` 流式上传到 `/api/upload`（不要把 PDF 转成 base64 塞进对话）。"#;

#[derive(Debug, Deserialize)]
pub struct JsonRpcRequest {
    #[serde(default)]
    pub jsonrpc: Option<String>,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
}

pub async fn handle_rpc(
    config: Arc<AppConfig>,
    db: Db,
    ai: Arc<dyn AiBackend>,
    librarian: LibrarianHandle,
    member: &MemberRecord,
    req: JsonRpcRequest,
) -> Option<JsonRpcResponse> {
    let id = req.id.clone();

    // Notifications (no id) require no JSON-RPC response
    if id.is_none() && req.method.starts_with("notifications/") {
        return None;
    }

    let res = dispatch_method(config, db, ai, librarian, member, &req.method, req.params).await;
    Some(match res {
        Ok(val) => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(val),
            error: None,
        },
        Err((code, message)) => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError { code, message }),
        },
    })
}

async fn dispatch_method(
    config: Arc<AppConfig>,
    db: Db,
    ai: Arc<dyn AiBackend>,
    librarian: LibrarianHandle,
    member: &MemberRecord,
    method: &str,
    params: Option<Value>,
) -> std::result::Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false },
                "prompts": { "listChanged": false }
            },
            "serverInfo": {
                "name": "colib",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": SERVER_INSTRUCTIONS
        })),
        "notifications/initialized" => Ok(json!({})),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": list_tools(member.role == "admin") })),
        "tools/call" => {
            let p = params.ok_or((-32602, "missing params".to_string()))?;
            let name = p["name"]
                .as_str()
                .ok_or((-32602, "missing tool name".to_string()))?;
            let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match call_tool(config, db, ai, librarian, member, name, args).await {
                Ok(result) => Ok(result),
                Err(e) => Ok(tool_error(&e.to_string())),
            }
        }
        "resources/list" => Ok(json!({
            "resources": [{
                "uri": PANEL_URI,
                "name": "CoLib Companion Panel",
                "description": "Compact 380px Shopify Polaris companion panel for CoLib",
                "mimeType": "text/html;profile=mcp-app"
            }]
        })),
        "resources/read" => {
            let p = params.ok_or((-32602, "missing params".to_string()))?;
            let uri = p["uri"]
                .as_str()
                .ok_or((-32602, "missing resource uri".to_string()))?;
            if uri != PANEL_URI {
                return Err((-32602, format!("unknown resource uri '{uri}'")));
            }
            Ok(json!({
                "contents": [{
                    "uri": PANEL_URI,
                    "mimeType": "text/html;profile=mcp-app",
                    "text": render_mcp_panel_html(),
                    "_meta": {
                        "ui": {
                            "prefersBorder": false
                        }
                    }
                }]
            }))
        }
        "prompts/list" => Ok(json!({
            "prompts": [
                {
                    "name": "ask-library",
                    "description": "使用三层渐进检索与双层引证格式查阅共学库与馆藏教材",
                    "arguments": [{ "name": "question", "required": true }]
                },
                {
                    "name": "study-peers",
                    "description": "查看近期谁在和你学习相同的主题或教材章节",
                    "arguments": [{ "name": "topic", "required": false }]
                },
                {
                    "name": "contribute-insight",
                    "description": "将当前对话中的推导、思路或待解疑问沉淀入共学库",
                    "arguments": [{ "name": "title", "required": true }]
                }
            ]
        })),
        "prompts/get" => {
            let p = params.ok_or((-32602, "missing params".to_string()))?;
            let name = p["name"]
                .as_str()
                .ok_or((-32602, "missing prompt name".to_string()))?;
            let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match name {
                "ask-library" => {
                    let q = args["question"].as_str().unwrap_or("请检索相关概念");
                    Ok(json!({
                        "messages": [{
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": format!("请先调用 `library_overview` 和 `search_library` 查找《{q}》，再用 `read_page` 读取完整概念页。回答时严格区分 [馆藏权威出处] 与 [小组共学理解]。")
                            }
                        }]
                    }))
                }
                "study-peers" => {
                    let topic = args["topic"].as_str().unwrap_or("");
                    Ok(json!({
                        "messages": [{
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": format!("请调用 `find_study_peers`（topic=\"{topic}\"）和 `get_recent_activity`，告诉我最近小组里谁在学同一块内容、各自在关注什么问题。")
                            }
                        }]
                    }))
                }
                "contribute-insight" => {
                    let title = args["title"].as_str().unwrap_or("学习推导小结");
                    Ok(json!({
                        "messages": [{
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": format!("请将我们刚才讨论的核心推导与边界条件整理为结构化 Markdown，标题为《{title}》，然后调用 `submit_markdown` 归档进 CoLib。")
                            }
                        }]
                    }))
                }
                _ => Err((-32602, format!("unknown prompt '{name}'"))),
            }
        }
        other => Err((-32601, format!("method '{other}' not found"))),
    }
}

fn list_tools(is_admin: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "library_overview",
            "description": "Read the wiki table of contents (INDEX.md), bookshelf summary (SHELF.md), and open bounties.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "search_library",
            "description": "3-layer hybrid search (FTS5 English + Chinese trigram + 768d semantic vectors with RRF fusion).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "mode": { "type": "string", "enum": ["hybrid", "keyword", "semantic"], "default": "hybrid" },
                    "scope": { "type": "string", "enum": ["all", "wiki", "library", "raw"], "default": "all" },
                    "limit": { "type": "integer", "default": 8 }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "read_page",
            "description": "Read full Markdown content of a vault page along with outgoing wikilinks and incoming backlinks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative vault path, e.g. wiki/concepts/gauss-law.md" }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "list_pages",
            "description": "List Markdown pages under wiki/, library/, or raw/ with optional contributor or tag filter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prefix": { "type": "string", "default": "wiki/" },
                    "contributor": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "find_study_peers",
            "description": "Find which group members have been studying overlapping topics, chapters, or open questions recently.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "topic": { "type": "string" },
                    "days": { "type": "integer", "default": 14 }
                }
            }
        }),
        json!({
            "name": "get_recent_activity",
            "description": "Inspect recent Librarian queue jobs, newly integrated materials, and open bounties.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "default": 10 }
                }
            }
        }),
        json!({
            "name": "submit_markdown",
            "description": "Submit a Markdown note, question (bounty), or conversation insight to your isolated raw/<member>/ area for async Librarian integration.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "content": { "type": "string" },
                    "kind": { "type": "string", "enum": ["note", "question", "insight"], "default": "note" },
                    "library_citation": { "type": "string" }
                },
                "required": ["title", "content"]
            }
        }),
        json!({
            "name": "list_library",
            "description": "List all uploaded PDF textbooks and lecture handouts in the Library along with chapter ingestion status.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "ingest_chapter",
            "description": "Trigger on-demand high-fidelity Gemini transcription and Wiki integration for a specific chapter of a cataloged Library book.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "book_slug": { "type": "string" },
                    "chapter_num": { "type": "integer" },
                    "high_quality": { "type": "boolean", "default": false }
                },
                "required": ["book_slug", "chapter_num"]
            }
        }),
        json!({
            "name": "check_job",
            "description": "Check the status, affected pages, and Git commit hash of a Librarian background job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job_id": { "type": "string" }
                },
                "required": ["job_id"]
            }
        }),
        json!({
            "name": "open_dashboard",
            "description": "Open the compact 380px Shopify Polaris CoLib companion panel (heatmap, open bounties, bookshelf, latest receipt).",
            "inputSchema": { "type": "object", "properties": {} },
            "_meta": {
                "ui": { "resourceUri": PANEL_URI },
                "com.google.antigravity/ui": {
                    "entrypoints": [
                        { "type": "aux_pane", "title": "CoLib" },
                        { "type": "global", "title": "CoLib" }
                    ]
                }
            }
        }),
    ];

    if is_admin {
        tools.push(json!({
            "name": "revert_commit",
            "description": "[Admin] Safely git-revert a Librarian commit (or job_id) and rebuild derived indexes while preserving raw submissions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "description": "Git commit hash or job_id" }
                },
                "required": ["target"]
            }
        }));
        tools.push(json!({
            "name": "trigger_lint",
            "description": "[Admin] Run a Librarian health patrol (broken wikilinks, orphan concepts, optional semantic duplicate scan).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "full_semantic": { "type": "boolean", "default": false }
                }
            }
        }));
    }

    tools
}

async fn call_tool(
    config: Arc<AppConfig>,
    db: Db,
    ai: Arc<dyn AiBackend>,
    librarian: LibrarianHandle,
    member: &MemberRecord,
    name: &str,
    args: Value,
) -> Result<Value> {
    let vault_dir = &config.vault_dir;

    match name {
        "library_overview" => {
            let index_md = fs::read_to_string(vault_dir.join("INDEX.md")).unwrap_or_default();
            let shelf_md =
                fs::read_to_string(vault_dir.join("library").join("SHELF.md")).unwrap_or_default();
            let oq_md = fs::read_to_string(vault_dir.join("wiki").join("OPEN_QUESTIONS.md"))
                .unwrap_or_default();
            let text = format!("{index_md}\n---\n{shelf_md}\n---\n{oq_md}");
            Ok(tool_ok(&text))
        }
        "search_library" => {
            let query = args["query"]
                .as_str()
                .ok_or_else(|| anyhow!("query is required"))?;
            let mode = args["mode"].as_str().unwrap_or("hybrid");
            let scope = args["scope"].as_str().unwrap_or("all");
            let limit = args["limit"].as_u64().unwrap_or(8).clamp(1, 25) as usize;
            let hits = search_library(vault_dir, &db, ai.as_ref(), query, mode, scope, limit).await?;
            if hits.is_empty() {
                return Ok(tool_ok(&format!("未检索到与 \"{query}\" 直接匹配的内容。")));
            }
            let mut out = format!("检索 \"{query}\"（mode={mode}, scope={scope}）命中 {} 条：\n\n", hits.len());
            for (i, h) in hits.iter().enumerate() {
                let page_note = h
                    .page_anchor
                    .map(|p| format!(" (p.{p})"))
                    .unwrap_or_default();
                let bl = if h.backlinks.is_empty() {
                    String::new()
                } else {
                    format!(" | 链入: {}", h.backlinks.join(", "))
                };
                out.push_str(&format!(
                    "{}. **{}** `{}` · 小节 `{}`{}{}\n   {}\n\n",
                    i + 1,
                    h.title,
                    h.path,
                    h.heading,
                    page_note,
                    bl,
                    h.snippet.replace('\n', " ")
                ));
            }
            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "hits": hits }
            }))
        }
        "read_page" => {
            let rel = args["path"]
                .as_str()
                .ok_or_else(|| anyhow!("path is required"))?;
            let full = safe_vault_path(vault_dir, rel)?;
            if !full.is_file() {
                return Err(anyhow!("page '{rel}' not found"));
            }
            let content = fs::read_to_string(&full)?;
            let links = extract_wikilinks(&content);
            let graph = load_graph(vault_dir).unwrap_or(crate::vault::GraphData {
                generated_at: String::new(),
                nodes: Vec::new(),
            });
            let norm = normalize_rel_path(Path::new(rel));
            let backlinks = graph
                .nodes
                .into_iter()
                .find(|n| n.path == norm)
                .map(|n| n.backlinks)
                .unwrap_or_default();

            let text = format!(
                "路径：`{norm}`\n出链：{}\n反向链入：{}\n\n---\n\n{}",
                if links.is_empty() { "无".to_string() } else { links.join(", ") },
                if backlinks.is_empty() { "无".to_string() } else { backlinks.join(", ") },
                content
            );
            Ok(tool_ok(&text))
        }
        "list_pages" => {
            let prefix = args["prefix"].as_str().unwrap_or("wiki/");
            let contributor_flt = args["contributor"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let mut lines = Vec::new();
            let base = safe_vault_path(vault_dir, prefix)?;
            if base.exists() {
                for entry in WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
                    let p = entry.path();
                    if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
                        let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                        let txt = fs::read_to_string(p).unwrap_or_default();
                        let (fm, _) = parse_frontmatter(&txt);
                        if let Some(cf) = contributor_flt {
                            if !fm.contributors.iter().any(|c| c == cf) && !rel.starts_with(&format!("raw/{cf}/")) {
                                continue;
                            }
                        }
                        lines.push(format!("- `{}` — {}", rel, if fm.title.is_empty() { rel.clone() } else { fm.title }));
                    }
                }
            }
            lines.sort();
            let text = if lines.is_empty() {
                "暂无匹配页面。".to_string()
            } else {
                lines.join("\n")
            };
            Ok(tool_ok(&text))
        }
        "find_study_peers" => {
            let topic = args["topic"].as_str();
            let days = args["days"].as_i64().unwrap_or(14);
            let topics = find_study_peers(vault_dir, &db, topic, days)?;
            if topics.is_empty() {
                return Ok(tool_ok("近期暂无同频共学记录。"));
            }
            let mut out = format!("近 {days} 天共学同频动态：\n\n");
            for t in &topics {
                out.push_str(&format!("### {} (`{}`)\n", t.topic, t.path));
                for p in &t.peers {
                    let items = if p.recent_items.is_empty() {
                        "参与编辑".to_string()
                    } else {
                        p.recent_items.join("；")
                    };
                    out.push_str(&format!("- **{}** (@{}, {}): {}\n", p.display_name, p.member_id, p.last_active, items));
                }
                out.push('\n');
            }
            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "topics": topics }
            }))
        }
        "get_recent_activity" => {
            let limit = args["limit"].as_u64().unwrap_or(10).clamp(1, 30) as usize;
            let jobs = db.list_recent_jobs(limit)?;
            if jobs.is_empty() {
                return Ok(tool_ok("暂无后台整理任务记录。"));
            }
            let mut out = String::from("近期图书管理员动态：\n\n");
            for j in &jobs {
                let commit = j.commit_hash.as_deref().unwrap_or("—");
                out.push_str(&format!(
                    "- `{}` | {} | @{} | 状态: **{}** | commit: `{}` | {}\n",
                    j.id, j.kind, j.member_id, j.status, commit, j.updated_at
                ));
            }
            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "jobs": jobs }
            }))
        }
        "submit_markdown" => {
            if !db.check_and_record_rate_limit(&member.id, config.member_hourly_limit)? {
                return Err(anyhow!("hourly submission limit reached for @{}", member.id));
            }
            let title = args["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("title is required"))?;
            let content = args["content"]
                .as_str()
                .ok_or_else(|| anyhow!("content is required"))?;
            if content.len() > config.max_md_bytes {
                return Err(anyhow!("markdown content exceeds {} bytes limit", config.max_md_bytes));
            }
            let kind = args["kind"].as_str().unwrap_or("note");
            let citation = args["library_citation"].as_str().map(str::to_string);

            let now = Utc::now();
            let year = now.format("%Y").to_string();
            let date_str = now.format("%Y-%m-%d").to_string();
            let slug = slugify(title);
            let raw_rel = format!("raw/{}/{year}/{date_str}-{slug}.md", member.id);
            let raw_full = safe_vault_path(vault_dir, &raw_rel)?;
            if let Some(parent) = raw_full.parent() {
                fs::create_dir_all(parent)?;
            }

            let fm = DocFrontmatter {
                title: title.to_string(),
                doc_type: format!("raw_{kind}"),
                summary: String::new(),
                tags: vec![kind.to_string()],
                contributors: vec![member.id.clone()],
                updated: date_str,
            };
            let full_md = crate::vault::render_with_frontmatter(&fm, content)?;
            fs::write(&raw_full, full_md)?;

            let job_id = format!("job-{}", now.format("%Y%m%d%H%M%S%3f"));
            let payload = SubmitMdPayload {
                raw_rel_path: raw_rel.clone(),
                title: title.to_string(),
                kind: kind.to_string(),
                library_citation: citation,
            };
            db.enqueue_job(
                &job_id,
                "ingest_md",
                &member.id,
                &serde_json::to_string(&payload)?,
            )?;
            librarian.wake();

            let msg = format!(
                "已接收 @{} 的投稿并进入图书管理员整理队列。\n- job_id: `{job_id}`\n- raw_path: `{raw_rel}`\n- status: `queued`",
                member.id
            );
            Ok(json!({
                "content": [{ "type": "text", "text": msg }],
                "structuredContent": {
                    "job_id": job_id,
                    "raw_path": raw_rel,
                    "status": "queued",
                    "member_id": member.id
                }
            }))
        }
        "list_library" => {
            let books_dir = vault_dir.join("library").join("books");
            let mut books = Vec::new();
            if books_dir.exists() {
                for entry in fs::read_dir(&books_dir)? {
                    let p = entry?.path();
                    if p.is_dir() {
                        if let Some(b) = parse_book_catalog(&p.join("CATALOG.md"))? {
                            books.push(b);
                        }
                    }
                }
            }
            if books.is_empty() {
                return Ok(tool_ok("图书馆暂无已上架教材或讲义。"));
            }
            let mut out = String::from("图书馆藏书目录：\n\n");
            for b in &books {
                out.push_str(&format!(
                    "- **{}** (`{}`) · {}/{} 章已入库 · {} 页 · 上传者 @{}\n",
                    b.title, b.id, b.done_chapters, b.total_chapters, b.pages, b.uploader_id
                ));
            }
            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "books": books }
            }))
        }
        "ingest_chapter" => {
            let book_slug = args["book_slug"]
                .as_str()
                .ok_or_else(|| anyhow!("book_slug is required"))?;
            let chapter_num = args["chapter_num"]
                .as_u64()
                .ok_or_else(|| anyhow!("chapter_num is required"))? as u32;
            let high_quality = args["high_quality"].as_bool().unwrap_or(false);

            let catalog_rel = format!("library/books/{book_slug}/CATALOG.md");
            let catalog_full = safe_vault_path(vault_dir, &catalog_rel)?;
            if !catalog_full.exists() {
                return Err(anyhow!("book '{book_slug}' not found in library"));
            }

            let job_id = format!("job-{}", Utc::now().format("%Y%m%d%H%M%S%3f"));
            let payload = IngestChapterPayload {
                book_slug: book_slug.to_string(),
                chapter_num,
                high_quality,
            };
            db.enqueue_job(
                &job_id,
                "ingest_chapter",
                &member.id,
                &serde_json::to_string(&payload)?,
            )?;
            librarian.wake();

            let msg = format!(
                "已把《{book_slug}》第 {chapter_num} 章加入高保真解析队列。\n- job_id: `{job_id}`\n- status: `queued`"
            );
            Ok(json!({
                "content": [{ "type": "text", "text": msg }],
                "structuredContent": { "job_id": job_id, "status": "queued" }
            }))
        }
        "check_job" => {
            let job_id = args["job_id"]
                .as_str()
                .ok_or_else(|| anyhow!("job_id is required"))?;
            let job = db
                .get_job(job_id)?
                .ok_or_else(|| anyhow!("job '{job_id}' not found"))?;
            let text = format!(
                "任务 `{}` | 类型 `{}` | 状态 **{}** | commit `{}`{}",
                job.id,
                job.kind,
                job.status,
                job.commit_hash.as_deref().unwrap_or("—"),
                job.error_message
                    .as_deref()
                    .map(|e| format!("\n错误: {e}"))
                    .unwrap_or_default()
            );
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": { "job": job }
            }))
        }
        "open_dashboard" => {
            let dash = rebuild_derived_files(vault_dir, &db)?;
            let today_count = dash
                .heatmap
                .last()
                .map(|d| d.entries.len())
                .unwrap_or(0);
            let open_bounties: Vec<_> = dash
                .bounties
                .iter()
                .filter(|b| b.status == "open")
                .take(3)
                .collect();
            let mut summary = format!(
                "CoLib 共学看板 · 今日 {} 人在学 · 连学 {} 天\n",
                today_count, dash.streak
            );
            if !open_bounties.is_empty() {
                summary.push_str("\n待解悬赏：\n");
                for b in open_bounties {
                    summary.push_str(&format!("- {} (@{}): {}\n", b.id, b.author_id, b.title));
                }
            }
            if !dash.books.is_empty() {
                summary.push_str("\n图书馆：\n");
                for bk in &dash.books {
                    summary.push_str(&format!(
                        "- {} ({}/{} 章)\n",
                        bk.title, bk.done_chapters, bk.total_chapters
                    ));
                }
            }
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": dash
            }))
        }
        "revert_commit" => {
            if member.role != "admin" {
                return Err(anyhow!("admin role required to revert commits"));
            }
            let target = args["target"]
                .as_str()
                .ok_or_else(|| anyhow!("target commit hash or job_id is required"))?;
            let (reverted, new_hash) =
                revert_commit_safe(&config, &db, ai.as_ref(), &member.id, target).await?;
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": format!("已一键安全回滚 `{reverted}` -> 新提交 `{new_hash}`，已保留原始 raw 投稿并重建索引。")
                }],
                "structuredContent": {
                    "reverted_commit": reverted,
                    "revert_commit": new_hash
                }
            }))
        }
        "trigger_lint" => {
            if member.role != "admin" {
                return Err(anyhow!("admin role required to trigger lint"));
            }
            let full_semantic = args["full_semantic"].as_bool().unwrap_or(false);
            let (report_rel, summary) =
                run_lint(vault_dir, &db, ai.as_ref(), full_semantic).await?;
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": { "report_path": report_rel }
            }))
        }
        other => Err(anyhow!("unknown tool '{other}'")),
    }
}

fn tool_ok(text: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }]
    })
}

fn tool_error(msg: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": format!("错误：{msg}") }],
        "isError": true
    })
}
