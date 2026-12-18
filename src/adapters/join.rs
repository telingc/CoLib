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
use std::path::Path;
use std::sync::Arc;

// Windows releases are produced offline. Only these three public files can
// ever be served. The signing key never reaches this host.
struct Release {
    setup: Bytes,
    client: Bytes,
    manifest: Bytes,
}

impl Release {
    fn load(root: &Path, url: &str) -> anyhow::Result<Option<Self>> {
        let dir = root.join("client-release");
        if !dir.exists() {
            return Ok(None);
        }
        let manifest = Bytes::from(std::fs::read(dir.join("release.json"))?);
        let details: serde_json::Value = serde_json::from_slice(&manifest)?;
        let setup = Bytes::from(std::fs::read(dir.join("CoLib-Setup.exe"))?);
        let client = Bytes::from(std::fs::read(dir.join("client.zip"))?);
        anyhow::ensure!(
            details["url"] == url.trim_end_matches('/')
                && details["signature"].is_string()
                && details["version"] == crate::CLIENT_VERSION
                && details["setup_sha256"] == hex::encode(Sha256::digest(&setup))
                && details["sha256"] == hex::encode(Sha256::digest(&client)),
            "Windows release mismatch"
        );
        Ok(Some(Self {
            setup,
            client,
            manifest,
        }))
    }
}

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

pub(super) fn routes(url: &str, root: &Path) -> Router<CoreService> {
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
    let mut router = Router::new();
    let mut page = include_str!("../../web/dist/join.html").to_owned();
    match Release::load(root, url) {
        Ok(Some(release)) => {
            // The native Mac app verifies updates against the same manifest and client.zip.
            let mac_dir = root.join("mac-release");
            if mac_dir.is_dir() {
                match load_macos(&mac_dir, url) {
                    Ok((package, digest)) => {
                        page =
                            page.replacen("<html ", &format!("<html data-macos=\"{digest}\" "), 1);
                        router = router.route(
                            "/install/CoLib-Setup.pkg",
                            get(move || async move {
                                (
                                    [
                                        (header::CONTENT_TYPE, "application/octet-stream"),
                                        (
                                            header::CONTENT_DISPOSITION,
                                            "attachment; filename=\"CoLib-Setup.pkg\"",
                                        ),
                                        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                                        (header::CACHE_CONTROL, "no-cache"),
                                    ],
                                    package,
                                )
                            }),
                        );
                    }
                    Err(e) => tracing::warn!(%e,"macOS release unavailable, keeping ZIP fallback"),
                }
            }
            page = page.replacen("<html ", "<html data-windows=\"1\" ", 1);
            router = router
                .route(
                    "/install/CoLib-Setup.exe",
                    get(move || async move {
                        (
                            [
                                (header::CONTENT_TYPE, "application/octet-stream"),
                                (
                                    header::CONTENT_DISPOSITION,
                                    "attachment; filename=\"CoLib-Setup.exe\"",
                                ),
                                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                                (header::CACHE_CONTROL, "no-cache"),
                            ],
                            release.setup,
                        )
                    }),
                )
                .route(
                    "/install/release.json",
                    get(move || async move {
                        (
                            [
                                (header::CONTENT_TYPE, "application/json"),
                                (header::CACHE_CONTROL, "no-store"),
                            ],
                            release.manifest,
                        )
                    }),
                )
                .route(
                    "/install/client.zip",
                    get(move || async move { attachment(release.client, false) }),
                );
        }
        Err(err) => tracing::warn!(%err,"Windows release unavailable, keeping ZIP fallback"),
        _ => (),
    }
    let page = Bytes::from(page);
    router
        .route("/join", get(move || landing(page)))
        .route("/install/CoLib.zip", get(shared_kit).post(personal_kit))
        .route("/api/join", post(join))
        .route("/api/pair", post(pair))
        .layer(DefaultBodyLimit::max(1024))
        .layer(Extension(downloads))
}

fn load_macos(dir: &Path, url: &str) -> anyhow::Result<(Bytes, String)> {
    let details: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("mac.json"))?)?;
    let bytes = Bytes::from(std::fs::read(dir.join("CoLib-Setup.pkg"))?);
    let digest = hex::encode(Sha256::digest(&bytes));
    anyhow::ensure!(
        details["url"] == url.trim_end_matches('/')
            && details["version"] == crate::CLIENT_VERSION
            && details["arch"] == "arm64"
            && details["sha256"] == digest
            && bytes.starts_with(b"xar!"),
        "Mac package does not match release"
    );
    Ok((bytes, digest))
}

