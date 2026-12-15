use crate::core::db::{Db, MemberRecord};
use anyhow::{bail, Result};
use chrono::Utc;
use rand::RngCore;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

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

pub fn create_or_rotate_member(
    db: &Db,
    id: &str,
    display_name: &str,
    is_admin: bool,
    custom_light_color: Option<&str>,
) -> Result<(MemberRecord, String)> {
    validate_member_id(id)?;
    let existing = db.list_members()?;
    let idx = existing
        .iter()
        .position(|m| m.id == id)
        .unwrap_or(existing.len());
    let (default_light, default_dark) = DEFAULT_COLOR_PALETTE[idx % DEFAULT_COLOR_PALETTE.len()];

    let light_color = custom_light_color.unwrap_or(default_light).to_string();
    let dark_color = if custom_light_color.is_some() {
        light_color.clone()
    } else {
        default_dark.to_string()
    };

    let raw_token = generate_token(id);
    let record = MemberRecord {
        id: id.to_string(),
        display_name: display_name.to_string(),
        role: if is_admin { "admin" } else { "member" }.to_string(),
        light_color,
        dark_color,
        token_hash: hash_token(&raw_token),
        revoked: false,
        created_at: Utc::now().to_rfc3339(),
    };
    db.upsert_member(&record)?;
    Ok((record, raw_token))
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

    let candidate_hash = hash_token(token);
    let candidate_bytes = candidate_hash.as_bytes();
    let members = db.list_members()?;
    for member in members {
        if member.revoked {
            continue;
        }
        let target_bytes = member.token_hash.as_bytes();
        if candidate_bytes.len() == target_bytes.len()
            && bool::from(candidate_bytes.ct_eq(target_bytes))
        {
            return Ok(Some(member));
        }
    }
    Ok(None)
}
