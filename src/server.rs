use crate::auth::authenticate_bearer;
use crate::config::AppConfig;
use crate::db::{Db, MemberRecord};
use crate::gemini::AiBackend;
use crate::git;
use crate::librarian::{IngestPdfPayload, LibrarianHandle, SubmitMdPayload};
use crate::mcp::{handle_rpc, JsonRpcRequest};
use crate::pdf;
use crate::vault::{
    load_or_build_dashboard, rebuild_derived_files, safe_vault_path, slugify, write_book_catalog,
    DocFrontmatter,
};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tower_http::cors::CorsLayer;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: Db,
    pub ai: Arc<dyn AiBackend>,
    pub librarian: LibrarianHandle,
}

pub fn build_router(state: AppState) -> Router {
    let max_upload = state.config.max_pdf_bytes + (2 * 1024 * 1024);
    Router::new()
        .route("/health", get(health_handler))
        .route("/mcp", post(mcp_handler).get(mcp_get_handler).delete(mcp_delete_handler))
        .route("/mcp/", post(mcp_handler).get(mcp_get_handler).delete(mcp_delete_handler))
        .route("/api/upload", post(upload_handler))
        .route("/api/dashboard", get(dashboard_handler))
        .route("/api/books/{book_id}/pdf", get(download_book_pdf_handler))
        .layer(DefaultBodyLimit::max(max_upload))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "colib",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

fn require_member(db: &Db, headers: &HeaderMap) -> Result<MemberRecord, Response> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    match authenticate_bearer(db, auth_header) {
        Ok(Some(m)) => Ok(m),
        Ok(None) => Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "jsonrpc": "2.0",
                "error": { "code": -32000, "message": "Unauthorized: invalid or missing Bearer token" },
                "id": null
            })),
        )
            .into_response()),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response()),
    }
}

async fn mcp_get_handler() -> Response {
    let mut resp = (StatusCode::METHOD_NOT_ALLOWED, "Streamable HTTP SSE GET not offered; use POST /mcp").into_response();
    resp.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST, DELETE"));
    resp
}

async fn mcp_delete_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_member(&state.db, &headers) {
        return resp;
    }
    StatusCode::NO_CONTENT.into_response()
}

fn attach_session_header(resp: &mut Response, headers: &HeaderMap, member_id: &str) {
    let sid = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("colib-{member_id}-v2"));
    if let Ok(val) = HeaderValue::from_str(&sid) {
        resp.headers_mut()
            .insert(HeaderName::from_static("mcp-session-id"), val);
    }
}

async fn mcp_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let member = match require_member(&state.db, &headers) {
        Ok(m) => m,
        Err(resp) => return resp,
    };

    if let Some(arr) = body.as_array() {
        if arr.is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "jsonrpc": "2.0",
                    "error": { "code": -32600, "message": "Invalid Request: empty batch" },
                    "id": null
                })),
            )
                .into_response();
        }
        let mut replies = Vec::new();
        for item in arr {
            match serde_json::from_value::<JsonRpcRequest>(item.clone()) {
                Ok(req) => {
                    if let Some(resp) = handle_rpc(
                        state.config.clone(),
                        state.db.clone(),
                        state.ai.clone(),
                        state.librarian.clone(),
                        &member,
                        req,
                    )
                    .await
                    {
                        replies.push(resp);
                    }
                }
                Err(e) => {
                    replies.push(crate::mcp::JsonRpcResponse {
                        jsonrpc: "2.0",
                        id: item.get("id").cloned(),
                        result: None,
                        error: Some(crate::mcp::JsonRpcError {
                            code: -32600,
                            message: format!("Invalid Request: {e}"),
                        }),
                    });
                }
            }
        }
        let mut resp = if replies.is_empty() {
            StatusCode::ACCEPTED.into_response()
        } else {
            (StatusCode::OK, Json(replies)).into_response()
        };
        attach_session_header(&mut resp, &headers, &member.id);
        return resp;
    }

    let req: JsonRpcRequest = match serde_json::from_value(body) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "jsonrpc": "2.0",
                    "error": { "code": -32600, "message": format!("Invalid Request: {e}") },
                    "id": null
                })),
            )
                .into_response();
        }
    };

    let mut resp = match handle_rpc(
        state.config,
        state.db,
        state.ai,
        state.librarian,
        &member,
        req,
    )
    .await
    {
        Some(r) => (StatusCode::OK, Json(r)).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    };
    attach_session_header(&mut resp, &headers, &member.id);
    resp
}