async fn landing(page: Bytes) -> impl IntoResponse {
    ([
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'"),
        (header::REFERRER_POLICY,"no-referrer"),
        (header::CACHE_CONTROL,"no-store"),
        (header::X_CONTENT_TYPE_OPTIONS,"nosniff"),
    ],Html(page))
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
    if !req.invite.starts_with("clj_") {
        return unavailable();
    }
    match auth::invited_member(&service.db, &req.invite) {
        Ok(Some(_)) => match downloads.kit.zip(Some(&req.invite)) {
            Ok(bytes) => attachment(Bytes::from(bytes), true),
            Err(_) => problem(),
        },
        Ok(None) => unavailable(),
        Err(_) => problem(),
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum PairRequest {
    RegisterDevice {
        challenge: String,
        platform: String,
    },
    CheckDevice {
        proof: String,
    },
    Remember {
        invite: String,
    },
    Inspect,
    Approve {
        challenge: String,
        member_id: String,
    },
    Claim {
        proof: String,
    },
}

async fn pair(
    State(service): State<CoreService>,
    headers: HeaderMap,
    Json(req): Json<PairRequest>,
) -> Response {
    // JSON only, no CORS, no invite, secret or cookie in a URL or redirect.
    let Ok(base) = crate::core::config::setup_url(&service.config.public_url) else {
        return problem();
    };
    if let Some(origin) = headers.get(header::ORIGIN) {
        if origin
            .to_str()
            .ok()
            .is_none_or(|o| o != base && !base.strip_prefix(o).is_some_and(|v| v.starts_with('/')))
        {
            return private_json(StatusCode::FORBIDDEN, json!({"error":"请从本组站点接入。"}));
        }
    }
    let name = format!("colib_setup_{}", &auth::hash_token(base)[..12]);
    let cookie = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';').find_map(|p| {
                p.trim()
                    .split_once('=')
                    .filter(|(k, _)| k == &name)
                    .map(|(_, v)| v)
            })
        });
    let browser = auth::hash_token(cookie.unwrap_or(""));
    let db = &service.db;
    let valid = |s: &str, size| s.len() == size && s.bytes().all(|b| b.is_ascii_hexdigit());
    let ok = |data| private_json(StatusCode::OK, data);
    match req {
        PairRequest::RegisterDevice {
            challenge,
            platform,
        } => {
            if !valid(&challenge, 64) || !matches!(platform.as_str(), "macOS" | "Windows" | "Linux")
            {
                return private_json(StatusCode::BAD_REQUEST, json!({"error":"配对请求无效。"}));
            }
            match db.begin_device_request(&challenge.to_ascii_lowercase(), &platform) {
                Ok(Some(code)) => ok(json!({"code":code,"expires_in":300})),
                Ok(None) => private_json(
                    StatusCode::TOO_MANY_REQUESTS,
                    json!({"error":"请稍后重新生成配对码。"}),
                ),
                Err(_) => problem(),
            }
        }
        PairRequest::CheckDevice { proof } => {
            if !valid(&proof, 48) {
                return unavailable();
            }
            match db.approved_device(&auth::hash_token(&format!("device:{proof}"))) {
                Ok(Some(id)) => ok(json!({"member_id":id,"kind":"device"})),
                Ok(None) => private_json(StatusCode::ACCEPTED, json!({"pending":true})),
                Err(_) => problem(),
            }
        }
        PairRequest::Remember { invite } => {
            if !invite.starts_with("clj_") {
                return unavailable();
            }
            let secret = hex::encode(rand::random::<[u8; 24]>());
            match db.remember_browser(&auth::hash_token(&invite), &auth::hash_token(&secret)) {
                Ok(true) => {
                    let secure = if base.starts_with("https:") {
                        "; Secure"
                    } else {
                        ""
                    };
                    let mut resp = ok(json!({"ready":true}));
                    resp.headers_mut().insert(header::SET_COOKIE,format!("{name}={secret}; Path=/; HttpOnly; SameSite=Strict; Max-Age=900{secure}").parse().unwrap());
                    resp
                }
                Ok(false) => unavailable(),
                Err(_) => problem(),
            }
        }
        PairRequest::Inspect => match db.grant_info(&browser, "browser") {
            Ok(Some((id, kind, _))) => ok(json!({"member_id":id,"kind":kind})),
            Ok(None) => unavailable(),
            Err(_) => problem(),
        },
        PairRequest::Approve {
            challenge,
            member_id,
        } => {
            if !valid(&challenge, 64) {
                return unavailable();
            }
            match db.approve_device(&browser, &challenge, &member_id) {
                Ok(true) => ok(json!({"approved":true})),
                Ok(false) => unavailable(),
                Err(_) => problem(),
            }
        }
        PairRequest::Claim { proof } => {
            if !valid(&proof, 48) {
                return unavailable();
            }
            match db.grant_info(&auth::hash_token(&proof), "device") {
                Ok(Some((id, kind, _))) => ok(json!({"member_id":id,"kind":kind})),
                Ok(None) => private_json(StatusCode::ACCEPTED, json!({"pending":true})),
                Err(_) => problem(),
            }
        }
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
