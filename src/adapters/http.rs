use crate::adapters::mcp::{handle_rpc_value, RpcDispatchOutcome};
use crate::core::db::MemberRecord;
use crate::core::service::{CoreService, SubmitMarkdownRequest, UploadPdfResult};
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
use tokio::io::AsyncWriteExt;
use tower_http::cors::CorsLayer;

pub fn build_router(service: CoreService) -> Router {
    let max_upload = service.config.max_pdf_bytes + (2 * 1024 * 1024);
    Router::new()
        .route("/health", get(health_handler))
        .route("/mcp", post(mcp_handler).get(mcp_get_handler).delete(mcp_delete_handler))
        .route("/mcp/", post(mcp_handler).get(mcp_get_handler).delete(mcp_delete_handler))
        .route("/api/upload", post(upload_handler))
        .route("/api/dashboard", get(dashboard_handler))
        .route("/api/books/{book_id}/pdf", get(download_book_pdf_handler))
        .layer(DefaultBodyLimit::max(max_upload))
        .layer(CorsLayer::permissive())
        .with_state(service)
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "colib",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

fn require_member(service: &CoreService, headers: &HeaderMap) -> Result<MemberRecord, Response> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    match service.authenticate_bearer(auth_header) {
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
    let mut resp = (
        StatusCode::METHOD_NOT_ALLOWED,
        "Streamable HTTP SSE GET not offered; use POST /mcp",
    )
        .into_response();
    resp.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST, DELETE"));
    resp
}

async fn mcp_delete_handler(
    State(service): State<CoreService>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_member(&service, &headers) {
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
    State(service): State<CoreService>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let member = match require_member(&service, &headers) {
        Ok(m) => m,
        Err(resp) => return resp,
    };

    match handle_rpc_value(&service, &member, body).await {
        RpcDispatchOutcome::BadRequest(err_val) => {
            (StatusCode::BAD_REQUEST, Json(err_val)).into_response()
        }
        RpcDispatchOutcome::NotificationAccepted => {
            let mut resp = StatusCode::ACCEPTED.into_response();
            attach_session_header(&mut resp, &headers, &member.id);
            resp
        }
        RpcDispatchOutcome::Response(val) => {
            let mut resp = (StatusCode::OK, Json(val)).into_response();
            attach_session_header(&mut resp, &headers, &member.id);
            resp
        }
    }
}

async fn dashboard_handler(
    State(service): State<CoreService>,
    headers: HeaderMap,
) -> Response {
    if let Err(resp) = require_member(&service, &headers) {
        return resp;
    }
    match service.dashboard_overview() {
        Ok(dash) => (StatusCode::OK, Json(dash)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn download_book_pdf_handler(
    State(service): State<CoreService>,
    headers: HeaderMap,
    AxumPath(book_id): AxumPath<String>,
) -> Response {
    if let Err(resp) = require_member(&service, &headers) {
        return resp;
    }
    match service.read_pdf_bytes(&book_id).await {
        Ok(Some(bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/pdf")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Ok(None) => (StatusCode::NOT_FOUND, "PDF not found").into_response(),
        Err(e) => {
            let msg = e.to_string();
            let code = if msg.contains("invalid book_slug") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (code, msg).into_response()
        }
    }
}

/// True streaming multipart upload for `.md` and `.pdf` files.
/// Writes uploaded chunks straight to disk with constant memory usage, then delegates to `CoreService`.
async fn upload_handler(
    State(service): State<CoreService>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let member = match require_member(&service, &headers) {
        Ok(m) => m,
        Err(resp) => return resp,
    };

    match service.check_rate_limit(&member.id) {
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

    let tmp_dir = service.config.data_dir.join("tmp");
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
                service.config.max_pdf_bytes
            } else {
                service.config.max_md_bytes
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
                    high_quality =
                        matches!(val.trim().to_ascii_lowercase().as_str(), "high" | "true" | "1");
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
        match service.submit_markdown(
            &member,
            SubmitMarkdownRequest {
                title,
                content,
                kind,
                library_citation: citation_opt,
            },
            false,
        ) {
            Ok(res) => (
                StatusCode::ACCEPTED,
                Json(json!({
                    "job_id": res.job_id,
                    "status": "queued",
                    "kind": "markdown",
                    "raw_path": res.raw_path,
                    "member_id": res.member_id,
                    "bytes": res.bytes
                })),
            )
                .into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        }
    } else {
        match service
            .ingest_uploaded_pdf(&member, &tmp_file, title, title_explicit, kind_opt, high_quality)
            .await
        {
            Ok(UploadPdfResult::ShortAutoIngest {
                job_id,
                book_slug,
                title,
                page_count,
                chapters,
                member_id,
            }) => (
                StatusCode::ACCEPTED,
                Json(json!({
                    "job_id": job_id,
                    "status": "queued",
                    "mode": "short_pdf_auto_ingest",
                    "book_slug": book_slug,
                    "title": title,
                    "page_count": page_count,
                    "chapters": chapters,
                    "member_id": member_id
                })),
            )
                .into_response(),
            Ok(UploadPdfResult::LongOnDemand {
                book_slug,
                title,
                page_count,
                chapters,
                commit_hash,
                member_id,
            }) => (
                StatusCode::CREATED,
                Json(json!({
                    "status": "cataloged",
                    "mode": "long_pdf_on_demand",
                    "book_slug": book_slug,
                    "title": title,
                    "page_count": page_count,
                    "chapters": chapters,
                    "commit_hash": commit_hash,
                    "member_id": member_id,
                    "hint": "Use MCP submit(action='ingest_chapter', book_slug, chapter_num) when ready to study a chapter."
                })),
            )
                .into_response(),
            Err(e) => {
                let msg = e.to_string();
                let status = if msg.contains("invalid PDF") {
                    StatusCode::BAD_REQUEST
                } else {
                    StatusCode::INTERNAL_SERVER_ERROR
                };
                (status, Json(json!({ "error": msg }))).into_response()
            }
        }
    }
}
