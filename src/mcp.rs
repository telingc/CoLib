use crate::config::AppConfig;
use crate::db::{Db, MemberRecord};
use crate::gemini::AiBackend;
use crate::librarian::{
    revert_commit_safe, run_lint, IngestChapterPayload, LibrarianHandle, SubmitMdPayload,
};
use crate::ui::render_mcp_panel_html;
use crate::search::{find_study_peers, search_library};
use crate::vault::{
    build_pdf_view, count_distinct_members, extract_wikilinks, inspect_note_pair, load_graph,
    load_or_build_dashboard, normalize_rel_path, parse_book_catalog, parse_frontmatter,
    parse_open_questions, safe_vault_path, slugify, DocFrontmatter,
};
use anyhow::{anyhow, Result};
use base64::Engine;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use walkdir::WalkDir;

const PANEL_URI: &str = "ui://colib/panel.html";
const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-03-26", "2025-06-18", "2025-11-25"];

const SERVER_INSTRUCTIONS: &str = "CoLib 远端共学库：查库用 browse/search/read，同伴与任务用 pulse，投稿与章节精读用 submit；用 dashboard(view='overview'|'note'|'pdf') 在边栏持续展示看板、原稿与润色笔记对照或 PDF 原书页面。回答必须区分 [馆藏权威出处] 与 [小组共学理解]。";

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

fn negotiate_protocol(params: Option<&Value>) -> &'static str {
    let requested = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str);
    match requested {
        Some(v) => SUPPORTED_PROTOCOLS
            .iter()
            .copied()
            .find(|&supported| supported == v)
            .unwrap_or(DEFAULT_PROTOCOL_VERSION),
        None => DEFAULT_PROTOCOL_VERSION,
    }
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
        "initialize" => {
            let negotiated = negotiate_protocol(params.as_ref());
            Ok(json!({
                "protocolVersion": negotiated,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false }
                },
                "serverInfo": {
                    "name": "colib",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": SERVER_INSTRUCTIONS
            }))
        }
        "notifications/initialized" | "ping" => Ok(json!({})),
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
                "description": "Compact 380px shadcn/ui companion panel for CoLib",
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
        "prompts/list" => Ok(json!({ "prompts": [] })),
        other => Err((-32601, format!("method '{other}' not found"))),
    }
}

