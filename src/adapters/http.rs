use crate::adapters::mcp::{handle_rpc_value, panel_reply_parts, RpcDispatchOutcome};
use crate::core::db::MemberRecord;
use crate::core::service::{CommitRawInput, CoreService};
use axum::body::{Body, Bytes};
use axum::extract::FromRequestParts;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower_http::cors::CorsLayer;

pub fn build_router(service: CoreService) -> Router {
    let max_upload = service
        .config
        .max_pdf_bytes
        .max(service.config.max_md_bytes)
        .saturating_add(2 * 1024 * 1024);
    Router::new()
        .route("/health", get(health_handler))
        .route(
            "/mcp",
            post(mcp_handler)
                .get(mcp_get_handler)
                .delete(mcp_delete_handler),
        )
        .route(
            "/mcp/",
            post(mcp_handler)
                .get(mcp_get_handler)
                .delete(mcp_delete_handler),
        )
        .route("/api/upload", post(upload_handler))
        .route("/upload", get(upload_page))
        .route("/api/upload/grant", post(upload_grant))
        .route("/api/upload/pdf", post(manual_pdf))
        .route("/api/dashboard", get(dashboard_handler))
        .route("/api/books/{book_id}/pdf", get(download_book_pdf_handler))
        .layer(DefaultBodyLimit::max(max_upload))
        .layer(CorsLayer::permissive())
        .merge(super::join::routes(
            &service.config.public_url,
            &service.config.data_dir,
        ))
        .with_state(service)
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "colib",
        "version": env!("CARGO_PKG_VERSION"),
        "client_version": crate::CLIENT_VERSION
    }))
}

/// Authenticate before Axum buffers or parses a potentially large request.
struct Authenticated(MemberRecord);

