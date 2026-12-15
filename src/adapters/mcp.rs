use crate::adapters::ui::render_mcp_panel_html;
use crate::core::db::MemberRecord;
use crate::core::service::{CoreService, SubmitMarkdownRequest};
use crate::core::vault::count_distinct_members;
use anyhow::{anyhow, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PANEL_URI: &str = "ui://colib/panel.html";
const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-03-26", "2025-06-18", "2025-11-25"];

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

#[derive(Debug)]
pub enum RpcDispatchOutcome {
    BadRequest(Value),
    NotificationAccepted,
    Response(Value),
}

pub async fn handle_rpc_value(
    service: &CoreService,
    member: &MemberRecord,
    body: Value,
) -> RpcDispatchOutcome {
    if let Some(arr) = body.as_array() {
        if arr.is_empty() {
            return RpcDispatchOutcome::BadRequest(json!({
                "jsonrpc": "2.0",
                "error": { "code": -32600, "message": "Invalid Request: empty batch" },
                "id": null
            }));
        }
        let mut replies = Vec::new();
        for item in arr {
            match serde_json::from_value::<JsonRpcRequest>(item.clone()) {
                Ok(req) => {
                    if let Some(resp) = handle_rpc(service, member, req).await {
                        replies.push(resp);
                    }
                }
                Err(e) => {
                    replies.push(JsonRpcResponse {
                        jsonrpc: "2.0",
                        id: item.get("id").cloned(),
                        result: None,
                        error: Some(JsonRpcError {
                            code: -32600,
                            message: format!("Invalid Request: {e}"),
                        }),
                    });
                }
            }
        }
        return if replies.is_empty() {
            RpcDispatchOutcome::NotificationAccepted
        } else {
            RpcDispatchOutcome::Response(serde_json::to_value(replies).unwrap_or_else(|_| json!([])))
        };
    }

    let req: JsonRpcRequest = match serde_json::from_value(body) {
        Ok(r) => r,
        Err(e) => {
            return RpcDispatchOutcome::BadRequest(json!({
                "jsonrpc": "2.0",
                "error": { "code": -32600, "message": format!("Invalid Request: {e}") },
                "id": null
            }));
        }
    };

    match handle_rpc(service, member, req).await {
        Some(r) => RpcDispatchOutcome::Response(serde_json::to_value(r).unwrap_or_else(|_| json!({}))),
        None => RpcDispatchOutcome::NotificationAccepted,
    }
}

pub async fn handle_rpc(
    service: &CoreService,
    member: &MemberRecord,
    req: JsonRpcRequest,
) -> Option<JsonRpcResponse> {
    let id = req.id.clone();

    if id.is_none() && req.method.starts_with("notifications/") {
        return None;
    }

    let res = dispatch_method(service, member, &req.method, req.params).await;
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
    service: &CoreService,
    member: &MemberRecord,
    method: &str,
    params: Option<Value>,
) -> std::result::Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let negotiated = negotiate_protocol(params.as_ref());
            let instructions = service.prompts.mcp_instructions();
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
                "instructions": instructions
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
            match call_tool(service, member, name, args).await {
                Ok(result) => Ok(result),
                Err(e) => Ok(tool_error(&e.to_string())),
            }
        }
        "resources/list" => Ok(json!({
            "resources": [{
                "uri": PANEL_URI,
                "name": "CoLib Companion Panel",
                "description": "Compact 380px / full-canvas shadcn/ui workspace for CoLib",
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
            "description": "Drive the persistent CoLib shadcn/ui side pane or full canvas: view='overview' (knowledge graph, heatmap, bounties, bookshelf), view='note' (original vs polished note comparison), or view='pdf' (interactive PDF textbook/paper reader).",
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
                        { "type": "aux_pane", "title": "CoLib" },
                        { "type": "global", "title": "CoLib" }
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
    service: &CoreService,
    member: &MemberRecord,
    name: &str,
    args: Value,
) -> Result<Value> {
    match name {
        "browse" => {
            let view = args["view"].as_str().unwrap_or("overview");
            match view {
                "overview" => Ok(tool_ok(&service.browse_overview()?)),
                "pages" => {
                    let prefix = args["prefix"].as_str().unwrap_or("wiki/");
                    let contributor = args["contributor"].as_str();
                    let pages = service.browse_pages(prefix, contributor)?;
                    let text = if pages.is_empty() {
                        "暂无匹配页面。".to_string()
                    } else {
                        pages
                            .iter()
                            .map(|p| format!("- `{}` — {}", p.path, p.title))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    Ok(tool_ok(&text))
                }
                "books" => {
                    let books = service.list_books()?;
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
                    let bounties = service.list_bounties()?;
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
            let limit = args["limit"].as_u64().unwrap_or(8) as usize;
            let hits = service.search(query, mode, scope, limit).await?;
            if hits.is_empty() {
                return Ok(tool_ok(&format!("未检索到与 \"{query}\" 直接匹配的内容。")));
            }
            let mut out = format!(
                "检索 \"{query}\"（mode={mode}, scope={scope}）命中 {} 条：\n\n",
                hits.len()
            );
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
            let page = service.read_page(rel)?;
            let text = format!(
                "路径：`{}`\n出链：{}\n反向链入：{}\n\n---\n\n{}",
                page.path,
                if page.links.is_empty() {
                    "无".to_string()
                } else {
                    page.links.join(", ")
                },
                if page.backlinks.is_empty() {
                    "无".to_string()
                } else {
                    page.backlinks.join(", ")
                },
                page.content
            );
            Ok(tool_ok(&text))
        }
        "pulse" => {
            if let Some(job_id) = args["job_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let job = service.get_job(job_id)?;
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
            let limit = args["limit"].as_u64().unwrap_or(10) as usize;
            let pulse = service.pulse(topic, days, limit)?;

            let mut out = String::new();
            if pulse.topics.is_empty() {
                out.push_str("近期暂无同频共学记录。\n\n");
            } else {
                out.push_str(&format!("近 {days} 天共学同频动态：\n\n"));
                for t in &pulse.topics {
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
            if pulse.jobs.is_empty() {
                out.push_str("- _暂无后台任务记录_\n");
            } else {
                for j in &pulse.jobs {
                    let commit = j.commit_hash.as_deref().unwrap_or("—");
                    out.push_str(&format!(
                        "- `{}` | {} | @{} | **{}** | `{}` | {}\n",
                        j.id, j.kind, j.member_id, j.status, commit, j.updated_at
                    ));
                }
            }

            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "topics": pulse.topics, "jobs": pulse.jobs }
            }))
        }
        "submit" => {
            let action = args["action"].as_str().unwrap_or("markdown");
            match action {
                "markdown" => {
                    let title = args["title"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| anyhow!("title is required"))?;
                    let content = args["content"]
                        .as_str()
                        .ok_or_else(|| anyhow!("content is required"))?;
                    let kind = args["kind"].as_str().unwrap_or("note").to_string();
                    let library_citation = args["library_citation"].as_str().map(str::to_string);

                    let res = service.submit_markdown(
                        member,
                        SubmitMarkdownRequest {
                            title: title.to_string(),
                            content: content.to_string(),
                            kind,
                            library_citation,
                        },
                        true,
                    )?;

                    let msg = format!(
                        "已接收 @{} 的投稿并进入整理队列。\n- job_id: `{}`\n- raw_path: `{}`\n- status: `queued`",
                        res.member_id, res.job_id, res.raw_path
                    );
                    Ok(json!({
                        "content": [{ "type": "text", "text": msg }],
                        "structuredContent": {
                            "job_id": res.job_id,
                            "raw_path": res.raw_path,
                            "status": "queued",
                            "member_id": res.member_id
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

                    let res = service.ingest_chapter(member, book_slug, chapter_num, high_quality)?;
                    let msg = format!(
                        "已把《{}》第 {} 章加入高保真解析队列。\n- job_id: `{}`\n- status: `queued`",
                        res.book_slug, res.chapter_num, res.job_id
                    );
                    Ok(json!({
                        "content": [{ "type": "text", "text": msg }],
                        "structuredContent": { "job_id": res.job_id, "status": "queued" }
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
                    let dash = service.dashboard_overview()?;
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
                    let payload = service
                        .inspect_note(args["path"].as_str(), args["query"].as_str())
                        .await?;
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
                    let req_page = args["page"].as_u64().map(|p| p as u32);
                    let req_ch = args["chapter_num"].as_u64().map(|c| c as u32);
                    let payload = service.pdf_view(
                        args["book_slug"].as_str(),
                        args["query"].as_str(),
                        req_page,
                        req_ch,
                    )?;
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
            let page = args["page"]
                .as_u64()
                .ok_or_else(|| anyhow!("page is required"))? as u32;
            let sliced = service.slice_pdf_page(book_slug, page).await?;
            let byte_len = sliced.len();
            let b64 = base64::engine::general_purpose::STANDARD.encode(&sliced);
            Ok(json!({
                "content": [{ "type": "text", "text": format!("{book_slug} p.{page} ({byte_len} bytes)") }],
                "structuredContent": {
                    "book_slug": book_slug,
                    "page": page,
                    "pdf_base64": b64,
                    "byte_len": byte_len
                }
            }))
        }
        "admin" => {
            let action = args["action"]
                .as_str()
                .ok_or_else(|| anyhow!("admin action ('revert' | 'lint') is required"))?;
            match action {
                "revert" => {
                    let target = args["target"]
                        .as_str()
                        .ok_or_else(|| anyhow!("target commit hash or job_id is required"))?;
                    let res = service.admin_revert(member, target).await?;
                    Ok(json!({
                        "content": [{
                            "type": "text",
                            "text": format!("已一键安全回滚 `{}` -> 新提交 `{}`，已保留原始 raw 投稿并重建索引。", res.reverted_commit, res.revert_commit)
                        }],
                        "structuredContent": {
                            "reverted_commit": res.reverted_commit,
                            "revert_commit": res.revert_commit
                        }
                    }))
                }
                "lint" => {
                    let full_semantic = args["full_semantic"].as_bool().unwrap_or(false);
                    let res = service.admin_lint(member, full_semantic).await?;
                    Ok(json!({
                        "content": [{ "type": "text", "text": res.summary }],
                        "structuredContent": { "report_path": res.report_path }
                    }))
                }
                other => Err(anyhow!("unknown admin action '{other}'")),
            }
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