fn list_tools(is_admin: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "browse",
            "description": "Browse vault overview (INDEX+SHELF+OPEN_QUESTIONS), pages under a prefix, library PDF books, or open/solved bounties.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["overview", "pages", "books", "bounties"], "default": "overview" },
                    "prefix": { "type": "string", "default": "wiki/" },
                    "contributor": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "search",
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
            "name": "read",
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
            "name": "pulse",
            "description": "Check study peers & recent Librarian activity, or inspect status/commit of a specific background job_id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "job_id": { "type": "string", "description": "When provided, inspects that single job" },
                    "topic": { "type": "string" },
                    "days": { "type": "integer", "default": 14 },
                    "limit": { "type": "integer", "default": 10 }
                }
            }
        }),
        json!({
            "name": "submit",
            "description": "Submit a Markdown note/question/insight into raw/<member>/ OR trigger chapter transcription for a cataloged PDF book; returns job_id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["markdown", "ingest_chapter"], "default": "markdown" },
                    "title": { "type": "string" },
                    "content": { "type": "string" },
                    "kind": { "type": "string", "enum": ["note", "question", "insight"], "default": "note" },
                    "library_citation": { "type": "string" },
                    "book_slug": { "type": "string" },
                    "chapter_num": { "type": "integer" },
                    "high_quality": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "dashboard",
            "description": "Drive the persistent CoLib shadcn/ui side pane: view='overview' (knowledge graph, heatmap, bounties, bookshelf), view='note' (original vs polished note comparison), or view='pdf' (interactive PDF textbook/paper reader).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["overview", "note", "pdf"], "default": "overview" },
                    "path": { "type": "string", "description": "Vault path for view='note' (wiki/concepts/... or raw/...)" },
                    "query": { "type": "string", "description": "Search keyword for view='note' or book title match for view='pdf'" },
                    "book_slug": { "type": "string", "description": "Cataloged book slug for view='pdf'" },
                    "page": { "type": "integer", "description": "1-based PDF page number for view='pdf'" },
                    "chapter_num": { "type": "integer", "description": "1-based chapter number for view='pdf'" }
                }
            },
            "_meta": {
                "ui": { "resourceUri": PANEL_URI },
                "com.google.antigravity/ui": {
                    "entrypoints": [
                        { "type": "aux_pane", "title": "CoLib" }
                    ]
                }
            }
        }),
        json!({
            "name": "app_pdf_page",
            "description": "App-only tool: slice a single page of a cataloged PDF and return base64 PDF bytes for canvas rendering.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "book_slug": { "type": "string" },
                    "page": { "type": "integer" }
                },
                "required": ["book_slug", "page"]
            },
            "_meta": {
                "ui": { "visibility": ["app"] }
            }
        }),
    ];

    if is_admin {
        tools.push(json!({
            "name": "admin",
            "description": "[Admin] Run Librarian maintenance: safely git-revert a commit/job_id or run health lint.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["revert", "lint"] },
                    "target": { "type": "string", "description": "Git commit hash or job_id (for action=revert)" },
                    "full_semantic": { "type": "boolean", "default": false }
                },
                "required": ["action"]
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
        "browse" => {
            let view = args["view"].as_str().unwrap_or("overview");
            match view {
                "overview" => {
                    let index_md = fs::read_to_string(vault_dir.join("INDEX.md")).unwrap_or_default();
                    let shelf_md =
                        fs::read_to_string(vault_dir.join("library").join("SHELF.md"))
                            .unwrap_or_default();
                    let oq_md =
                        fs::read_to_string(vault_dir.join("wiki").join("OPEN_QUESTIONS.md"))
                            .unwrap_or_default();
                    Ok(tool_ok(&format!("{index_md}\n---\n{shelf_md}\n---\n{oq_md}")))
                }
                "pages" => {
                    let prefix = args["prefix"].as_str().unwrap_or("wiki/");
                    let contributor_flt =
                        args["contributor"].as_str().map(str::trim).filter(|s| !s.is_empty());
                    let mut lines = Vec::new();
                    let base = safe_vault_path(vault_dir, prefix)?;
                    if base.exists() {
                        for entry in WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
                            let p = entry.path();
                            if p.is_file()
                                && p.extension().and_then(|s| s.to_str()) == Some("md")
                            {
                                let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                                let txt = fs::read_to_string(p).unwrap_or_default();
                                let (fm, _) = parse_frontmatter(&txt);
                                if let Some(cf) = contributor_flt {
                                    if !fm.contributors.iter().any(|c| c == cf)
                                        && !rel.starts_with(&format!("raw/{cf}/"))
                                    {
                                        continue;
                                    }
                                }
                                lines.push(format!(
                                    "- `{}` — {}",
                                    rel,
                                    if fm.title.is_empty() { rel.clone() } else { fm.title }
                                ));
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
                "books" => {
                    let books = collect_books(vault_dir)?;
                    if books.is_empty() {
                        return Ok(json!({
                            "content": [{ "type": "text", "text": "图书馆暂无已上架教材或讲义。" }],
                            "structuredContent": { "books": [] }
                        }));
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
                "bounties" => {
                    let bounties = parse_open_questions(vault_dir)?;
                    if bounties.is_empty() {
                        return Ok(json!({
                            "content": [{ "type": "text", "text": "当前暂无悬赏问题。" }],
                            "structuredContent": { "bounties": [] }
                        }));
                    }
                    let mut out = String::from("CoLib 悬赏墙：\n\n");
                    for b in &bounties {
                        let tag = if b.status == "solved" {
                            format!("已解答 @{}", b.solved_by.as_deref().unwrap_or("—"))
                        } else {
                            "待解".to_string()
                        };
                        out.push_str(&format!(
                            "- **{}** [{}] | @{} | {} | {} | {}\n",
                            b.id, tag, b.author_id, b.created_at, b.citation, b.title
                        ));
                    }
                    Ok(json!({
                        "content": [{ "type": "text", "text": out }],
                        "structuredContent": { "bounties": bounties }
                    }))
                }
                other => Err(anyhow!("unknown browse view '{other}'")),
            }
        }
        "search" => {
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
        "read" => {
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
        "pulse" => {
            if let Some(job_id) = args["job_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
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
                return Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "structuredContent": { "job": job }
                }));
            }

            let topic = args["topic"].as_str();
            let days = args["days"].as_i64().unwrap_or(14);
            let limit = args["limit"].as_u64().unwrap_or(10).clamp(1, 30) as usize;
            let topics = find_study_peers(vault_dir, &db, topic, days)?;
            let jobs = db.list_recent_jobs(limit)?;

            let mut out = String::new();
            if topics.is_empty() {
                out.push_str("近期暂无同频共学记录。\n\n");
            } else {
                out.push_str(&format!("近 {days} 天共学同频动态：\n\n"));
                for t in &topics {
                    out.push_str(&format!("### {} (`{}`)\n", t.topic, t.path));
                    for p in &t.peers {
                        let items = if p.recent_items.is_empty() {
                            "参与编辑".to_string()
                        } else {
                            p.recent_items.join("；")
                        };
                        out.push_str(&format!(
                            "- **{}** (@{}, {}): {}\n",
                            p.display_name, p.member_id, p.last_active, items
                        ));
                    }
                    out.push('\n');
                }
            }

            out.push_str("近期图书管理员任务：\n");
            if jobs.is_empty() {
                out.push_str("- _暂无后台任务记录_\n");
            } else {
                for j in &jobs {
                    let commit = j.commit_hash.as_deref().unwrap_or("—");
                    out.push_str(&format!(
                        "- `{}` | {} | @{} | **{}** | `{}` | {}\n",
                        j.id, j.kind, j.member_id, j.status, commit, j.updated_at
                    ));
                }
            }

            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "topics": topics, "jobs": jobs }
            }))
        }
        "submit" => {
            let action = args["action"].as_str().unwrap_or("markdown");
            match action {
                "markdown" => {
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
                        return Err(anyhow!(
                            "markdown content exceeds {} bytes limit",
                            config.max_md_bytes
                        ));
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
                        "已接收 @{} 的投稿并进入整理队列。\n- job_id: `{job_id}`\n- raw_path: `{raw_rel}`\n- status: `queued`",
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
                "ingest_chapter" => {
                    let book_slug = args["book_slug"]
                        .as_str()
                        .ok_or_else(|| anyhow!("book_slug is required"))?;
                    let chapter_num = args["chapter_num"]
                        .as_u64()
                        .ok_or_else(|| anyhow!("chapter_num is required"))?
                        as u32;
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
                other => Err(anyhow!("unknown submit action '{other}'")),
            }
        }
        "dashboard" => {
            let requested_view = args["view"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let effective_view = match requested_view {
                Some(v) => v,
                None => {
                    if args["book_slug"]
                        .as_str()
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                        || args["page"].as_u64().is_some()
                        || args["chapter_num"].as_u64().is_some()
                    {
                        "pdf"
                    } else if args["path"]
                        .as_str()
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                        || args["query"]
                            .as_str()
                            .map(|s| !s.trim().is_empty())
                            .unwrap_or(false)
                    {
                        "note"
                    } else {
                        "overview"
                    }
                }
            };

            match effective_view {
                "overview" => {
                    let dash = load_or_build_dashboard(vault_dir, &db)?;
                    let today_count = dash
                        .heatmap
                        .last()
                        .map(|d| count_distinct_members(&d.entries))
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
                            summary.push_str(&format!(
                                "- {} (@{}): {}\n",
                                b.id, b.author_id, b.title
                            ));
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
                    let mut sc = serde_json::to_value(&dash)?;
                    if let Some(obj) = sc.as_object_mut() {
                        obj.insert("mode".to_string(), json!("overview"));
                    }
                    Ok(json!({
                        "content": [{ "type": "text", "text": summary }],
                        "structuredContent": sc
                    }))
                }
                "note" => {
                    let path_opt = args["path"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let target_path = if let Some(p) = path_opt {
                        p
                    } else if let Some(q) =
                        args["query"].as_str().map(str::trim).filter(|s| !s.is_empty())
                    {
                        let mut hits =
                            search_library(vault_dir, &db, ai.as_ref(), q, "hybrid", "wiki", 3)
                                .await?;
                        if hits.is_empty() {
                            hits =
                                search_library(vault_dir, &db, ai.as_ref(), q, "hybrid", "all", 3)
                                    .await?;
                        }
                        hits.into_iter()
                            .next()
                            .map(|h| h.path)
                            .ok_or_else(|| anyhow!("no matching page found for query '{q}'"))?
                    } else {
                        return Err(anyhow!("'path' or 'query' is required for view='note'"));
                    };

                    let payload = inspect_note_pair(vault_dir, &db, &target_path)?;
                    let polished_line = payload
                        .polished
                        .as_ref()
                        .map(|p| format!("润色后 Wiki：`{}`（{}）", p.path, p.title))
                        .unwrap_or_else(|| "润色后 Wiki：暂无对应概念页".to_string());
                    let raw_desc = if payload.raw_notes.is_empty() {
                        "原始投稿：暂无关联原稿".to_string()
                    } else {
                        let list = payload
                            .raw_notes
                            .iter()
                            .map(|r| format!("@{} (`{}`)", r.member_id, r.path))
                            .collect::<Vec<_>>()
                            .join("、");
                        format!("原始投稿（{} 份）：{}", payload.raw_notes.len(), list)
                    };
                    let text = format!("已在 CoLib 边栏展示笔记对照：\n{polished_line}\n{raw_desc}");
                    Ok(json!({
                        "content": [{ "type": "text", "text": text }],
                        "structuredContent": payload
                    }))
                }
                "pdf" => {
                    let books = collect_books(vault_dir)?;
                    let resolved_slug = if let Some(slug) = args["book_slug"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        if books.iter().any(|b| b.id == slug) {
                            slug.to_string()
                        } else {
                            let sl = slug.to_lowercase();
                            books
                                .iter()
                                .find(|b| {
                                    b.id.to_lowercase().contains(&sl)
                                        || b.title.to_lowercase().contains(&sl)
                                })
                                .map(|b| b.id.clone())
                                .unwrap_or_else(|| slug.to_string())
                        }
                    } else if let Some(q) =
                        args["query"].as_str().map(str::trim).filter(|s| !s.is_empty())
                    {
                        let ql = q.to_lowercase();
                        books
                            .iter()
                            .find(|b| {
                                b.id.to_lowercase().contains(&ql)
                                    || b.title.to_lowercase().contains(&ql)
                            })
                            .map(|b| b.id.clone())
                            .ok_or_else(|| anyhow!("no book matching '{q}' found in library"))?
                    } else {
                        books
                            .first()
                            .map(|b| b.id.clone())
                            .ok_or_else(|| anyhow!("library has no books yet"))?
                    };

                    let req_page = args["page"].as_u64().map(|p| p as u32);
                    let req_ch = args["chapter_num"].as_u64().map(|c| c as u32);
                    let payload =
                        build_pdf_view(vault_dir, &db, &resolved_slug, req_page, req_ch)?;
                    let text = format!(
                        "已在 CoLib 边栏打开《{}》（第 {}/{} 页，共 {} 章）",
                        payload.title,
                        payload.page,
                        payload.total_pages,
                        payload.chapters.len()
                    );
                    Ok(json!({
                        "content": [{ "type": "text", "text": text }],
                        "structuredContent": payload
                    }))
                }
                other => Err(anyhow!("unknown dashboard view '{other}'")),
            }
        }
        "app_pdf_page" => {
            let book_slug = args["book_slug"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("book_slug is required"))?;
            if book_slug.contains("..") || book_slug.contains('/') || book_slug.contains('\\') {
                return Err(anyhow!("invalid book_slug '{book_slug}'"));
            }
            let page = args["page"]
                .as_u64()
                .ok_or_else(|| anyhow!("page is required"))? as u32;
            if page == 0 {
                return Err(anyhow!("page must be >= 1"));
            }
            let pdf_path = config.pdf_dir.join(format!("{book_slug}.pdf"));
            if !pdf_path.is_file() {
                return Err(anyhow!("PDF binary not found for '{book_slug}'"));
            }
            let slug_owned = book_slug.to_string();
            let sliced = tokio::task::spawn_blocking(move || {
                crate::pdf::slice_pdf_pages(&pdf_path, page, page)
            })
            .await
            .map_err(|e| anyhow!("PDF worker join error: {e}"))??;
            let byte_len = sliced.len();
            let b64 = base64::engine::general_purpose::STANDARD.encode(&sliced);
            Ok(json!({
                "content": [{ "type": "text", "text": format!("{slug_owned} p.{page} ({byte_len} bytes)") }],
                "structuredContent": {
                    "book_slug": slug_owned,
                    "page": page,
                    "pdf_base64": b64,
                    "byte_len": byte_len
                }
            }))
        }
        "admin" => {
            if member.role != "admin" {
                return Err(anyhow!("admin role required"));
            }
            let action = args["action"]
                .as_str()
                .ok_or_else(|| anyhow!("admin action ('revert' | 'lint') is required"))?;
            match action {
                "revert" => {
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
                "lint" => {
                    let full_semantic = args["full_semantic"].as_bool().unwrap_or(false);
                    let (report_rel, summary) =
                        run_lint(vault_dir, &db, ai.as_ref(), full_semantic).await?;
                    Ok(json!({
                        "content": [{ "type": "text", "text": summary }],
                        "structuredContent": { "report_path": report_rel }
                    }))
                }
                other => Err(anyhow!("unknown admin action '{other}'")),
            }
        }
        other => Err(anyhow!("unknown tool '{other}'")),
    }
}

fn collect_books(vault_dir: &Path) -> Result<Vec<crate::vault::BookSummary>> {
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
    books.sort_by(|a, b| a.title.cmp(&b.title));
    Ok(books)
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
