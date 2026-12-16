//! Retry-safe archive decisions under the same lock as the eventual write.
use super::{
    service::{CommitRawInput, CoreService},
    vault::{content_sha256, render_raw_markdown, safe_vault_path, slugify},
};
use anyhow::{ensure, Result};
use std::{fs, path::PathBuf};

pub(super) struct RawArchive {
    pub path: String,
    pub full: PathBuf,
    pub text: String,
    pub day: String,
    pub fingerprint: String,
    pub previous: Option<String>,
    pub reused: bool,
}

impl CoreService {
    pub(super) fn plan_raw(
        &self,
        member: &str,
        raw: &CommitRawInput,
        today: &str,
    ) -> Result<RawArchive> {
        let title = raw.title.trim();
        ensure!(
            !title.is_empty() && !title.contains(['\r', '\n']),
            "raw.title must be a non-empty single line"
        );
        ensure!(
            !raw.content.trim().is_empty(),
            "raw.content must not be empty"
        );
        ensure!(
            raw.content.len() <= self.config.max_md_bytes,
            "raw.content exceeds {} bytes limit",
            self.config.max_md_bytes
        );
        let kind = match raw.kind.trim() {
            "" => "note",
            s => s,
        };
        let fingerprint = content_sha256(&serde_json::to_string(&(title, kind, &raw.content))?);
        let render = |date: &str| render_raw_markdown(title, member, kind, date, &raw.content);
        let root = &self.config.vault_dir;
        // No source text is indexed. A prior receipt must still agree with
        // both the actor and the bytes in the vault after a possible revert.
        if let Some((path, day, previous)) = self.db.raw_receipt(member, &fingerprint)? {
            let full = safe_vault_path(root, &path)?;
            let text = render(&day);
            if path.starts_with(&format!("raw/{member}/"))
                && fs::read_to_string(&full).is_ok_and(|s| s == text)
            {
                return Ok(RawArchive {
                    path,
                    full,
                    text,
                    day,
                    fingerprint,
                    previous,
                    reused: true,
                });
            }
        }
        let stem = format!("raw/{member}/{}/{today}-{}", &today[..4], slugify(title));
        let text = render(today);
        let mut path = format!("{stem}.md");
        let mut suffix = 2;
        loop {
            let full = safe_vault_path(root, &path)?;
            let reused = full.exists();
            if !reused || fs::read_to_string(&full)? == text {
                return Ok(RawArchive {
                    path,
                    full,
                    text,
                    day: today.into(),
                    fingerprint,
                    previous: None,
                    reused,
                });
            }
            path = format!("{stem}-{suffix}.md");
            suffix += 1;
        }
    }
}