async fn dashboard_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_member(&state.db, &headers) {
        return resp;
    }
    match load_or_build_dashboard(&state.config.vault_dir, &state.db) {
        Ok(dash) => (StatusCode::OK, Json(dash)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn download_book_pdf_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(book_id): AxumPath<String>,
) -> Response {
    if let Err(resp) = require_member(&state.db, &headers) {
        return resp;
    }
    if book_id.is_empty()
        || book_id.contains("..")
        || book_id.contains('/')
        || book_id.contains('\\')
    {
        return (StatusCode::BAD_REQUEST, "invalid book_id").into_response();
    }
    let pdf_path = state.config.pdf_dir.join(format!("{book_id}.pdf"));
    if !pdf_path.is_file() {
        return (StatusCode::NOT_FOUND, "PDF not found").into_response();
    }
    match tokio::fs::read(&pdf_path).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/pdf")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// True streaming multipart upload for `.md` and `.pdf` files.
/// Writes uploaded chunks straight to disk with constant memory usage.
async fn upload_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let member = match require_member(&state.db, &headers) {
        Ok(m) => m,
        Err(resp) => return resp,
    };

    match state
        .db
        .check_and_record_rate_limit(&member.id, state.config.member_hourly_limit)
    {
        Ok(true) => {}
        Ok(false) => {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "hourly upload limit reached" })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    }

    let mut title_opt: Option<String> = None;
    let mut kind_opt: Option<String> = None;
    let mut citation_opt: Option<String> = None;
    let mut high_quality = false;
    let mut uploaded_ext: Option<String> = None;
    let mut uploaded_orig_name: Option<String> = None;
    let mut temp_path: Option<PathBuf> = None;
    let mut total_bytes = 0usize;

    let tmp_dir = state.config.data_dir.join("tmp");
    if let Err(e) = fs::create_dir_all(&tmp_dir) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "file" {
            let fname = field.file_name().unwrap_or("upload.md").to_string();
            let ext = std::path::Path::new(&fname)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if ext != "md" && ext != "markdown" && ext != "pdf" {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "only .md and .pdf files are supported" })),
                )
                    .into_response();
            }
            let max_allowed = if ext == "pdf" {
                state.config.max_pdf_bytes
            } else {
                state.config.max_md_bytes
            };

            let tmp_file_path = tmp_dir.join(format!(
                "upload-{}-{}.{}",
                member.id,
                Utc::now().timestamp_nanos_opt().unwrap_or(0),
                if ext == "pdf" { "pdf" } else { "md" }
            ));

            let mut file = match tokio::fs::File::create(&tmp_file_path).await {
                Ok(f) => f,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": e.to_string() })),
                    )
                        .into_response();
                }
            };

            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => {
                        total_bytes += chunk.len();
                        if total_bytes > max_allowed {
                            drop(file);
                            let _ = tokio::fs::remove_file(&tmp_file_path).await;
                            return (
                                StatusCode::PAYLOAD_TOO_LARGE,
                                Json(json!({ "error": format!("file exceeds {max_allowed} bytes limit") })),
                            )
                                .into_response();
                        }
                        if let Err(e) = file.write_all(&chunk).await {
                            drop(file);
                            let _ = tokio::fs::remove_file(&tmp_file_path).await;
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({ "error": e.to_string() })),
                            )
                                .into_response();
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        drop(file);
                        let _ = tokio::fs::remove_file(&tmp_file_path).await;
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({ "error": e.to_string() })),
                        )
                            .into_response();
                    }
                }
            }
            let _ = file.flush().await;
            uploaded_ext = Some(if ext == "pdf" { "pdf" } else { "md" }.to_string());
            uploaded_orig_name = Some(fname);
            temp_path = Some(tmp_file_path);
        } else {
            let val = field.text().await.unwrap_or_default();
            match field_name.as_str() {
                "title" => {
                    if !val.trim().is_empty() {
                        title_opt = Some(val.trim().to_string());
                    }
                }
                "kind" => {
                    if !val.trim().is_empty() {
                        kind_opt = Some(val.trim().to_string());
                    }
                }
                "citation" | "library_citation" => {
                    if !val.trim().is_empty() {
                        citation_opt = Some(val.trim().to_string());
                    }
                }
                "quality" | "high_quality" => {
                    high_quality = matches!(val.trim().to_ascii_lowercase().as_str(), "high" | "true" | "1");
                }
                _ => {}
            }
        }
    }

    let Some(tmp_file) = temp_path else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "missing multipart 'file' field" })),
        )
            .into_response();
    };
    let ext = uploaded_ext.unwrap_or_else(|| "md".to_string());
    let orig_name = uploaded_orig_name.unwrap_or_else(|| format!("upload.{ext}"));
    let fallback_title = std::path::Path::new(&orig_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| orig_name.clone());
    let title_explicit = title_opt.is_some();
    let title = title_opt.unwrap_or(fallback_title);
    let now = Utc::now();

    if ext == "md" {
        let content = match fs::read_to_string(&tmp_file) {
            Ok(c) => {
                let _ = fs::remove_file(&tmp_file);
                c
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_file);
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("invalid UTF-8 markdown: {e}") })),
                )
                    .into_response();
            }
        };

        let kind = kind_opt.unwrap_or_else(|| "note".to_string());
        let year = now.format("%Y").to_string();
        let date_str = now.format("%Y-%m-%d").to_string();
        let slug = slugify(&title);
        let raw_rel = format!("raw/{}/{year}/{date_str}-{slug}.md", member.id);
        let Ok(raw_full) = safe_vault_path(&state.config.vault_dir, &raw_rel) else {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid path" }))).into_response();
        };
        if let Some(parent) = raw_full.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let fm = DocFrontmatter {
            title: title.clone(),
            doc_type: format!("raw_{kind}"),
            summary: String::new(),
            tags: vec![kind.clone()],
            contributors: vec![member.id.clone()],
            updated: date_str,
        };
        let rendered = match crate::vault::render_with_frontmatter(&fm, &content) {
            Ok(r) => r,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": e.to_string() })),
                )
                    .into_response();
            }
        };
        if let Err(e) = fs::write(&raw_full, rendered) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }

        let job_id = format!("job-{}", now.format("%Y%m%d%H%M%S%3f"));
        let payload = SubmitMdPayload {
            raw_rel_path: raw_rel.clone(),
            title: title.clone(),
            kind,
            library_citation: citation_opt,
        };
        if let Err(e) = state.db.enqueue_job(
            &job_id,
            "ingest_md",
            &member.id,
            &serde_json::to_string(&payload).unwrap_or_default(),
        ) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        state.librarian.wake();

        return (
            StatusCode::ACCEPTED,
            Json(json!({
                "job_id": job_id,
                "status": "queued",
                "kind": "markdown",
                "raw_path": raw_rel,
                "member_id": member.id,
                "bytes": total_bytes
            })),
        )
            .into_response();
    }

    // PDF path: inspect with lopdf -> store raw PDF on local disk -> route short vs long PDF
    let book_slug = slugify(&title);
    if let Err(e) = fs::create_dir_all(&state.config.pdf_dir) {
        let _ = fs::remove_file(&tmp_file);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    let pdf_file_name = format!("{book_slug}.pdf");
    let final_pdf = state.config.pdf_dir.join(&pdf_file_name);
    if let Err(e) = fs::rename(&tmp_file, &final_pdf) {
        // Fallback across filesystems: copy then remove
        if let Err(ce) = fs::copy(&tmp_file, &final_pdf) {
            let _ = fs::remove_file(&tmp_file);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("{e}; copy failed: {ce}") })),
            )
                .into_response();
        }
        let _ = fs::remove_file(&tmp_file);
    }

    let inspection = match pdf::inspect_pdf(&final_pdf, &title) {
        Ok(info) => info,
        Err(e) => {
            let _ = fs::remove_file(&final_pdf);
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("invalid PDF: {e}") })),
            )
                .into_response();
        }
    };

    let display_title = if title_explicit {
        title.clone()
    } else {
        inspection.title.clone()
    };

    let is_short = inspection.page_count <= state.config.short_pdf_max_pages;
    let book_kind = if is_short {
        kind_opt.unwrap_or_else(|| "handout".to_string())
    } else {
        kind_opt.unwrap_or_else(|| "textbook".to_string())
    };

    if let Err(e) = write_book_catalog(
        &state.config.vault_dir,
        &book_slug,
        &display_title,
        &member.id,
        inspection.page_count,
        &book_kind,
        &inspection.chapters,
    ) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    if is_short {
        let job_id = format!("job-{}", now.format("%Y%m%d%H%M%S%3f"));
        let payload = IngestPdfPayload {
            pdf_file_name,
            book_slug: book_slug.clone(),
            title: display_title.clone(),
            page_count: inspection.page_count,
            high_quality,
        };
        if let Err(e) = state.db.enqueue_job(
            &job_id,
            "ingest_pdf",
            &member.id,
            &serde_json::to_string(&payload).unwrap_or_default(),
        ) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
        state.librarian.wake();

        (
            StatusCode::ACCEPTED,
            Json(json!({
                "job_id": job_id,
                "status": "queued",
                "mode": "short_pdf_auto_ingest",
                "book_slug": book_slug,
                "title": display_title,
                "page_count": inspection.page_count,
                "chapters": inspection.chapters.len(),
                "member_id": member.id
            })),
        )
            .into_response()
    } else {
        // Long textbook: catalog immediately without burning whole-book LLM tokens
        let _ = git::ensure_repo(
            &state.config.vault_dir,
            &state.config.git_branch,
            state.config.git_remote.as_deref(),
        );
        let _ = rebuild_derived_files(&state.config.vault_dir, &state.db);
        let _ = crate::search::index_single_markdown(
            &state.config.vault_dir,
            &state.db,
            state.ai.as_ref(),
            &format!("library/books/{book_slug}/CATALOG.md"),
        )
        .await;
        let commit_hash = git::commit_all(
            &state.config.vault_dir,
            &format!("librarian(catalog): @{} cataloged \"{}\" ({} pages)", member.id, display_title, inspection.page_count),
        )
        .ok()
        .flatten();
        let _ = git::push(
            &state.config.vault_dir,
            &state.config.git_branch,
            state.config.git_auto_push,
        );

        (
            StatusCode::CREATED,
            Json(json!({
                "status": "cataloged",
                "mode": "long_pdf_on_demand",
                "book_slug": book_slug,
                "title": display_title,
                "page_count": inspection.page_count,
                "chapters": inspection.chapters.len(),
                "commit_hash": commit_hash,
                "member_id": member.id,
                "hint": "Use MCP submit(action='ingest_chapter', book_slug, chapter_num) when ready to study a chapter."
            })),
        )
            .into_response()
    }
}
