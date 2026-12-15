use crate::adapters::ui::render_mcp_panel_html;
use crate::core::db::MemberRecord;
use crate::core::service::{CommitBountyInput, CommitKnowledgeRequest, CoreService};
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
            RpcDispatchOutcome::Response(
                serde_json::to_value(replies).unwrap_or_else(|_| json!([])),
            )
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
        Some(r) => RpcDispatchOutcome::Response(
            serde_json::to_value(r).unwrap_or_else(|_| json!({})),
        ),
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
                "description": "Compact / full-canvas shadcn/ui workspace for CoLib",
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
            "name": "locate",
            "description": "Pure-logic graph lookup over wiki/ only (YAML tags + #H1 + FTS5 EN/CJK + 1-hop links/backlinks + gaps). Omit queries to list the compact global wiki directory & knowledge gaps; pass view='books'|'bounties'|'peers' for library catalog, bounties, or study peers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queries": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Search terms (e.g. bilingual synonyms). When omitted/empty with view='wiki', returns the full wiki directory and open gaps."
                    },
                    "view": {
                        "type": "string",
                        "enum": ["wiki", "books", "bounties", "peers"],
                        "default": "wiki"
                    },
                    "topic": { "type": "string", "description": "Optional topic filter when view='peers'" },
                    "days": { "type": "integer", "default": 14 },
                    "limit": { "type": "integer", "default": 8 }
                }
            }
        }),
        json!({
            "name": "read",
            "description": "Read full wiki/<slug>.md (or raw/meta path) with base_sha, 1-hop links/backlinks, and clickable raw source links. Also pins the target to the sidebar panel by default. Set with_sources=true only when exact raw wording is needed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "targets": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Wiki slugs (e.g. 'electric-potential') or vault paths"
                    },
                    "path": { "type": "string", "description": "Single target alias (slug or path)" },
                    "with_sources": { "type": "boolean", "default": false },
                    "pin_to_panel": { "type": "boolean", "default": true }
                }
            }
        }),
        json!({
            "name": "commit",
            "description": "Atomically archive raw/<member>/ note and/or update/create flat 5-field YAML wiki/<slug>.md pages (with optimistic base_sha lock, H1/tags/sources validation, shrink guardrail, SQLite graph reindex, and git push). Confirm target plan with the user first.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "raw": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string" },
                            "content": { "type": "string" },
                            "kind": { "type": "string", "enum": ["note", "question", "insight"], "default": "note" }
                        },
                        "required": ["title", "content"]
                    },
                    "wiki_updates": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "slug": { "type": "string", "description": "Target flat slug under wiki/<slug>.md" },
                                "tags": { "type": "array", "items": { "type": "string" } },
                                "links": { "type": "array", "items": { "type": "string" } },
                                "sources": { "type": "array", "items": { "type": "string" } },
                                "citations": { "type": "array", "items": { "type": "string" } },
                                "markdown_body": { "type": "string", "description": "Must start with '# Title' H1 heading" },
                                "base_sha": { "type": "string", "description": "Required when updating an existing wiki page (from read)" },
                                "allow_shrink": { "type": "boolean", "default": false }
                            },
                            "required": ["slug", "tags", "markdown_body"]
                        }
                    },
                    "bounty": {
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["open", "solve"] },
                            "title": { "type": "string" },
                            "citation": { "type": "string" },
                            "bounty_id": { "type": "string" }
                        },
                        "required": ["action"]
                    },
                    "log_summary": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "dashboard",
            "description": "Drive the persistent CoLib companion side pane: view='overview' (upward-growth knowledge graph, locked-size heatmap, halftone bounties, bookshelf), view='note' (polished vs on-demand raw tabs), or view='pdf' (PDF library reader).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["overview", "note", "pdf"], "default": "overview" },
                    "target": { "type": "string", "description": "Slug or path for view='note'" },
                    "path": { "type": "string", "description": "Vault path for view='note'" },
                    "query": { "type": "string", "description": "Search keyword for view='note' or book match for view='pdf'" },
                    "book_slug": { "type": "string", "description": "Cataloged book slug for view='pdf'" },
                    "page": { "type": "integer", "description": "1-based PDF page number for view='pdf'" },
                    "chapter_num": { "type": "integer", "description": "1-based chapter number for view='pdf'" },
                    "update_focus": { "type": "boolean", "default": true, "description": "Set false for UI-initiated clicks so background focus polling never pulls the user back after returning." }
                }
            },
            "_meta": {
                "ui": { "resourceUri": PANEL_URI },
                "com.google.antigravity/ui": {
                    "entrypoints": [
                        { "type": "aux_pane", "title": "CoLib", "hideFloatingComposer": true }
                    ]
                }
            }
        }),
        json!({
            "name": "explore",
            "description": "Open the full-screen CoLib Global Showcase Workspace (default view='global') or Pixel RPG Knowledge Continent (view='pixel') with timeline replay, fogged knowledge gap ruins, and mounted reader.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["global", "pixel"], "default": "global" },
                    "focus_slug": { "type": "string", "description": "Optional wiki/gap slug to focus on" }
                }
            },
            "_meta": {
                "ui": { "resourceUri": PANEL_URI },
                "com.google.antigravity/ui": {
                    "entrypoints": [
                        { "type": "global", "title": "CoLib" }
                    ]
                }
            }
        }),
        json!({
            "name": "app_open_bounty",
            "description": "App-only tool: open a new bounty directly from a fogged knowledge gap ruin or dashboard panel without requiring a chat turn.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "citation": { "type": "string" },
                    "gap_slug": { "type": "string" }
                },
                "required": ["title"]
            },
            "_meta": {
                "ui": { "visibility": ["app"] }
            }
        }),
        json!({
            "name": "app_revert",
            "description": "App-only tool: admin-only one-click git revert directly from the panel footer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string" }
                },
                "required": ["target"]
            },
            "_meta": {
                "ui": { "visibility": ["app"] }
            }
        }),
        json!({
            "name": "app_raw_note",
            "description": "App-only tool: lazy-load a single raw/ or library/ Markdown note on demand when switching to the Raw tab in the sidebar.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            },
            "_meta": {
                "ui": { "visibility": ["app"] }
            }
        }),
        json!({
            "name": "app_focus",
            "description": "App-only tool: check whether the member's active focus target changed from chat read/commit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "since_rev": { "type": "integer" }
                }
            },
            "_meta": {
                "ui": { "visibility": ["app"] }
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
            "description": "[Admin] Run pure-logic maintenance: safely git-revert a commit/job_id or run deterministic health lint.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["revert", "lint"] },
                    "target": { "type": "string", "description": "Git commit hash or receipt id (for action=revert)" }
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
        "locate" => {
            let view = args["view"].as_str().unwrap_or("wiki");
            match view {
                "wiki" => {
                    let queries: Option<Vec<String>> = args
                        .get("queries")
                        .and_then(|v| serde_json::from_value(v.clone()).ok());
                    let limit = args["limit"].as_u64().unwrap_or(8) as usize;
                    let res = service.locate_wiki(queries.as_deref(), limit)?;

                    if res.mode == "directory" {
                        let mut out = format!(
                            "CoLib Wiki 目录（共 {} 篇概念页 · {} 个未建页缺口）：\n\n",
                            res.entries.len(),
                            res.gaps.len()
                        );
                        if res.entries.is_empty() {
                            out.push_str("_暂无概念页_\n");
                        } else {
                            for e in &res.entries {
                                let tags = if e.tags.is_empty() {
                                    String::new()
                                } else {
                                    format!(" [{}]", e.tags.join(", "))
                                };
                                out.push_str(&format!("- `{}` — **{}**{}\n", e.slug, e.title, tags));
                            }
                        }
                        if !res.gaps.is_empty() {
                            out.push_str("\n知识缺口（已被引用但尚未建页）：\n");
                            for g in &res.gaps {
                                out.push_str(&format!(
                                    "- 缺口 `{}` ← 引用自 {}\n",
                                    g.slug,
                                    g.referenced_by.join(", ")
                                ));
                            }
                        }
                        return Ok(json!({
                            "content": [{ "type": "text", "text": out }],
                            "structuredContent": res
                        }));
                    }

                    let mut out = if res.hits.is_empty() {
                        "未在 `wiki/` 命中直接匹配条目。\n".to_string()
                    } else {
                        let mut buf = format!("在 `wiki/` 命中 {} 条概念页：\n\n", res.hits.len());
                        for (i, h) in res.hits.iter().enumerate() {
                            let links_s = if h.links.is_empty() {
                                "无".to_string()
                            } else {
                                h.links.join(", ")
                            };
                            let back_s = if h.backlinks.is_empty() {
                                "无".to_string()
                            } else {
                                h.backlinks.join(", ")
                            };
                            buf.push_str(&format!(
                                "{}. **{}** (`{}` · `{}`)\n   标签：[{}] | 出链：[{}] | 入链：[{}] | 来源数：{}\n   {}\n\n",
                                i + 1,
                                h.title,
                                h.slug,
                                h.path,
                                h.tags.join(", "),
                                links_s,
                                back_s,
                                h.sources_count,
                                h.snippet
                            ));
                        }
                        buf
                    };
                    if !res.gaps.is_empty() {
                        out.push_str("相关知识缺口（可直接用同名 slug 填坑新建）：\n");
                        for g in &res.gaps {
                            out.push_str(&format!(
                                "- 缺口 `{}` ← 引用自 {}\n",
                                g.slug,
                                g.referenced_by.join(", ")
                            ));
                        }
                    }
                    Ok(json!({
                        "content": [{ "type": "text", "text": out }],
                        "structuredContent": res
                    }))
                }
                "books" => {
                    let books = service.list_books()?;
                    if books.is_empty() {
                        return Ok(json!({
                            "content": [{ "type": "text", "text": "图书馆暂无已上架教材或讲义。" }],
                            "structuredContent": { "books": [] }
                        }));
                    }
                    let mut out = String::from("图书馆藏书网盘：\n\n");
                    for b in &books {
                        let dl = b
                            .download_url
                            .as_deref()
                            .map(|u| format!(" · 下载: {u}"))
                            .unwrap_or_default();
                        out.push_str(&format!(
                            "- **{}** (`{}`) · {} 页 · 上传者 @{}{}\n",
                            b.title, b.id, b.pages, b.uploader_id, dl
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
                "peers" => {
                    let topic = args["topic"].as_str();
                    let days = args["days"].as_i64().unwrap_or(14);
                    let topics = service.find_study_peers(topic, days)?;
                    let mut out = if topics.is_empty() {
                        format!("近 {days} 天暂无匹配共学动态。")
                    } else {
                        let mut buf = format!("近 {days} 天共学同频动态：\n\n");
                        for t in &topics {
                            buf.push_str(&format!("### {} (`{}`)\n", t.topic, t.path));
                            for p in &t.peers {
                                let items = if p.recent_items.is_empty() {
                                    "参与整理".to_string()
                                } else {
                                    p.recent_items.join("；")
                                };
                                buf.push_str(&format!(
                                    "- **{}** (@{}, {}): {}\n",
                                    p.display_name, p.member_id, p.last_active, items
                                ));
                            }
                            buf.push('\n');
                        }
                        buf
                    };
                    if out.ends_with('\n') {
                        out.pop();
                    }
                    Ok(json!({
                        "content": [{ "type": "text", "text": out }],
                        "structuredContent": { "topics": topics }
                    }))
                }
                other => Err(anyhow!("unknown locate view '{other}'")),
            }
        }
        "read" => {
            let mut targets: Vec<String> = args
                .get("targets")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            if let Some(p) = args["path"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if !targets.iter().any(|t| t == p) {
                    targets.push(p.to_string());
                }
            }
            let with_sources = args["with_sources"].as_bool().unwrap_or(false);
            let pin_to_panel = args["pin_to_panel"].as_bool().unwrap_or(true);
            let items = service.read_targets(member, &targets, with_sources, pin_to_panel)?;

            let mut out = String::new();
            for (idx, it) in items.iter().enumerate() {
                if idx > 0 {
                    out.push_str("\n\n---\n\n");
                }
                out.push_str(&format!(
                    "### {} (`{}`)\n- path: `{}`\n- base_sha: `{}`\n",
                    it.title, it.slug, it.path, it.base_sha
                ));
                if let Some(ref u) = it.url {
                    out.push_str(&format!("- url: {u}\n"));
                }
                if !it.tags.is_empty() {
                    out.push_str(&format!("- tags: {}\n", it.tags.join(", ")));
                }
                out.push_str(&format!(
                    "- links: {}\n- backlinks: {}\n",
                    if it.links.is_empty() {
                        "无".to_string()
                    } else {
                        it.links.join(", ")
                    },
                    if it.backlinks.is_empty() {
                        "无".to_string()
                    } else {
                        it.backlinks.join(", ")
                    }
                ));
                if !it.citations.is_empty() {
                    out.push_str(&format!("- citations: {}\n", it.citations.join("；")));
                }
                if !it.sources.is_empty() {
                    out.push_str("- raw_sources:\n");
                    for s in &it.sources {
                        let link_part = s
                            .url
                            .as_deref()
                            .map(|u| format!(" ([GitHub]({u}))"))
                            .unwrap_or_default();
                        out.push_str(&format!(
                            "  - @{} · `{}` — {}{}\n",
                            s.member_id, s.path, s.title, link_part
                        ));
                    }
                }
                out.push('\n');
                out.push_str(&it.markdown);

                if with_sources {
                    for s in &it.sources {
                        if let Some(ref raw_md) = s.markdown {
                            out.push_str(&format!(
                                "\n\n#### 原始投稿 @{} (`{}`)\n\n{}",
                                s.member_id, s.path, raw_md
                            ));
                        }
                    }
                }
            }

            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": { "items": items }
            }))
        }
        "commit" => {
            let req: CommitKnowledgeRequest = serde_json::from_value(args)
                .map_err(|e| anyhow!("invalid commit arguments: {e}"))?;
            let res = service.commit_knowledge(member, req).await?;

            let mut out = format!(
                "已提交 @{} 的知识库更新（commit `{}`）：\n",
                res.member_id,
                res.commit_hash.as_deref().unwrap_or("local")
            );
            if let Some(ref rp) = res.raw_path {
                let url_note = res
                    .raw_url
                    .as_deref()
                    .map(|u| format!(" · {u}"))
                    .unwrap_or_default();
                out.push_str(&format!("- 原文归档：`{rp}`{url_note}\n"));
            }
            for w in &res.wiki_pages {
                let url_note = w
                    .url
                    .as_deref()
                    .map(|u| format!(" · {u}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- Wiki 页面：`{}` (base_sha `{}`){}\n",
                    w.path, w.base_sha, url_note
                ));
            }
            if let Some(ref bid) = res.bounty_id {
                out.push_str(&format!("- 悬赏变更：`{bid}`\n"));
            }
            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": res
            }))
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
                    } else if args["target"]
                        .as_str()
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                        || args["path"]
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
                                "- {} ({} 页)\n",
                                bk.title, bk.pages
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
                    let target_or_path = args["target"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .or_else(|| args["path"].as_str().map(str::trim).filter(|s| !s.is_empty()));
                    let update_focus = args["update_focus"].as_bool().unwrap_or(true);
                    let payload = service.inspect_note_on_demand(
                        member,
                        target_or_path,
                        args["query"].as_str(),
                        update_focus,
                    )?;
                    let polished_line = payload
                        .polished
                        .as_ref()
                        .map(|p| format!("润色 Wiki：`{}`（{}）", p.path, p.title))
                        .unwrap_or_else(|| "润色 Wiki：暂无对应概念页".to_string());
                    let raw_desc = if payload.raw_sources.is_empty() {
                        "原始笔记：暂无关联原稿".to_string()
                    } else {
                        let list = payload
                            .raw_sources
                            .iter()
                            .map(|r| format!("@{} (`{}`)", r.member_id, r.path))
                            .collect::<Vec<_>>()
                            .join("、");
                        format!("可按需查看的原始笔记（{} 份）：{}", payload.raw_sources.len(), list)
                    };
                    let text = format!("已在 CoLib 边栏打开阅读视图：\n{polished_line}\n{raw_desc}");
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
        "explore" => {
            let dash = service.dashboard_overview()?;
            let concept_count = dash
                .graph
                .nodes
                .iter()
                .filter(|n| n.kind == "concept")
                .count();
            let gap_count = dash
                .graph
                .nodes
                .iter()
                .filter(|n| n.kind == "gap")
                .count();
            let requested_view = args["view"].as_str().map(str::trim).unwrap_or("global");
            let mode = if requested_view == "pixel" {
                "explore"
            } else {
                "global"
            };
            let focus_slug = args["focus_slug"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let summary = format!(
                "CoLib {} · {} 篇 Wiki 节点 · {} 处待补缺口 · {} 个待解悬赏",
                if mode == "explore" { "像素探索大陆" } else { "全屏协同展台" },
                concept_count,
                gap_count,
                dash.bounties.iter().filter(|b| b.status == "open").count()
            );
            let mut sc = serde_json::to_value(&dash)?;
            if let Some(obj) = sc.as_object_mut() {
                obj.insert("mode".to_string(), json!(mode));
                if let Some(fs) = focus_slug {
                    obj.insert("focus_slug".to_string(), json!(fs));
                }
            }
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": sc
            }))
        }
        "app_open_bounty" => {
            let raw_title = args["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("title is required"))?;
            let gap_slug = args["gap_slug"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let citation = args["citation"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let title = if let Some(gs) = gap_slug {
                if raw_title.to_lowercase().contains(&gs.to_lowercase()) {
                    raw_title.to_string()
                } else {
                    format!("{raw_title}（缺口：{gs}）")
                }
            } else {
                raw_title.to_string()
            };
            let log_summary = gap_slug
                .map(|gs| format!("从迷雾缺口 {gs} 发起悬赏"))
                .unwrap_or_else(|| "在看板中发起问题悬赏".to_string());
            let committed = service
                .commit_knowledge(
                    member,
                    CommitKnowledgeRequest {
                        raw: None,
                        wiki_updates: Vec::new(),
                        bounty: Some(CommitBountyInput {
                            action: "open".to_string(),
                            title: Some(title.clone()),
                            citation,
                            bounty_id: None,
                        }),
                        log_summary: Some(log_summary),
                    },
                )
                .await?;
            let dash = service.dashboard_overview()?;
            let mut dash_val = serde_json::to_value(&dash)?;
            if let Some(obj) = dash_val.as_object_mut() {
                obj.insert("mode".to_string(), json!("overview"));
            }
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": format!("已发起悬赏 {}：{}", committed.bounty_id.as_deref().unwrap_or("NEW"), title)
                }],
                "structuredContent": {
                    "bounty_id": committed.bounty_id,
                    "dashboard": dash_val
                }
            }))
        }
        "app_revert" => {
            if member.role != "admin" {
                return Err(anyhow!("仅管理员可直接在面板执行回滚操作"));
            }
            let target = args["target"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("target is required"))?;
            let res = service.admin_revert(member, target).await?;
            let dash = service.dashboard_overview()?;
            let mut dash_val = serde_json::to_value(&dash)?;
            if let Some(obj) = dash_val.as_object_mut() {
                obj.insert("mode".to_string(), json!("overview"));
            }
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": format!("已一键安全回滚 `{}` -> 新提交 `{}`", res.reverted_commit, res.revert_commit)
                }],
                "structuredContent": {
                    "reverted_commit": res.reverted_commit,
                    "revert_commit": res.revert_commit,
                    "dashboard": dash_val
                }
            }))
        }
        "app_raw_note" => {
            let rel_path = args["path"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("path is required"))?;
            let raw_view = service.read_raw_note_on_demand(rel_path)?;
            Ok(json!({
                "content": [{ "type": "text", "text": format!("已按需加载原稿 `{}` (@{})", raw_view.path, raw_view.member_id) }],
                "structuredContent": raw_view
            }))
        }
        "app_focus" => {
            let since_rev = args["since_rev"].as_i64();
            let focus = service.get_member_focus(&member.id)?;
            let rev = focus.as_ref().map(|f| f.rev).unwrap_or(0);
            let changed = match (&focus, since_rev) {
                (Some(f), Some(sr)) => f.rev > sr,
                _ => false,
            };
            Ok(json!({
                "content": [{ "type": "text", "text": format!("focus rev={rev} changed={changed}") }],
                "structuredContent": {
                    "changed": changed,
                    "rev": rev,
                    "focus": focus
                }
            }))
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
                        .ok_or_else(|| anyhow!("target commit hash or receipt id is required"))?;
                    let res = service.admin_revert(member, target).await?;
                    Ok(json!({
                        "content": [{
                            "type": "text",
                            "text": format!("已一键安全回滚 `{}` -> 新提交 `{}`，已保留原始 raw 投稿并重建纯逻辑索引。", res.reverted_commit, res.revert_commit)
                        }],
                        "structuredContent": {
                            "reverted_commit": res.reverted_commit,
                            "revert_commit": res.revert_commit
                        }
                    }))
                }
                "lint" => {
                    let res = service.admin_lint(member).await?;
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

fn tool_error(msg: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": format!("错误：{msg}") }],
        "isError": true
    })
}
