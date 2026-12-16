//! Invite-only onboarding. A link preview or ZIP download must never activate
//! an account. Only the local installer can commit its new credential digest.
use super::client_kit::ClientKit;
use crate::core::{auth, service::CoreService};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::Arc;

struct Downloads {
    kit: ClientKit,
    public: Bytes,
    etag: String,
}
impl Downloads {
    fn new(url: &str) -> anyhow::Result<Self> {
        let kit = ClientKit::embedded(url)?;
        let public = Bytes::from(kit.zip(None)?);
        let etag = format!("\"{}\"", hex::encode(Sha256::digest(&public)));
        Ok(Self { kit, public, etag })
    }
}

pub(super) fn routes(url: &str) -> Router<CoreService> {
    let downloads = match Downloads::new(url) {
        Ok(downloads) => Arc::new(downloads),
        Err(err) => {
            tracing::warn!(%err,"installer disabled");
            return Router::new().route(
                "/join",
                get(|| async {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        "请管理员检查 COLIB_PUBLIC_URL 或安装包配置。",
                    )
                }),
            );
        }
    };
    Router::new()
        .route("/join", get(landing))
        .route("/install/CoLib.zip", get(shared_kit).post(personal_kit))
        .route("/api/join", post(join))
        .layer(DefaultBodyLimit::max(1024))
        .layer(Extension(downloads))
}

async fn landing() -> impl IntoResponse {
    ([
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'"),
        (header::REFERRER_POLICY,"no-referrer"),
        (header::CACHE_CONTROL,"no-store"),
        (header::X_CONTENT_TYPE_OPTIONS,"nosniff"),
    ],Html(include_str!("../../web/dist/join.html")))
}

fn attachment(body: Bytes, private: bool) -> Response {
    let disposition = if private {
        "attachment; filename=\"CoLib-invite.zip\""
    } else {
        "attachment; filename=\"CoLib.zip\""
    };
    (
        [
            (header::CONTENT_TYPE, "application/zip"),
            (header::CONTENT_DISPOSITION, disposition),
            (
                header::CACHE_CONTROL,
                if private {
                    "private, no-store"
                } else {
                    "public, no-cache"
                },
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

async fn shared_kit(
    Extension(downloads): Extension<Arc<Downloads>>,
    headers: HeaderMap,
) -> Response {
    let mut response = if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|h| h == downloads.etag.as_str())
    {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        attachment(downloads.public.clone(), false)
    };
    response
        .headers_mut()
        .insert(header::ETAG, downloads.etag.parse().unwrap());
    response
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    invite: String,
    token_hash: Option<String>,
}

fn unavailable() -> Response {
    private_json(
        StatusCode::GONE,
        json!({"error":"邀请已过期、失效或已使用，请联系管理员。"}),
    )
}

fn private_json(status: StatusCode, value: serde_json::Value) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(value),
    )
        .into_response()
}

fn problem() -> Response {
    private_json(
        StatusCode::INTERNAL_SERVER_ERROR,
        json!({"error":"接入服务暂时不可用，请稍后重试。"}),
    )
}

async fn personal_kit(
    State(service): State<CoreService>,
    Extension(downloads): Extension<Arc<Downloads>>,
    Json(req): Json<Request>,
) -> Response {
    match auth::invited_member(&service.db, &req.invite) {
        Ok(Some(_)) => match downloads.kit.zip(Some(&req.invite)) {
            Ok(bytes) => attachment(Bytes::from(bytes), true),
            Err(_) => problem(),
        },
        Ok(None) => unavailable(),
        Err(_) => problem(),
    }
}

async fn join(State(service): State<CoreService>, Json(req): Json<Request>) -> Response {
    let result = match req.token_hash.as_deref() {
        None => auth::invited_member(&service.db, &req.invite),
        Some(hash) => auth::redeem_invitation(&service.db, &req.invite, hash),
    };
    match result {
        Ok(Some(id)) => private_json(
            StatusCode::OK,
            json!({"member_id":id,"activated":req.token_hash.is_some()}),
        ),
        Ok(None) => unavailable(),
        Err(_) => problem(),
    }
}