impl FromRequestParts<CoreService> for Authenticated {
    type Rejection = Response;
    async fn from_request_parts(
        parts: &mut Parts,
        service: &CoreService,
    ) -> Result<Self, Response> {
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        match service.authenticate_bearer(auth_header) {
        Ok(Some(mut m)) => {
            let header=|name:&str|parts.headers.get(name).and_then(|v|v.to_str().ok());
            let client=header("x-colib-client").filter(|s|matches!(*s,"Codex"|"Antigravity"));
            m.client_version=header("x-colib-version").filter(|s|valid_version(s)).map(str::to_owned);
            let platform=header("x-colib-platform").filter(|s|matches!(*s,"macOS"|"Windows"|"Linux"));
            if let Err(err)=service.db.record_device_connection(&m,client,platform) {
                tracing::warn!(%err,"failed to record client activity");
            }
            Ok(Self(m))
        }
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
}

fn valid_version(s: &str) -> bool {
    s.len() <= 26
        && s.split('.').count() == 3
        && s.split('.')
            .all(|p| p.len() <= 8 && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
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

async fn mcp_delete_handler(_member: Authenticated) -> StatusCode {
    StatusCode::NO_CONTENT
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

// Paired clients expose the dashboard from their local MCP transport so the
// same tab can read the private selection ledger. Keep HTTP calls and resource
// reads working for already-open tabs and clients without that companion.
fn use_local_board(reply: &mut Value) {
    if let Some(batch) = reply.as_array_mut() {
        batch.iter_mut().for_each(use_local_board);
        return;
    }
    if let Some(result) = reply.get_mut("result").and_then(Value::as_object_mut) {
        if let Some(tools) = result.get_mut("tools").and_then(Value::as_array_mut) {
            tools.retain(|tool| {
                let name = tool["name"].as_str().unwrap_or_default();
                !matches!(name, "dashboard" | "explore") && !name.starts_with("app_")
            });
        }
        if let Some(resources) = result.get_mut("resources").and_then(Value::as_array_mut) {
            resources.retain(|item| item["mimeType"] != "text/html;profile=mcp-app");
        }
    }
}

async fn mcp_handler(
    State(service): State<CoreService>,
    headers: HeaderMap,
    Authenticated(member): Authenticated,
    Json(body): Json<Value>,
) -> Response {
    if let Some((prefix, suffix)) = panel_reply_parts(&body, &service.config.public_url) {
        let length = prefix.len() + suffix.len();
        let parts = [Bytes::from(prefix), Bytes::from_static(suffix)];
        let stream = stream::iter(parts.into_iter().map(Ok::<_, std::convert::Infallible>));
        let mut resp = Body::from_stream(stream).into_response();
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        resp.headers_mut()
            .insert(header::CONTENT_LENGTH, length.into());
        attach_session_header(&mut resp, &headers, &member.id);
        return resp;
    }

    match handle_rpc_value(&service, &member, body).await {
        RpcDispatchOutcome::BadRequest(err_val) => {
            (StatusCode::BAD_REQUEST, Json(err_val)).into_response()
        }
        RpcDispatchOutcome::NotificationAccepted => {
            let mut resp = StatusCode::ACCEPTED.into_response();
            attach_session_header(&mut resp, &headers, &member.id);
            resp
        }
        RpcDispatchOutcome::Response(mut val) => {
            if headers.get("x-colib-board").is_some_and(|v| v == "local") {
                use_local_board(&mut val);
            }
            let mut resp = (StatusCode::OK, Json(val)).into_response();
            attach_session_header(&mut resp, &headers, &member.id);
            resp
        }
    }
}

async fn dashboard_handler(State(service): State<CoreService>, _member: Authenticated) -> Response {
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
    _member: Authenticated,
    AxumPath(book_id): AxumPath<String>,
) -> Response {
    match service.open_pdf(&book_id).await {
        Ok(Some(file)) => {
            let Ok(metadata) = file.metadata().await else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            // Use the same open handle for the length and the transfer. The next
            // 64 KiB is read only as the client consumes the response.
            let chunks = stream::try_unfold(file, |mut file| async move {
                let mut bytes = Vec::with_capacity(64 * 1024);
                let n = file.read_buf(&mut bytes).await?;
                Ok::<_, std::io::Error>((n > 0).then_some((bytes, file)))
            });
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/pdf")
                .header(header::CONTENT_LENGTH, metadata.len())
                .header(header::CACHE_CONTROL, "private, no-store")
                .body(Body::from_stream(chunks))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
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

/// The staging file belongs to one request. Clean it on malformed fields,
/// disconnects, and cancellation. Successful PDF ingest moves it into storage.
struct StagedUpload(PathBuf);
impl Drop for StagedUpload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn submission_error(error: anyhow::Error, fallback: StatusCode) -> Response {
    if let Some(limit) = error.downcast_ref::<crate::core::service::SubmissionLimit>() {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, limit.retry_after_seconds.to_string())],
            Json(
                json!({"error":error.to_string(), "retry_after_seconds":limit.retry_after_seconds}),
            ),
        )
            .into_response();
    }
    upload_error(fallback, error)
}

fn upload_error(status: StatusCode, problem: impl ToString) -> Response {
    (status, Json(json!({"error":problem.to_string()}))).into_response()
}

/// Writes uploaded chunks straight to disk with constant memory usage, then delegates to `CoreService`.
async fn upload_handler(
    State(service): State<CoreService>,
    Authenticated(member): Authenticated,
    multipart: Multipart,
) -> Response {
    ingest(service, member, multipart, false).await
}

async fn upload_page() -> Response {
    ([(header::CACHE_CONTROL, "private, no-store"),
      (header::REFERRER_POLICY,"no-referrer"),
      (header::CONTENT_SECURITY_POLICY,"default-src 'none'; connect-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")],
     axum::response::Html(crate::adapters::ui::render_mcp_panel_html())).into_response()
}

fn pdf_member(s: &CoreService, h: &HeaderMap, page: bool) -> Result<MemberRecord, StatusCode> {
    let grant = h
        .get("x-colib-grant")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    s.db.redeem_pdf_grant(grant, page)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::UNAUTHORIZED)
}
async fn upload_grant(State(s): State<CoreService>, h: HeaderMap) -> Result<Response, StatusCode> {
    let m = pdf_member(&s, &h, true)?;
    let grants = s.db.pdf_grants(&m, false, 12).map_err(|error| {
        if error
            .downcast_ref::<crate::core::Rejection>()
            .is_some_and(|e| e.code == "rate_limited")
        {
            StatusCode::TOO_MANY_REQUESTS
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({
            "grants":grants,"member":m.id,"max_bytes":s.config.max_pdf_bytes
        })),
    )
        .into_response())
}
async fn manual_pdf(
    State(s): State<CoreService>,
    h: HeaderMap,
    body: Multipart,
) -> Result<Response, StatusCode> {
    let member = pdf_member(&s, &h, false)?;
    Ok(ingest(s, member, body, true).await)
}

async fn ingest(
    service: CoreService,
    member: MemberRecord,
    mut multipart: Multipart,
    manual: bool,
) -> Response {
    let mut title_opt = None;
    let mut kind_opt = None;
    let mut note_date = None;
    let mut revision_of = None;
    let mut transcription_confirmed = None;
    let mut upload = None;
    let tmp_dir = service.config.data_dir.join("tmp");
    if let Err(e) = tokio::fs::create_dir_all(&tmp_dir).await {
        return upload_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    loop {
        let mut field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(e) => return upload_error(e.status(), e),
        };
        let field_name = field.name().unwrap_or("").to_owned();
        if field_name == "file" {
            if upload.is_some() {
                return upload_error(StatusCode::BAD_REQUEST, "one file per request");
            }
            let name = field.file_name().unwrap_or("upload.md").to_owned();
            let path = std::path::Path::new(&name);
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_pdf = match ext.as_str() {
                "md" | "markdown" if !manual => false,
                "pdf" => true,
                _ => {
                    return upload_error(
                        StatusCode::BAD_REQUEST,
                        "only .md and .pdf files are supported",
                    )
                }
            };
            let limit = if is_pdf {
                service.config.max_pdf_bytes
            } else {
                service.config.max_md_bytes
            };
            let staged = tmp_dir.join(format!("upload-{:032x}.{ext}", rand::random::<u128>()));
            let file = match tokio::fs::File::create_new(&staged).await {
                Ok(f) => f,
                Err(e) => return upload_error(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let pending = StagedUpload(staged);
            let mut file = tokio::io::BufWriter::with_capacity(64 * 1024, file);
            let mut size = 0;
            loop {
                let chunk = match field.chunk().await {
                    Ok(Some(data)) => data,
                    Ok(None) => break,
                    Err(e) => return upload_error(e.status(), e),
                };
                size += chunk.len();
                if size > limit {
                    return upload_error(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        format!("file exceeds {limit} bytes limit"),
                    );
                }
                if let Err(e) = file.write_all(&chunk).await {
                    return upload_error(StatusCode::INTERNAL_SERVER_ERROR, e);
                }
            }
            if let Err(e) = file.flush().await {
                return upload_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            let fallback = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(name);
            upload = Some((pending, is_pdf, fallback));
        } else if matches!(
            field_name.as_str(),
            "title" | "kind" | "note_date" | "revision_of" | "transcription_confirmed"
        ) {
            let mut bytes = Vec::new();
            loop {
                let chunk = match field.chunk().await {
                    Ok(Some(data)) => data,
                    Ok(None) => break,
                    Err(e) => return upload_error(e.status(), e),
                };
                if bytes.len() + chunk.len() > 8192 {
                    return upload_error(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "catalog field exceeds 8 KiB",
                    );
                }
                bytes.extend_from_slice(&chunk);
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                return upload_error(StatusCode::BAD_REQUEST, "invalid UTF-8 metadata");
            };
            if field_name == "revision_of" {
                if revision_of.replace(text.to_owned()).is_some() {
                    return upload_error(StatusCode::BAD_REQUEST, "duplicate revision_of");
                }
                continue;
            }
            if field_name == "transcription_confirmed" {
                let Ok(value) = text.parse::<bool>() else {
                    return upload_error(
                        StatusCode::BAD_REQUEST,
                        "transcription_confirmed must be true or false",
                    );
                };
                if transcription_confirmed.replace(value).is_some() {
                    return upload_error(
                        StatusCode::BAD_REQUEST,
                        "duplicate transcription_confirmed",
                    );
                }
                continue;
            }
            if field_name == "note_date" {
                if note_date.replace(text.to_owned()).is_some() {
                    return upload_error(StatusCode::BAD_REQUEST, "duplicate note_date");
                }
                continue;
            }
            let value = text.trim();
            if !value.is_empty() {
                if field_name == "title" {
                    title_opt = Some(value.to_owned());
                } else {
                    kind_opt = Some(value.to_owned());
                }
            }
        }
    }
    let Some((pending, is_pdf, fallback)) = upload else {
        return upload_error(StatusCode::BAD_REQUEST, "missing multipart 'file' field");
    };
    let title_explicit = title_opt.is_some();
    let title = title_opt.unwrap_or(fallback);
    let tmp_file = &pending.0;
    if !is_pdf {
        let content = match tokio::fs::read_to_string(tmp_file).await {
            Ok(s) => s,
            Err(e) => {
                return upload_error(
                    StatusCode::BAD_REQUEST,
                    format!("invalid UTF-8 markdown: {e}"),
                )
            }
        };
        let kind = kind_opt.unwrap_or_default();
        let raw = CommitRawInput {
            title,
            content,
            kind,
            note_date,
            revision_of,
            transcription_confirmed,
        };
        // Keep the upload rate-limit response, but only spend a slot on
        // confirmation (under the write lock, with a fresh quota check).
        match service
            .db
            .write_window(&member.id, service.config.member_hourly_limit)
            .map(|quota| quota.retry_after())
        {
            Ok(None) => {}
            Ok(Some(retry_after_seconds)) => {
                return submission_error(
                    crate::core::service::SubmissionLimit {
                        retry_after_seconds,
                    }
                    .into(),
                    StatusCode::TOO_MANY_REQUESTS,
                )
            }
            Err(e) => return submission_error(e, StatusCode::INTERNAL_SERVER_ERROR),
        }
        // The upload scripts have no way to review Wiki changes. Stage
        // Markdown privately, then use the same notebook as the MCP app.
        match service
            .notebook(
                &member,
                json!({"action":"prepare", "operation":"publish",
                "request":{"raw":raw}}),
                false,
            )
            .await
        {
            Ok(res) => (
                StatusCode::ACCEPTED,
                Json(json!({
                    "status":"pending", "kind":"markdown", "draft_id":res["draft_id"],
                    "note_date":res["impact"]["note_date"], "member_id":member.id,
                    "next":res["next"]
                })),
            )
                .into_response(),
            Err(e) => submission_error(e, StatusCode::BAD_REQUEST),
        }
    } else {
        if note_date.is_some() || revision_of.is_some() || transcription_confirmed.is_some() {
            return upload_error(
                StatusCode::BAD_REQUEST,
                "note_date, revision_of and transcription_confirmed apply to Markdown only",
            );
        }
        if manual
            && (title.chars().count() > 120
                || kind_opt
                    .as_deref()
                    .is_some_and(|k| !matches!(k, "book" | "lecture" | "paper" | "other")))
        {
            return upload_error(StatusCode::BAD_REQUEST, "请核对标题和类别");
        }
        match service
            .ingest_pdf(&member, tmp_file, title, title_explicit, kind_opt, !manual)
            .await
        {
            Ok(res) => (
                StatusCode::CREATED,
                Json(json!({
                    "status": "cataloged",
                    "mode": "pdf_netdisk",
                    "book_slug": res.book_slug,
                    "title": res.title,
                    "page_count": res.page_count,
                    "chapters": res.chapters,
                    "download_url": service.book_download_url(&res.book_slug),
                    "commit_hash": res.commit_hash,
                    "member_id": res.member_id
                })),
            )
                .into_response(),
            Err(e) => {
                let msg = e.to_string();
                let status = if msg.starts_with("duplicate_book:") {
                    StatusCode::CONFLICT
                } else if msg.contains("invalid PDF") {
                    StatusCode::BAD_REQUEST
                } else {
                    StatusCode::INTERNAL_SERVER_ERROR
                };
                submission_error(e, status)
            }
        }
    }
}
