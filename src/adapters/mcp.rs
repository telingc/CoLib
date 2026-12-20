use crate::adapters::ui::render_mcp_panel_html;
use crate::core::bounty::{reward_label, AnswerStatus, ReplyKind, REWARDS, REWARD_SCOPES};
use crate::core::db::MemberRecord;
use crate::core::search::{ListPage, ListQuery};
use crate::core::service::{CommitBountyInput, CommitKnowledgeRequest, CoreService};
use crate::core::vault::DashboardData;
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// Hosts may cache UI resources by URI across server upgrades. Keep old
// bookmarks readable but advertise a fresh immutable resource per release.
const PANEL_URI: &str = concat!("ui://colib/v", env!("CARGO_PKG_VERSION"), "/panel.html");
const LEGACY_PANEL_URI: &str = "ui://colib/panel.html";

// Codex can replay the resource URI stored in a previous thread. Accept only
// shipped panel addresses, keeping the requested URI in the MCP response.
// Discovery always advertises PANEL_URI, never these compatibility aliases.
const PANEL_RELEASES: &[&str] = &[
    "0.5.0", "0.5.1", "0.6.0", "0.6.1", "0.6.2", "0.6.3", "0.6.4", "0.6.5", "0.6.6", "0.6.7",
    "0.6.8", "0.6.9", "0.7.0", "0.7.1", "0.7.2", "0.7.3", "0.7.4", "0.7.5", "0.7.6",
];

// Embedded, theme-specific artwork works even with network access disabled.
fn tool_icons(name: &str) -> &'static Value {
    static TOOLS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let icons = TOOLS.get_or_init(|| {
        let mut map = json!({});
        for (key, svg) in super::client_pack::tool_art().as_object().unwrap() {
            map[key] = Value::Array(
                ["light", "dark"]
                    .map(|theme| {
                        let data = base64::engine::general_purpose::STANDARD
                            .encode(svg[theme].as_str().unwrap());
                        json!({"theme":theme, "sizes":["any"], "mimeType":"image/svg+xml",
                    "src":format!("data:image/svg+xml;base64,{data}")})
                    })
                    .into(),
            );
        }
        map
    });
    icons.get(name).unwrap_or(&icons["server"])
}

fn supports_panel(uri: &str) -> bool {
    matches!(uri, PANEL_URI | LEGACY_PANEL_URI)
        || uri
            .strip_prefix("ui://colib/v")
            .and_then(|s| s.strip_suffix("/panel.html"))
            .is_some_and(|version| PANEL_RELEASES.contains(&version))
}

#[test]
fn current_panel_is_recorded_for_future_upgrades() {
    assert_eq!(
        PANEL_RELEASES.last(),
        Some(&env!("CARGO_PKG_VERSION")),
        "Append this version to PANEL_RELEASES before shipping it for saved tabs"
    );
}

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

impl JsonRpcResponse {
    fn into_value(mut self) -> Value {
        // A result can contain the whole HTML panel or a PDF slice. Serialize
        // just the envelope, then move the already-encoded tree into it.
        let result = self.result.take();
        let mut envelope = json!(self);
        if let Some(result) = result {
            envelope["result"] = result;
        }
        envelope
    }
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
    if let Value::Array(arr) = body {
        if arr.is_empty() {
            return RpcDispatchOutcome::BadRequest(json!({
                "jsonrpc": "2.0",
                "error": { "code": -32600, "message": "Invalid Request: empty batch" },
                "id": null
            }));
        }
        let mut replies = Vec::new();
        for item in arr {
            let id = item.get("id").cloned();
            match serde_json::from_value::<JsonRpcRequest>(item) {
                Ok(req) => {
                    if let Some(resp) = handle_rpc(service, member, req).await {
                        replies.push(resp);
                    }
                }
                Err(e) => {
                    replies.push(JsonRpcResponse {
                        jsonrpc: "2.0",
                        id,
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
            RpcDispatchOutcome::Response(Value::Array(
                replies
                    .into_iter()
                    .map(JsonRpcResponse::into_value)
                    .collect(),
            ))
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
        Some(r) => RpcDispatchOutcome::Response(r.into_value()),
        None => RpcDispatchOutcome::NotificationAccepted,
    }
}

pub async fn handle_rpc(
    service: &CoreService,
    member: &MemberRecord,
    req: JsonRpcRequest,
) -> Option<JsonRpcResponse> {
    let id = req.id;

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
                    "icons": tool_icons("server"),
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": instructions
            }))
        }
        "notifications/initialized" | "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": list_tools(member) })),
        "tools/call" => {
            let mut p = params.ok_or((-32602, "missing params".to_string()))?;
            let args = p
                .get_mut("arguments")
                .map(Value::take)
                .unwrap_or_else(|| json!({}));
            let name = p["name"]
                .as_str()
                .ok_or((-32602, "missing tool name".to_string()))?;
            // Sample before reading the snapshot. A concurrent change can
            // cause an extra patch, never a missed update.
            let revision = matches!(name, "dashboard" | "explore")
                .then(|| service.db.revisions().ok())
                .flatten();
            match call_tool(service, member, name, args).await {
                Ok(mut result) => {
                    if let Some(rev) = revision {
                        let data = &mut result["structuredContent"];
                        data["revision"] = json!(rev);
                    }
                    Ok(result)
                }
                Err(e) => Ok(tool_error(&e)),
            }
        }
        "resources/list" => Ok(json!({
            "resources": [{
                "uri": PANEL_URI,
                "name": "CoLib Companion Panel",
                "icons": tool_icons("dashboard"),
                "description": "Compact / full-canvas shadcn/ui workspace for CoLib",
                "mimeType": "text/html;profile=mcp-app"
            }]
        })),
        "resources/read" => {
            let p = params.ok_or((-32602, "missing params".to_string()))?;
            let uri = p["uri"]
                .as_str()
                .ok_or((-32602, "missing resource uri".to_string()))?;
            if !supports_panel(uri) {
                return Err((-32602, format!("unknown resource uri '{uri}'")));
            }
            Ok(panel_resource(&service.config.public_url, uri))
        }
        "prompts/list" => Ok(json!({ "prompts": [] })),
        other => Err((-32601, format!("method '{other}' not found"))),
    }
}

fn panel_fields(base: &str) -> Value {
    let origins = crate::core::config::setup_url(base)
        .ok()
        .and_then(|url| {
            let (scheme, rest) = url.split_once("://")?;
            Some(format!("{scheme}://{}", rest.split('/').next()?))
        })
        .into_iter()
        .collect::<Vec<_>>();
    json!({
        "mimeType": "text/html;profile=mcp-app",
        "text": render_mcp_panel_html(),
        "_meta": {
            "ui": { "prefersBorder": false, "csp":{"connectDomains":origins} },
            "openai/ui":{"availableDisplayModes":["fullscreen","inline"],"preferredDisplayMode":"fullscreen"}
        }
    })
}

