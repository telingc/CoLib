use crate::core::db::{Db, MemberRecord};
use anyhow::{bail, ensure, Result};
use chrono::Utc;
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Curated palette pairs (light_hex, dark_hex) cycling automatically for any N members.
pub const DEFAULT_COLOR_PALETTE: &[(&str, &str)] = &[
    ("#16a34a", "#4ade80"), // Emerald Green (Conway)
    ("#2563eb", "#60a5fa"), // Cobalt Blue (Xavier)
    ("#ea580c", "#fb923c"), // Warm Orange (Yukawa)
    ("#7c3aed", "#a78bfa"), // Violet (Zermelo)
    ("#bf3989", "#f778ba"), // Rose Magenta
    ("#007d79", "#08bdba"), // Teal
    ("#b54708", "#f79009"), // Amber
    ("#cf222e", "#ff7b72"), // Crimson
];

pub fn validate_member_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 32 {
        bail!("member id must be 1..32 characters");
    }
    let valid = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid {
        bail!("member id '{id}' must contain only lowercase ASCII letters, digits, '-' or '_'");
    }
    Ok(())
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_token(member_id: &str) -> String {
    let mut bytes = [0u8; 20];
    rand::thread_rng().fill_bytes(&mut bytes);
    format!("clb_{}_{}", member_id, hex::encode(bytes))
}

fn member_record(
    id: String,
    display_name: String,
    token_hash: String,
    index: usize,
) -> MemberRecord {
    let (light, dark) = DEFAULT_COLOR_PALETTE[index % DEFAULT_COLOR_PALETTE.len()];
    MemberRecord {
        id,
        display_name,
        token_hash,
        role: "member".into(),
        light_color: light.into(),
        dark_color: dark.into(),
        revoked: false,
        created_at: Utc::now().to_rfc3339(),
        client_version: None,
    }
}

pub fn create_member(
    db: &Db,
    id: &str,
    display_name: &str,
    is_admin: bool,
    custom_light_color: Option<&str>,
) -> Result<(MemberRecord, String)> {
    validate_member_id(id)?;
    let raw_token = generate_token(id);
    let mut record = member_record(
        id.into(),
        display_name.into(),
        hash_token(&raw_token),
        db.list_members()?.len(),
    );
    if is_admin {
        record.role = "admin".into();
    }
    if let Some(color) = custom_light_color {
        record.light_color = color.into();
        record.dark_color = color.into();
    }
    db.insert_member(&record)?;
    Ok((record, raw_token))
}

pub fn invite_member(db: &Db, public_url: &str, id: &str, name: Option<&str>) -> Result<String> {
    issue_link(db, public_url, id, name, "join")
}

pub fn reinvite_member(db: &Db, public_url: &str, id: &str, restore: bool) -> Result<String> {
    issue_link(
        db,
        public_url,
        id,
        None,
        if restore { "restore" } else { "replace" },
    )
}

fn issue_link(
    db: &Db,
    public_url: &str,
    id: &str,
    name: Option<&str>,
    kind: &str,
) -> Result<String> {
    validate_member_id(id)?;
    let name = name.map(str::trim).filter(|v| !v.is_empty()).unwrap_or(id);
    ensure!(
        name.chars().count() <= 64 && !name.chars().any(char::is_control),
        "显示名须为不超过 64 个字符的单行文本。"
    );
    let base = crate::core::config::setup_url(public_url)?;
    let mut bytes = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let invite = format!("clj_{id}_{}", hex::encode(bytes));
    db.issue_invitation(
        id,
        name,
        &hash_token(&invite),
        Utc::now().timestamp() + 86400,
        kind,
    )?;
    // The browser requests only /join. Keep the code out of query strings,
    // server access logs, referrers and the unpersonalised installer.
    Ok(format!("{base}/join#{invite}"))
}

pub fn invited_member(db: &Db, invite: &str) -> Result<Option<String>> {
    if let Some((id, challenge)) = linked_grant(invite) {
        return Ok(db
            .approved_device(&challenge)?
            .filter(|actual| actual == id));
    }
    let Some(hash) = grant_hash(db, invite)? else {
        return Ok(None);
    };
    db.pending_invitation(&hash)
}

fn linked_grant(invite: &str) -> Option<(&str, String)> {
    let (id, proof) = invite.strip_prefix("cld_")?.rsplit_once('_')?;
    (proof.len() == 48
        && proof.bytes().all(|c| c.is_ascii_hexdigit())
        && validate_member_id(id).is_ok())
    .then(|| (id, hash_token(&format!("device:{proof}"))))
}

fn grant_hash(db: &Db, invite: &str) -> Result<Option<String>> {
    if invite.len() > 85 {
        return Ok(None);
    }
    if invite.starts_with("clj_") {
        return Ok(Some(hash_token(invite)));
    }
    let Some((id, proof)) = invite.strip_prefix("clp_").and_then(|s| s.rsplit_once('_')) else {
        return Ok(None);
    };
    if proof.len() != 48 || !proof.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    Ok(db
        .grant_info(&hash_token(proof), "device")?
        .filter(|g| g.0 == id)
        .map(|g| g.2))
}

pub fn redeem_invitation(db: &Db, invite: &str, token_hash: &str) -> Result<Option<String>> {
    if token_hash.len() != 64 || !token_hash.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Ok(None);
    }
    if let Some((id, challenge)) = linked_grant(invite) {
        return db.activate_device(&challenge, id, &token_hash.to_ascii_lowercase());
    }
    let Some(hash) = grant_hash(db, invite)? else {
        return Ok(None);
    };
    db.redeem_invitation(&hash, |id, name, index| {
        // Admin rights, name, ID and colours are never client supplied.
        member_record(id, name, token_hash.to_ascii_lowercase(), index)
    })
}

pub fn authenticate_bearer(db: &Db, auth_header: Option<&str>) -> Result<Option<MemberRecord>> {
    let Some(header) = auth_header else {
        return Ok(None);
    };
    let token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(token) = token else {
        return Ok(None);
    };

    // The ID in an issued token is just an indexed lookup hint. The
    // constant-time comparison still covers the entire secret and its ID.
    let Some((id, secret)) = token.strip_prefix("clb_").and_then(|t| t.rsplit_once('_')) else {
        return Ok(None);
    };
    if secret.len() != 40 || id.len() > 32 {
        return Ok(None);
    }
    db.device_member(id, &hash_token(token))
}
