//! Shared installer. Build from embedded, enumerated inputs only. In particular
//! a previous export-client directory may contain four different private files.
use super::client_pack::{adaptive_logo, antigravity_manifest, skill_files};
use crate::prompts::PromptStore;
use anyhow::{bail, Result};
use regex::Regex;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipWriter};

const VERSION: &str = crate::CLIENT_VERSION;

fn setup_files(base_url: &str, prompts: &PromptStore) -> Result<BTreeMap<&'static str, String>> {
    let url = crate::core::config::setup_url(base_url)?;
    let files = skill_files("{{member_id}}", prompts);
    let bundle = serde_json::to_string_pretty(&json!({
        "format": 1,
        "version": VERSION,
        "url": url,
        "skill": files,
        "logo": adaptive_logo(),
        "antigravity": antigravity_manifest(),
        "catalog": {
            "name": "colib-team",
            "interface": {"displayName": "CoLib 共学小组"},
            "plugins": [{
                "name": "colib",
                "source": {"source":"local", "path":"./plugins/colib"},
                "policy": {"installation":"AVAILABLE", "authentication":"ON_INSTALL"},
                "category": "Productivity"
            }]
        },
        // The member's endpoint lives in user config, never in a cached plugin.
        "codex": {
            "$schema": "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
            "name": "colib",
            "version": VERSION,
            "description": "小组共学笔记、Wiki 图谱、教材与协作悬赏",
            "extensions": {
                "com.openai": {
                    "interface": {
                        "displayName": "CoLib", "category":"Productivity",
                        "shortDescription": "在 Codex 中打开共学看板和阅读器",
                        "developerName": "CoLib",
                        "capabilities": ["Read", "Write"],
                        "brandColor":"#136e61",
                        "logo":"./skills/colib-librarian/assets/colib.svg",
                        "logoDark":"./skills/colib-librarian/assets/colib-dark.svg",
                        "composerIcon":"./skills/colib-librarian/assets/tool-light.svg",
                        "composerIconDark":"./skills/colib-librarian/assets/tool-dark.svg",
                        "defaultPrompt":[
                            "在标签页打开 CoLib 看板", "初始化 CoLib", "帮我查看 CoLib 未读通知"
                        ]
                    }
                }
            }
        }
    }))?;
    if Regex::new(r"(?i)\bcl[bjdp]_[a-z0-9_-]{1,32}_[a-f0-9]{40,48}\b")?.is_match(&bundle) {
        bail!("a prompt override contains a member token, remove it before packaging");
    }
    let digest = hex::encode(Sha256::digest(bundle.as_bytes()));
    let windows = include_str!("../client/install.ps1").replace("__BUNDLE_HASH__", &digest);
    Ok(BTreeMap::from([
        ("client.json", bundle),
        // BOM is required for non-ASCII text in Windows PowerShell 5.
        ("install.ps1", format!("\u{feff}{windows}")),
        (
            "Install-CoLib.cmd",
            include_str!("../client/Install-CoLib.cmd")
                .replace("\r\n", "\n")
                .replace('\n', "\r\n"),
        ),
        (
            "install.sh",
            include_str!("../client/install.sh").replace("\r\n", "\n"),
        ),
        (
            "install.py",
            include_str!("../client/install.py").replace("__BUNDLE_HASH__", &digest),
        ),
        (
            "START-HERE.md",
            include_str!("../client/START-HERE.md").into(),
        ),
    ]))
}

pub(super) fn write_setup(out: &Path, url: &str, prompts: &PromptStore) -> Result<()> {
    for (name, contents) in setup_files(url, prompts)? {
        fs::write(out.join(name), contents)?;
    }
    Ok(())
}

pub(super) struct ClientKit(BTreeMap<&'static str, String>);

impl ClientKit {
    /// Public HTTP downloads use only the allowlisted, embedded files. Never
    /// expose runtime prompt overrides, data-dir files or a previous export.
    pub(super) fn embedded(url: &str) -> Result<Self> {
        Ok(Self(setup_files(url, &PromptStore::embedded())?))
    }

    pub(super) fn zip(&self, invite: Option<&str>) -> Result<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (&name, content) in &self.0 {
            let mode = if name == "install.sh" { 0o755 } else { 0o644 };
            zip.start_file(name, SimpleFileOptions::default().unix_permissions(mode))?;
            zip.write_all(content.as_bytes())?;
        }
        if let Some(code) = invite {
            zip.start_file(
                "invitation.txt",
                SimpleFileOptions::default().unix_permissions(0o600),
            )?;
            zip.write_all(code.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    }
}

pub fn export_kit(out: &Path, url: &str, prompts: &PromptStore) -> Result<()> {
    if !out
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        bail!("provide a .zip output path");
    }
    let bytes = ClientKit(setup_files(url, prompts)?).zip(None)?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(out, bytes)?;
    Ok(())
}