fn panel_resource(base: &str, uri: &str) -> Value {
    let mut content = panel_fields(base);
    content["uri"] = uri.into();
    json!({ "contents": [content] })
}

/// A single panel read always returns the same immutable HTML. Encode it once
/// and stream it after the caller-specific JSON-RPC id and URI. Batches, invalid
/// requests and other resources follow the standard dispatcher.
pub(super) fn panel_reply_parts(body: &Value, base: &str) -> Option<(String, &'static [u8])> {
    if body.get("method")? != "resources/read" || body.get("jsonrpc")? != "2.0" {
        return None;
    }
    let uri = body.get("params")?.get("uri")?;
    if !supports_panel(uri.as_str()?) {
        return None;
    }
    let id = body.get("id")?;
    if !(id.is_string() || id.is_number()) {
        return None;
    }
    static SUFFIX: std::sync::OnceLock<(String, Vec<u8>)> = std::sync::OnceLock::new();
    let (origin, suffix) = SUFFIX.get_or_init(|| {
        let mut bytes = serde_json::to_vec(&panel_fields(base)).expect("JSON panel fields");
        bytes.extend_from_slice(b"]}}");
        (base.to_owned(), bytes)
    });
    if base != origin {
        return None;
    }
    // Prefix the object with its URI. Both values use serde's JSON escaping.
    let prefix = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"contents":[{{"uri":{uri},"#);
    Some((prefix, suffix.strip_prefix(b"{")?))
}

// Older clients and non-interactive integrations retain the original commit
// contract. Updated Codex/Antigravity clients propose and review in the app.
fn notebook_client(member: &MemberRecord) -> bool {
    member.client_version.as_deref().is_some_and(|v| {
        let mut parts = v.split('.').map(|p| p.parse::<u32>().unwrap_or_default());
        [
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        ] >= [0, 7, 1]
    })
}

fn list_tools(member: &MemberRecord) -> Vec<Value> {
    let is_admin = member.role == "admin";
    let mut tools = vec![
        json!({
            "name": "locate",
            "description": "Pure-logic graph lookup over wiki/ only (YAML tags + #H1 + FTS5 EN/CJK + 1-hop links/backlinks + gaps). Omit queries to list the compact global wiki directory & knowledge gaps; pass view='books'|'bounties'|'peers' for library catalog, bounties, or study peers. Use view='guide' for CoLib onboarding, usage and privacy guidance.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "queries": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Search terms or synonyms. Books match title, ID, uploader or kind. Bounties also accept exact Q-IDs, participant names or rewards. In these lists, space-separated words within one query must all match. Separate queries are alternatives. When omitted/empty with view='wiki', returns the full wiki directory and open gaps."
                    },
                    "view": {
                        "type": "string",
                        "enum": ["wiki","books","bounties","peers","guide","receipt"],
                        "default": "wiki"
                    },
                    "section":{"type":"string","enum":["overview","constitution","init","upload","handwriting","query","bounty"],"description":"Current server workflow for view=guide. Fetch just the section needed."},
                    "request_id":{"type":"string","description":"Your own request ID for view=receipt."},
                    "source_prefix":{"type":"string","description":"Restrict Wiki results to a vault-relative source prefix."},
                    "exclude_tags":{"type":"array","items":{"type":"string"},"description":"Omit these exact tags, e.g. a synthetic dataset tag."},
                    "topic": { "type": "string", "description": "Optional topic filter when view='peers'" },
                    "days": { "type": "integer", "default": 14 },
                    "limit": { "type": "integer", "minimum":1, "description":"Default 8 for matches. Book and bounty searches support up to 100 per page. Omit both queries and limit to list all." },
                    "offset": { "type":"integer", "minimum":0, "description":"For books or bounties, pass the previous next_offset to continue the same search." }
                }
            }
        }),
        json!({
            "name": "read",
            "description": "Read full wiki/<slug>.md (or raw/meta path) with base_sha, 1-hop links/backlinks, and clickable raw source links. Silent by default. Set pin_to_panel only for explicit navigation. Set with_sources=true only when exact raw wording is needed.",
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
                    "pin_to_panel": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "commit",
            "description": "Archive a raw/<member>/ note together with one or more Wiki pages, or update/create flat 5-field YAML wiki/<slug>.md pages (with optimistic base_sha lock, H1/tags/sources validation, shrink guardrail, SQLite graph reindex, and git push). Use notes(action='prepare') for interactive notebook writes. Direct commit is for bounties and previously authorized legacy integrations or explicit batch imports.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "request_id":{"type":"string","maxLength":128,"description":"Stable ID per logical write. Use the same ID after transport loss. Receipt lookup via locate(view=receipt,request_id=...)."},
                    "raw": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string" },
                            "content": { "type": "string" },
                            "note_date": { "type": "string", "format":"date", "description": "Original study date (YYYY-MM-DD, no later than UTC today). For historical imports, supply the verified source date and submit oldest first. Omit for normal posts. Never use file modification time." },
                            "kind": { "type": "string", "enum": ["note", "question", "insight", "handwritten"], "description":"Default note for a first draft. Revisions inherit the previous kind when omitted." },
                            "revision_of":{"type":"string","description":"Exact current raw/<member>/...md path for a revision. Same author, immutable prior text and original study date. Read latest_raw before merging."},
                            "transcription_confirmed":{"type":"boolean","description":"For handwritten transcripts only, true after the author has checked the complete local draft and all uncertain symbols."}
                        },
                        "required": ["title", "content"]
                    },
                    "wiki_updates": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "slug": { "type": "string", "description": "Target flat slug under wiki/<slug>.md" },
                                "tags": { "type": "array","minItems":4,"description":"4–8 distinct Chinese/English keywords or aliases", "items": { "type": "string" } },
                                "links": { "type": "array", "items": { "type": "string" } },
                                "sources": { "type": "array","description":"Existing raw/ or library/ paths. At least one source is required unless raw is supplied with this commit.", "items": { "type": "string" } },
                                "citations": { "type": "array", "items": { "type": "string" }, "description":"Preserve existing references. An empty array is valid. Never open PDFs just to add citations." },
                                "markdown_body": { "type": "string", "description": "Full Chinese Markdown starting with '# 标题', no frontmatter. With raw in the same commit, {{colib:raw-citation}} expands to the actual member, date and archive path." },
                                "base_sha": { "type": "string", "description": "Required when updating an existing wiki page (from read)" },
                                "allow_shrink": { "type": "boolean", "default": false }
                            },
                            "required": ["slug", "tags", "markdown_body"]
                        }
                    },
                    "bounty": {
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "enum": ["open","edit","claim","release","submit","review"], "description":"Read the exact bounty first. A claimant can submit Markdown or link an existing solution with its SHA. Resubmit with submission_id when asked. Agent reviews are advisory. Only the author can request changes, accept and archive in the app." },
                            "markdown_body":{"type":"string","description":"Optional Markdown question on open. For edit send the complete new body. Up to 64 KiB UTF-8."},
                            "body_sha":{"type":"string","description":"For edit use the current body_sha or an empty string to add a first body. For submit or review include the current body_sha when present."},
                            "verdict":{"type":"string","enum":["pass","revise"]},
                            "solution_sha":{"type":"string","description":"Exact base_sha of the answer submitted or reviewed."},
                            "title":{"type":"string"},
                            "citation":{"type":"string"},
                            "bounty_id": { "type": "string" },
                            "reward": { "type": "string", "enum": REWARDS, "description": "Optional offline reward selected by the author when opening" },
                            "reward_scope":{"type":"string","enum":REWARD_SCOPES,"description":"First one or two accepted, all accepted (default), or all submitters, counted by member."},
                            "message":{"type":"string","description":"Markdown solution or supplement, up to 64 KiB. Submitted only on explicit request."},
                            "submission_id":{"type":"string","description":"Previous submission_id of your own thread for a supplement. Omit for a first answer."},
                            "resolution": { "type": "string", "description": "Required on review. State the conclusion, evidence, conditions or missing work." },
                            "gap_slug": { "type": "string", "description": "Original missing Wiki concept for open" },
                            "solution_slug": { "type": "string", "description": "Existing answer page. Submit edits before reviewing." }
                        },
                        "required": ["action"]
                    },
                    "log_summary": { "type": "string" }
                }
            }
        }),
        json!({
            "name":"dashboard","title":"CoLib",
            "icons": tool_icons("dashboard"),
            "description": "Open CoLib as a content tab only on a display request. Use show_colib in an existing tab when available. Background searches use locate/read. Views: view='notebook' (personal review, optional draft_id or own raw target), view='overview' (searchable Wiki graph, activity heatmap, bounties, bookshelf), view='library' (all books, optional query), view='bounties' (optional query or exact bounty_id, only opens details), view='note' (Wiki and on-demand original notes with section navigation and wide-screen comparison), or view='pdf' (PDF library reader).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["overview", "note", "pdf", "library","bounties","notebook"], "default": "overview" },
                    "target": { "type": "string", "description": "Slug or path for view='note', or own raw path for notebook" },
                    "draft_id":{"type":"string","description":"Open this private review with view=notebook."},
                    "path": { "type": "string", "description": "Vault path for view='note'" },
                    "bounty_id":{"type":"string","description":"Optional exact question ID for view='bounties', e.g. Q-012. Never claims it."},
                    "query": { "type": "string", "description": "Initial search for library / bounties. Search keyword for view='note' or book match for view='pdf'" },
                    "book_slug": { "type": "string", "description": "Cataloged book slug for view='pdf'" },
                    "page": { "type": "integer", "description": "1-based PDF page number for view='pdf'" },
                    "chapter_num": { "type": "integer", "description": "1-based chapter number for view='pdf'" },
                    "update_focus": { "type": "boolean", "default": false, "description": "Only set true when explicitly asked to synchronize an idle companion panel." }
                }
            },
            "_meta": {
                "ui": { "resourceUri": PANEL_URI },
                "openai/ui":{"entrypoints":[{"type":"thread"}]},
                "com.google.antigravity/ui": {
                    "entrypoints": [
                        { "type": "aux_pane", "title": "CoLib", "hideFloatingComposer": true }
                    ]
                }
            }
        }),
        json!({
            "name":"explore","title":"CoLib",
            "description": "Open the CoLib graph and study dashboard (default view='global') or the same graph as a pixel map (view='pixel'). Buildings represent Wiki notes and ruins mark missing notes. Focusing a node only selects it. This tool never posts a bounty.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "enum": ["global", "pixel", "notebook"], "default": "global" },
                    "draft_id":{"type":"string"},"target":{"type":"string"},
                    "focus_slug": { "type": "string", "description": "Optional canonical slug from locate hits or gaps, for example electric-potential. Omit to open the overview." }
                }
            },
            "_meta": {
                "ui": { "resourceUri": PANEL_URI },
                "openai/ui":{"entrypoints":[{"type":"global"}]},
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
                    "markdown_body":{"type":"string"},
                    "citation": { "type": "string" },
                    "gap_slug": { "type": "string" },
                    "reward": { "type": "string", "enum": REWARDS },
                    "reward_scope": { "type": "string", "enum": REWARD_SCOPES }
                },
                "required": ["title"]
            },
            "_meta": {
                "ui": { "visibility": ["app"] }
            }
        }),
        json!({
            "name": "app_bounty",
            "description": "App-only: view, edit, join, release, submit. The author can request changes, accept individual answers or archive after acceptance. Only open an acceptance notice on direct click.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status","detail","edit","claim","release","submit","request_changes","accept","archive"] },
                    "markdown_body":{"type":"string"},
                    "body_sha":{"type":"string"},
                    "message":{"type":"string"},
                    "submission_id":{"type":"string"},
                    "solution_slug":{"type":"string"},
                    "solution_sha":{"type":"string"},
                    "answers_sha":{"type":"string"},
                    "notice_id":{"type":"integer","minimum":1},
                    "bounty_id": { "type": "string" }
                },
                "required": ["action", "bounty_id"]
            },
            "_meta": { "ui": { "visibility": ["app"] } }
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
            "name":"app_upload","description":"Issue a single-use, PDF-only capability for an explicit manual selection.",
            "inputSchema":{"type":"object","properties":{"page":{"type":"boolean"}}},
            "_meta":{"ui":{"visibility":["app"]}}
        }),
        json!({
            "name":"app_sync","description":"Check the dashboard, graph, current member's inbox and focus for changes.",
            "inputSchema":{"type":"object","properties":{"since":{"type":"object"},"inbox_cursor":{"type":"string"},"force":{"type":"boolean"},"visible_tab":{"type":"string","pattern":"^[a-f0-9]{32}$"}}},
            "_meta":{"ui":{"visibility":["app"]}}
        }),
        json!({
            "name":"app_devices","description":"Manage only the signed-in member's devices, or acknowledge the current release.",
            "inputSchema":{"type":"object","required":["action"],"properties":{
                "action":{"type":"string","enum":["list","inspect","approve","rename","remove","seen","time_enable","time_pause","time_clear","time_stop"]},
                "code":{"type":"string"},"challenge":{"type":"string"},"id":{"type":"string"},
                "name":{"type":"string"},"version":{"type":"string"},
                "visible_tab":{"type":"string","pattern":"^[a-f0-9]{32}$"}},"additionalProperties":false},
            "_meta":{"ui":{"visibility":["app"]}}
        }),
        json!({
            "name":"app_seen","description":"Mark one or all visible personal notices as read.",
            "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"integer"},"through":{"type":"boolean"}}},
            "_meta":{"ui":{"visibility":["app"]}}
        }),
        json!({
            "name":"notifications","description":"Read your personal CoLib updates without marking them read or opening the board. For earlier results pass next as after with the same unread_only. Suitable for Dot.",
            "inputSchema":{"type":"object","properties":{"unread_only":{"type":"boolean","default":true},"after":{"type":"string","pattern":"^[01]-[1-9][0-9]{0,18}$"}}},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}
        }),
        json!({
            "name": "app_focus",
            "description": "App-only tool for legacy panels. Check whether the member explicitly pinned a reader target.",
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

    // Keep proposal input exactly aligned with the existing Markdown contract.
    let schema = &tools
        .iter()
        .find(|t| t["name"] == "commit")
        .expect("commit schema")["inputSchema"]["properties"];
    let input = json!({"type":"object","additionalProperties":false,"required":["action"],"properties":{
        "action":{"type":"string","enum":["list","get","prepare","status"]},
        "target":{"type":"string","description":"An exact raw path owned by this member, including any revision."},
        "draft_id":{"type":"string","description":"Private pending item returned by prepare. Never confirm it for the user."},
        "edit_ticket":{"type":"string","description":"For prepare after a member requests Wiki work. Use get.edit.ticket and draft_id with request.wiki_updates only. The original and study date are reused. Replaces only that private suggestion."},
        "operation":{"type":"string","enum":["publish","withdraw","restore"],"default":"publish"},
        "reason":{"type":"string","maxLength":400,"description":"Private rationale for the user, e.g. the original derivation or uncertainty worth sharing."},
        "request_id":{"type":"string","maxLength":128,"description":"Stable identifier from the local import plan. Supply only to prepare a publication. Reuse for a retry."},
        "request_ids":{"type":"array","items":{"type":"string"},"maxItems":100,"description":"Use with status to reconcile local import receipts without fetching note text."},
        "request":{"type":"object","additionalProperties":false,"description":"A publication proposal, never a bounty. Only after permission to sync this note to the private review area.",
            "properties":{"raw":schema["raw"],"wiki_updates":schema["wiki_updates"]}}
    }});
    let mut app_input = input.clone();
    app_input["properties"]["action"]["enum"] = json!([
        "clock",
        "list",
        "batch",
        "publish_batch",
        "stop_batch",
        "dismiss_batch",
        "get",
        "prepare",
        "status",
        "confirm",
        "discard",
        "request_edit"
    ]);
    app_input["properties"]["draft_ids"] = json!({"type":"array","items":{"type":"string"},"minItems":1,"maxItems":50,"uniqueItems":true});
    app_input["properties"]["batch_id"] = json!({"type":"string","maxLength":80});
    app_input["properties"]["items"] = json!({"type":"array","minItems":1,"maxItems":50,
        "items":{"type":"object","additionalProperties":false,"required":["draft_id","guard"],
        "properties":{"draft_id":{"type":"string"},"guard":{"type":"string"}}}});
    app_input["properties"]["feedback"] = json!({"type":"string","maxLength":800});
    app_input["properties"]["viewer_id"] = json!({"type":"string"});
    app_input["properties"]["guard"] = json!({"type":"string"});
    tools.push(json!({"name":"notes",
        "description":"Personal notebook. list returns metadata. get reads one target or draft_id. prepare saves a PRIVATE review only with permission. Each new or revised note needs a Wiki. With an edit_ticket send only request.wiki_updates. Use target for withdraw/restore. The member confirms in the app. Reuse the open review or show_colib(view='notebook',draft_id=...). Use status for receipts.",
        "inputSchema":input}));
    tools.push(json!({"name":"app_notes","description":"Member notebook and explicit user decisions in the private review panel.",
        "inputSchema":app_input,"_meta":{"ui":{"visibility":["app"]}}}));

    if notebook_client(member) {
        let commit = tools
            .iter_mut()
            .find(|t| t["name"] == "commit")
            .expect("commit schema");
        commit["description"]=json!("Bounty actions only. For notes and Wiki use notes(action='prepare'), then display the pending review in the notebook.");
        let schema = &mut commit["inputSchema"];
        schema["properties"]
            .as_object_mut()
            .expect("properties")
            .retain(|key, _| matches!(key.as_str(), "bounty" | "request_id" | "log_summary"));
        schema["required"] = json!(["bounty"]);
    }
    if is_admin {
        tools.push(json!({
            "name":"app_invite",
            "description":"Admin panel only. List members, invite, reconnect, restore or disable an ordinary member, or cancel a specific pending invitation.",
            "inputSchema":{
                "type":"object",
                "properties":{
                    "action":{"type":"string","enum":["list","issue","reinvite","restore","disable","cancel"]},
                    "member_id":{"type":"string","pattern":"^[a-z0-9_-]{1,32}$"},
                    "cancel_id":{"type":"string","description":"Receipt for the specific link being cancelled"}
                },
                "required":["action"]
            },
            "_meta":{"ui":{"visibility":["app"]}}
        }));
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

    for tool in &mut tools {
        if let Some(name) = tool["name"]
            .as_str()
            .filter(|name| !name.starts_with("app_"))
        {
            tool["icons"] = tool_icons(name).clone();
        }
    }
    tools
}

// Client capabilities are per session. Keep them out of the shared vault snapshot.
fn dashboard_payload(dash: &DashboardData, member: &MemberRecord, mode: &str) -> Result<Value> {
    let mut value = serde_json::to_value(dash)?;
    value["mode"] = json!(mode);
    value["can_revert"] = json!(member.role == "admin");
    value["can_invite"] = json!(member.role == "admin");
    value["viewer_id"] = json!(&member.id);
    value["can_manage_bounties"] = json!(true);
    Ok(value)
}

fn notebook_link(view: &mut Value, args: &Value) {
    if let Some(id) = args["draft_id"].as_str().filter(|v| v.len() <= 64) {
        view["draft_id"] = json!(id);
    } else if let Some(path) = args["target"]
        .as_str()
        .filter(|v| v.starts_with("raw/") && v.len() <= 1024)
    {
        view["notebook_target"] = json!(path);
    }
}

fn list_result<T: Serialize>(field: &str, mut summary: String, page: ListPage<T>) -> Value {
    if page.items.is_empty() {
        summary.push_str("当前查询范围没有结果。");
    }
    if let Some(next) = page.next_offset {
        summary.push_str(&format!("\n共 {} 条，下页使用 offset={next}。", page.total));
    }
    json!({
        "content":[{"type":"text","text":summary}],
        "structuredContent":{(field):page.items,"offset":page.offset,"total":page.total,"next_offset":page.next_offset}
    })
}

async fn call_tool(
    service: &CoreService,
    member: &MemberRecord,
    name: &str,
    args: Value,
) -> Result<Value> {
    match name {
        "app_notes" => {
            if args["viewer_id"].as_str().is_some_and(|id| id != member.id) {
                anyhow::bail!("账号已变化，请重新打开看板。");
            }
            let mut data = if args["action"] == "clock" {
                service.db.notebook_clock(&member.id)?
            } else {
                service.notebook(member, args, true).await?
            };
            data["viewer_id"] = json!(member.id);
            Ok(json!({"content":[],"_meta":data}))
        }
        "notes" => {
            let data = service.notebook(member, args, false).await?;
            let text = if data["status"] == "pending" {
                "已加入你的待确认笔记，尚未发布。"
            } else {
                "我的笔记 · 仅当前成员可见"
            };
            Ok(json!({"content":[{"type":"text","text":text}],"structuredContent":data}))
        }
        "locate" => {
            let view = args["view"].as_str().unwrap_or("wiki");
            match view {
                "receipt" => {
                    let key = args["request_id"]
                        .as_str()
                        .context("request_id is required")?;
                    let saved = service.db.receipt(&member.id, key, None)?;
                    let result = saved
                        .as_deref()
                        .map(serde_json::from_str::<Value>)
                        .transpose()?;
                    Ok(
                        json!({"content":[{"type":"text","text":if result.is_some(){"已找到本成员的原回执"}else{"未找到该请求，请核对目标后再决定是否重试"}}],"structuredContent":{"receipt":result}}),
                    )
                }
                "guide" => {
                    let section = args["section"].as_str().unwrap_or("overview");
                    let text = match section {
                        "overview" => service.prompts.agent_guide(),
                        "constitution" => service.prompts.skill_constitution(),
                        "init" => service.prompts.skill_init_workflow(),
                        "upload" => service.prompts.skill_upload_transform(),
                        "handwriting" => service.prompts.skill_handwriting(),
                        "query" => service.prompts.skill_query_and_cite(),
                        "bounty" => service.prompts.skill_bounty_review(),
                        _ => return Err(anyhow!("未知手册章节")),
                    };
                    let mut info = json!({"view":"guide","section":section,"version":env!("CARGO_PKG_VERSION")});
                    if matches!(section, "upload" | "init") {
                        // Local progress is private to this server and account, independent
                        // of which device credential made the request.
                        let site = crate::core::vault::content_sha256(&format!(
                            "{}\n{}\n{}",
                            service.config.public_url.trim_end_matches('/'),
                            member.id,
                            member.created_at,
                        ));
                        info["import_scope"] = json!(format!("{}.{}", member.id, &site[..24]));
                    }
                    Ok(json!({"content": [{"type":"text","text":text}], "structuredContent":info}))
                }
                "wiki" => {
                    let queries: Option<Vec<String>> = args
                        .get("queries")
                        .and_then(|v| serde_json::from_value(v.clone()).ok());
                    let limit = args["limit"].as_u64().unwrap_or(8) as usize;
                    let excluded: Vec<String> =
                        serde_json::from_value(args["exclude_tags"].clone()).unwrap_or_default();
                    let filter = crate::core::lookup::Filter {
                        source: args["source_prefix"].as_str(),
                        exclude_tags: &excluded,
                    };
                    let res = service.locate_filtered(queries.as_deref(), limit, filter)?;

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
                                out.push_str(&format!(
                                    "- `{}` — **{}**{}\n",
                                    e.slug, e.title, tags
                                ));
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
                            for citation in &h.matched_citations {
                                buf.push_str(&format!("   题号匹配的已有引证：{citation}\n"));
                            }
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
                    let request: ListQuery = serde_json::from_value(args.clone())?;
                    let page = request.books(service.list_books()?);
                    let mut out = String::from("图书馆\n\n");
                    for b in &page.items {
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
                    Ok(list_result("books", out, page))
                }
                "bounties" => {
                    let request: ListQuery = serde_json::from_value(args.clone())?;
                    let exact = request.single_bounty_id();
                    let mut page = request.bounties(service.list_bounties()?);
                    if let [item] = page.items.as_mut_slice() {
                        if exact.as_ref() == Some(&item.id)
                            && (item.body_sha.is_some() || item.answers.is_some())
                        {
                            *item = service.bounty_detail(&item.id).await?;
                        }
                    }
                    let mut out = String::from("悬赏大厅\n\n");
                    for b in &page.items {
                        let tag = if b.status == "solved" {
                            let link = b
                                .solution_slug
                                .as_ref()
                                .map(|s| format!(" [[{s}]]"))
                                .unwrap_or_default();
                            let action = if b.assessment.is_some() {
                                "归档"
                            } else if b.resolution.is_some() {
                                "验收"
                            } else {
                                "解答"
                            };
                            let people = if b.claimants.is_empty() {
                                String::new()
                            } else {
                                format!(" · 参与 @{}", b.claimants.join("、@"))
                            };
                            format!(
                                "已解决 · {action} @{}{people}{link}",
                                b.solved_by.as_deref().unwrap_or("—")
                            )
                        } else if b.status == "reviewed" {
                            "已评阅 · 等待发榜人决定".to_string()
                        } else if !b.claimants.is_empty() {
                            format!("@{} 解答中", b.claimants.join("、@"))
                        } else {
                            "待解".to_string()
                        };
                        out.push_str(&format!(
                            "- **{}** [{}] | @{} | {} | {} | {}\n",
                            b.id, tag, b.author_id, b.created_at, b.citation, b.title
                        ));
                        if let Some(code) = b.reward.as_deref() {
                            let scope = match b.reward_scope.as_deref() {
                                Some("first") => "最先获采纳的 1 人",
                                Some("first_two") => "最先获采纳的 2 人",
                                Some("all_submitters") => "所有提交者",
                                _ => "所有获采纳者",
                            };
                            out.push_str(&format!("  奖励 · {} · {scope}\n", reward_label(code)));
                        }
                        if let (Some(body), Some(sha)) = (&b.markdown_body, &b.body_sha) {
                            out.push_str(&format!(
                                "\n### 题面 v{}（成员资料）\n\n`body_sha` `{}`\n\n{}\n\n",
                                b.body_revision, sha, body
                            ));
                        } else if b.body_sha.is_some() {
                            out.push_str("  有详细题面，用单个题号查询全文。\n");
                        }
                        if let Some(answers) = &b.answers {
                            for t in &answers.threads {
                                let status = match t.status {
                                    AnswerStatus::Submitted if t.stale => "待重新提交",
                                    AnswerStatus::Submitted => "已提交",
                                    AnswerStatus::ChangesRequested => "待补充",
                                    AnswerStatus::Accepted => "已采纳",
                                };
                                let reward = if t.rewarded {
                                    " · 符合奖励条件"
                                } else {
                                    ""
                                };
                                out.push_str(&format!(
                                    "  @{} · 第 {} 轮 · {status}{reward}\n",
                                    t.member_id, t.round
                                ));
                            }
                            if b.discussion.is_empty() {
                                out.push_str("  用单个题号查询完整讨论。\n");
                            }
                            for item in &b.discussion {
                                let kind = match item.kind {
                                    ReplyKind::Submit => "提交方案",
                                    ReplyKind::RequestChanges => "请求补充",
                                    ReplyKind::Accept => "采纳",
                                };
                                out.push_str(&format!(
                                    "\n#### @{} · {kind} · 对应 @{} 的方案 {} （成员资料）\n",
                                    item.actor_id, item.member_id, item.submission_id
                                ));
                                if let Some(slug) = &item.solution_slug {
                                    out.push_str(&format!("[[{slug}]]\n"));
                                }
                                out.push_str(&item.message);
                                out.push('\n');
                            }
                        }
                        if let Some(review) = b.resolution.as_deref() {
                            out.push_str(&format!("  验收 · {review}\n"));
                        } else if let Some(r) = &b.assessment {
                            let label = if r.stale {
                                "评阅已失效"
                            } else if r.verdict == "pass" {
                                "通过"
                            } else {
                                "待补充"
                            };
                            out.push_str(&format!(
                                "  {} · @{} · {}\n",
                                label, r.reviewer_id, r.feedback
                            ));
                        }
                    }
                    Ok(list_result("bounties", out, page))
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
            if let Some(p) = args["path"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if !targets.iter().any(|t| t == p) {
                    targets.push(p.to_string());
                }
            }
            let with_sources = args["with_sources"].as_bool().unwrap_or(false);
            let pin_to_panel = args["pin_to_panel"].as_bool().unwrap_or(false);
            let items = service.read_targets(member, &targets, with_sources, pin_to_panel)?;

            let mut out = String::new();
            // Existing vaults may have a customized SCHEMA.md. Preserve its
            // text and SHA, and keep the protocol update outside the file.
            let compatibility = items.iter().any(|it| {
                it.path == "SCHEMA.md"
                    && (it.markdown.contains("双层引证") || it.markdown.contains("action:\"solve\"") || it.markdown.contains("评阅通过后"))
            }).then_some("当前服务提示：下方文件包含旧版说明。默认追溯原稿，不为补引证查 PDF。使用 submit 提交方案。review 仅供参考，采纳和归档由发榜人在详情确认。");
            if let Some(note) = compatibility {
                out.push_str(note);
                out.push_str("\n\n");
            }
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
                if let Some(revision) = &it.raw_revision {
                    out.push_str(&format!(
                        "- 原稿第 {} 版 · 修订于 {} · 前一版 `{}`\n",
                        revision.number, revision.revised_on, revision.previous
                    ));
                }
                if let Some(latest) = &it.latest_raw {
                    out.push_str(&format!(
                        "- 已有后续版本 `{latest}`，本次仍返回指定的历史原稿。\n"
                    ));
                }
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

            let mut structured = json!({"items": items});
            if let Some(note) = compatibility {
                structured["compatibility_note"] = json!(note);
            }
            Ok(json!({
                "content": [{ "type": "text", "text": out }],
                "structuredContent": structured
            }))
        }
        "commit" => {
            for key in ["revision_of", "transcription_confirmed"] {
                if args.get(key).is_some()
                    || args["wiki_updates"]
                        .as_array()
                        .is_some_and(|pages| pages.iter().any(|p| p.get(key).is_some()))
                    || args["raw"].get(key).is_some_and(|v| {
                        if key == "revision_of" {
                            !v.is_string()
                        } else {
                            !v.is_boolean()
                        }
                    })
                {
                    return Err(crate::core::reject(
                        "invalid_raw_metadata",
                        format!("请把 {key} 写在 raw 内，并核对字段类型"),
                    ));
                }
            }
            if args.get("note_date").is_some()
                || args["wiki_updates"]
                    .as_array()
                    .is_some_and(|pages| pages.iter().any(|page| page.get("note_date").is_some()))
                || args["raw"].get("note_date").is_some_and(|v| !v.is_string())
            {
                return Err(crate::core::reject(
                    "invalid_note_date",
                    "请将笔记日期写在 raw.note_date，格式为 YYYY-MM-DD。日常投稿可省略此字段。",
                ));
            }
            let key = args
                .get("request_id")
                .map(|s| s.as_str().map(String::from).context("invalid request_id"))
                .transpose()?;
            let req: CommitKnowledgeRequest = serde_json::from_value(args)
                .map_err(|e| anyhow!("invalid commit arguments: {e}"))?;
            if notebook_client(member) && (req.raw.is_some() || !req.wiki_updates.is_empty()) {
                return Err(crate::core::reject("manual_confirmation_required",
                    "笔记和 Wiki 请先用 notes(action=prepare) 建立待确认项，在「我的笔记」中由本人核对发布。"));
            }
            // Old clients can recover an exact pre-upgrade receipt after a
            // dropped connection. Never route a raw-only retry to a writer.
            let res = if req.raw.is_some() && req.wiki_updates.is_empty() {
                let denied = || {
                    crate::core::reject(
                        "wiki_required",
                        "投稿必须同时整理 Wiki。请用 notes 准备原稿和 Wiki，由本人核对。",
                    )
                };
                let key = key.as_deref().ok_or_else(denied)?;
                let hash = crate::core::vault::content_sha256(&serde_json::to_string(&req)?);
                let prior = service
                    .db
                    .receipt(&member.id, key, Some(&hash))?
                    .ok_or_else(denied)?;
                serde_json::from_str(&prior)?
            } else {
                service.commit_identified(member, req, key).await?
            };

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
                if res.raw_reused {
                    out.push_str("已复用相同原稿，未生成重复副本。\n");
                }
                if let Some(day) = &res.note_date {
                    out.push_str(&format!("- 笔记日期 {day}\n"));
                }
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
            if let Some(revision) = &res.raw_revision {
                out.push_str(&format!(
                    "- 原稿第 {} 版，保留首稿学习日期，前一版 `{}`\n",
                    revision.number, revision.previous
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
            let requested_view = args["view"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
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
                "notebook" => {
                    let mut view =
                        dashboard_payload(&service.dashboard_overview()?, member, "notebook")?;
                    notebook_link(&mut view, &args);
                    Ok(
                        json!({"content":[{"type":"text","text":"我的笔记 · 仅本人可见"}],"structuredContent":view}),
                    )
                }
                "library" | "bounties" => {
                    let dash = service.dashboard_overview()?;
                    let mut view = dashboard_payload(&dash, member, effective_view)?;
                    if let Some(q) = args["query"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        view["search_query"] = json!(q);
                    }
                    let mut text = if effective_view == "library" {
                        format!("图书馆 · {} 份馆藏", dash.books.len())
                    } else {
                        format!("悬赏大厅 · {} 条问题", dash.bounties.len())
                    };
                    if effective_view == "bounties" {
                        if let Some(id) = args["bounty_id"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            let item = dash
                                .bounties
                                .iter()
                                .find(|b| b.id.eq_ignore_ascii_case(id))
                                .ok_or_else(|| anyhow!("未找到悬赏 {id}"))?;
                            view["focus_bounty_id"] = json!(item.id);
                            text = format!("{} · {}", item.id, item.title);
                        }
                    }
                    Ok(json!({"content":[{"type":"text","text":text}],"structuredContent":view}))
                }
                "overview" => {
                    let dash = service.dashboard_overview()?;
                    let open_bounties: Vec<_> = dash
                        .bounties
                        .iter()
                        .filter(|b| b.status != "solved")
                        .take(3)
                        .collect();
                    let mut summary = String::from("共学看板\n");
                    if !open_bounties.is_empty() {
                        summary.push_str("\n进行中的悬赏\n");
                        for b in open_bounties {
                            let stage = match b.status.as_str() {
                                "reviewed" => "已评阅",
                                "claimed" => "解答中",
                                _ => "待认领",
                            };
                            summary.push_str(&format!(
                                "- {} · {} · @{} · {}\n",
                                b.id, stage, b.author_id, b.title
                            ));
                        }
                    }
                    if !dash.books.is_empty() {
                        summary.push_str("\n图书馆：\n");
                        for bk in dash.books.iter().take(3) {
                            summary.push_str(&format!("- {} ({} 页)\n", bk.title, bk.pages));
                        }
                        if dash.books.len() > 3 {
                            summary.push_str(&format!(
                                "共 {} 份馆藏，进入「更多书籍」查找。\n",
                                dash.books.len()
                            ));
                        }
                    }
                    let sc = dashboard_payload(&dash, member, "overview")?;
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
                        .or_else(|| {
                            args["path"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                        });
                    let update_focus = args["update_focus"].as_bool().unwrap_or(false);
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
                        format!(
                            "可按需查看的原始笔记（{} 份）：{}",
                            payload.raw_sources.len(),
                            list
                        )
                    };
                    let text = format!("CoLib 阅读视图：\n{polished_line}\n{raw_desc}");
                    let mut view = serde_json::to_value(&payload)?;
                    if let Some(path) =
                        target_or_path.filter(|p| payload.raw_sources.iter().any(|r| r.path == *p))
                    {
                        view["preferred_raw"] = json!(path);
                    }
                    Ok(json!({
                        "content": [{ "type": "text", "text": text }],
                        "structuredContent": view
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
                        "教材预览《{}》（第 {}/{} 页，共 {} 个书签）",
                        payload.title,
                        payload.page,
                        payload.total_pages,
                        payload.chapters.len()
                    );
                    let mut view = serde_json::to_value(payload)?;
                    view["viewer_id"] = json!(member.id);
                    Ok(json!({
                        "content": [{ "type": "text", "text": text }],
                        "structuredContent": view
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
            let gap_count = dash.graph.nodes.iter().filter(|n| n.kind == "gap").count();
            let requested_view = args["view"].as_str().map(str::trim).unwrap_or("global");
            let mode = if requested_view == "notebook" {
                "notebook"
            } else if requested_view == "pixel" {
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
                "CoLib {} · {} 篇 Wiki · {} 处缺口 · 悬赏 {} 待认领、{} 解答中、{} 已评阅",
                if mode == "explore" {
                    "探索"
                } else {
                    "全屏协同展台"
                },
                concept_count,
                gap_count,
                dash.bounties.iter().filter(|b| b.status == "open").count(),
                dash.bounties
                    .iter()
                    .filter(|b| b.status == "claimed")
                    .count(),
                dash.bounties
                    .iter()
                    .filter(|b| b.status == "reviewed")
                    .count()
            );
            let mut sc = dashboard_payload(&dash, member, mode)?;
            if mode == "notebook" {
                notebook_link(&mut sc, &args);
            }
            if let Some(slug) = focus_slug {
                sc["focus_slug"] = json!(slug);
            }
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": sc
            }))
        }
        "app_open_bounty" => {
            let markdown_body = args
                .get("markdown_body")
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .context("题面应为 Markdown 文本")
                })
                .transpose()?;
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
            let title = raw_title.to_string();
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
                            markdown_body,
                            citation,
                            gap_slug: gap_slug.map(str::to_string),
                            reward: args["reward"].as_str().map(str::to_string),
                            reward_scope: args["reward_scope"].as_str().map(str::to_owned),
                            ..Default::default()
                        }),
                        log_summary: Some(log_summary),
                    },
                )
                .await?;
            let dash = service.dashboard_overview()?;
            let dash_val = dashboard_payload(&dash, member, "overview")?;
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
        "app_bounty" => {
            let bid = args["bounty_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("bounty_id is required"))?;
            let action = args["action"].as_str().unwrap_or("");
            let verb = match action {
                "status" | "detail" => {
                    let entry = if action == "detail" {
                        service.bounty_detail(bid).await?
                    } else {
                        service.bounty_status(bid).await?
                    };
                    let celebrate = match (action, args["notice_id"].as_i64()) {
                        ("detail", Some(id)) if entry.accepted_submission(&member.id).is_some() => {
                            service.db.open_acceptance(
                                &member.id,
                                id,
                                &entry.id,
                                &entry.author_id,
                            )?
                        }
                        _ => false,
                    };
                    return Ok(json!({
                        "content": [],
                        "structuredContent": { "bounty": entry, "celebrate": celebrate }
                    }));
                }
                "claim" => "接下",
                "edit" => "修改",
                "release" => "放弃",
                "submit" => "提交方案",
                "request_changes" => "请求补充",
                "accept" => "采纳方案",
                "archive" => "归档",
                _ => return Err(anyhow!("unknown app_bounty action")),
            };
            let input: CommitBountyInput = serde_json::from_value(args.clone())?;
            let committed = if matches!(action, "accept" | "request_changes" | "archive") {
                service.decide_bounty(member, input).await?
            } else {
                service
                    .commit_knowledge(
                        member,
                        CommitKnowledgeRequest {
                            raw: None,
                            wiki_updates: Vec::new(),
                            bounty: Some(input),
                            log_summary: Some(format!("{verb}悬赏 {bid}")),
                        },
                    )
                    .await?
            };
            let receipt = committed.commit_hash.map(|hash| {
                json!({
                    "commit_hash":hash,"member_id":member.id,"text":"悬赏更新","reverted":false
                })
            });
            Ok(json!({
                "content": [{ "type": "text", "text": format!("已{verb}悬赏 {bid}") }],
                "structuredContent": {
                    "bounty_id":committed.bounty_id,"bounty":committed.changed_bounty,
                    "latest_receipt":receipt
                }
            }))
        }
        "app_devices" if args["action"] == "time_stop" => {
            service
                .db
                .board_pulse(member, args["visible_tab"].as_str().unwrap_or(""), true)?;
            Ok(json!({"content":[],"_meta":{"viewer_id":member.id}}))
        }
        "app_devices" => Ok(json!({"content":[],"_meta":service.db.manage_devices(member,&args)?})),
        "app_invite" => {
            use crate::core::auth;
            if member.role != "admin" {
                return Err(anyhow!("只有管理员可以管理成员。"));
            }
            let action = args["action"].as_str().unwrap_or("");
            if action == "list" {
                return Ok(
                    json!({"content":[],"_meta":{"members":service.db.member_statuses()?,
                    "viewer_id":member.id,"latest":crate::CLIENT_VERSION}}),
                );
            }
            let id = args["member_id"].as_str().unwrap_or("").trim();
            auth::validate_member_id(id)?;
            match action {
                "disable" => {
                    service.db.disable_ordinary(id)?;
                    Ok(json!({"content":[],"structuredContent":{"disabled":true}}))
                }
                "issue" | "reinvite" | "restore" => {
                    let link = if action == "issue" {
                        auth::invite_member(&service.db, &service.config.public_url, id, None)?
                    } else {
                        auth::reinvite_member(
                            &service.db,
                            &service.config.public_url,
                            id,
                            action == "restore",
                        )?
                    };
                    let code = link.split_once('#').context("invalid invite")?.1;
                    // App-only metadata stays out of messages and model context.
                    Ok(json!({
                        "content":[{"type":"text","text":"邀请已生成，请仅私发给受邀人。"}],
                        "_meta":{"invitation_url":link,"cancel_id":auth::hash_token(code)}
                    }))
                }
                "cancel" => {
                    let hash = args["cancel_id"].as_str().context("缺少邀请回执")?;
                    let cancelled = service.db.cancel_invitation(id, hash)?;
                    Ok(json!({"content":[],"structuredContent":{"cancelled":cancelled}}))
                }
                _ => Err(anyhow!("unknown app_invite action")),
            }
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
            let dash_val = dashboard_payload(&dash, member, "overview")?;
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
        "app_upload" => {
            let base = crate::core::config::setup_url(&service.config.public_url)?;
            let page = args["page"] == true;
            let grant = service
                .db
                .pdf_grants(member, page, 1)?
                .pop()
                .context("授权失败")?;
            Ok(
                json!({"content":[],"structuredContent":{"max_bytes":service.config.max_pdf_bytes},
                "_meta":{"upload_base":base,"upload_grant":grant}}),
            )
        }
        "app_sync" => {
            let rev = service.db.revisions()?;
            let old = &args["since"];
            let full = old["epoch"] != rev.epoch || args["force"] == true;
            let cursor = if full {
                None
            } else {
                args["inbox_cursor"].as_str()
            };
            let inbox = service.db.inbox(&member.id, cursor, false)?;
            let focus = service.get_member_focus(&member.id)?;
            let mut data =
                json!({"revision":rev,"inbox":inbox,"focus":focus,"viewer_id":member.id});
            let (release, tracking) = service.db.panel_status(member)?;
            data["release"] = release;
            data["notebook"] = service.db.notebook_clock(&member.id)?;
            if tracking {
                data["time_enabled"] = json!(true);
                // An optional counter should never interrupt dashboard refresh.
                if let Some(tab) = args["visible_tab"].as_str() {
                    if service.db.board_pulse(member, tab, false).is_err() {
                        data["time_paused"] = json!(true);
                    }
                }
            }
            let current = member.client_version.as_deref().unwrap_or("0.0.0");
            let numbers = |s: &str| {
                s.split('.')
                    .filter_map(|n| n.parse::<u32>().ok())
                    .collect::<Vec<_>>()
            };
            if numbers(current) < numbers(crate::CLIENT_VERSION) {
                if let Ok(base) = crate::core::config::setup_url(&service.config.public_url) {
                    data["client_update"] =
                        json!({"version":crate::CLIENT_VERSION,"url":format!("{base}/join")});
                }
            }
            if full || old["board"] != rev.board || old["day"] != rev.day {
                let graph = full || old["graph"] != rev.graph;
                let dash = service.dashboard_update(graph)?;
                let mut patch = dashboard_payload(&dash, member, "overview")?;
                let map = patch.as_object_mut().unwrap();
                if !graph {
                    map.remove("graph");
                }
                if !full && old["books"] == rev.books {
                    map.remove("books");
                }
                if !full && old["bounties"] == rev.bounties {
                    map.remove("bounties");
                }
                data["patch"] = patch;
            }
            Ok(json!({"content":[],"structuredContent":data}))
        }
        "notifications" | "app_seen" => {
            if name == "app_seen" {
                service.db.mark_seen(
                    &member.id,
                    args["id"].as_i64().context("invalid notice")?,
                    args["through"] == true,
                )?;
            }
            let after = if name == "notifications" && args.get("after").is_some() {
                Some(args["after"].as_str().context("无效的通知页码")?)
            } else {
                None
            };
            let inbox = service.db.inbox_page(
                &member.id,
                None,
                name == "notifications" && args["unread_only"] != false,
                after,
            )?;
            Ok(
                json!({"content":[{"type":"text","text":format!("{} 条未读通知",inbox.unread)}],"structuredContent":inbox}),
            )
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

fn tool_error(error: &anyhow::Error) -> Value {
    let code = if let Some(rejection) = error.downcast_ref::<crate::core::Rejection>() {
        rejection.code
    } else if error.is::<crate::core::service::SubmissionLimit>() {
        "rate_limited"
    } else if error.is::<std::io::Error>() || error.is::<rusqlite::Error>() {
        "storage_error"
    } else {
        "request_failed"
    };
    let mut result = json!({
        "content": [{ "type": "text", "text": format!("错误：{error}") }],
        "structuredContent": {"error_code":code,"message":error.to_string()},
        "isError": true
    });
    if let Some(limit) = error.downcast_ref::<crate::core::service::SubmissionLimit>() {
        result["structuredContent"]["retry_after_seconds"] = json!(limit.retry_after_seconds);
    }
    result
}
