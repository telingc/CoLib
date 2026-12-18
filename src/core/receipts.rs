//! Retry-safe archive decisions under the same lock as the eventual write.
use super::{
    service::{CommitRawInput, CoreService},
    vault::{content_sha256, render_raw_markdown, safe_vault_path, slugify},
};
use anyhow::{ensure, Result};
use chrono::NaiveDate;
use std::{fs, path::PathBuf};

pub(super) struct RawArchive {
    pub path: String,
    pub full: PathBuf,
    pub text: String,
    pub day: String,
    pub fingerprint: String,
    pub previous: Option<String>,
    pub reused: bool,
    pub revision: Option<super::revisions::RawRevision>,
}

impl CoreService {
    pub(super) fn plan_raw(
        &self,
        member: &str,
        raw: &CommitRawInput,
        today: NaiveDate,
    ) -> Result<RawArchive> {
        let note_date = match raw.note_date.as_deref() {
            None => today.to_string(),
            Some(value) => {
                // Chrono also parses unpadded dates. Only a canonical calendar
                // day is safe as both a path component and a lexical sort key.
                ensure!(
                    value.len() == 10
                        && !value.starts_with("0000")
                        && NaiveDate::parse_from_str(value, "%Y-%m-%d")
                            .is_ok_and(|d| d <= today && d.to_string() == value),
                    super::reject(
                        "invalid_note_date",
                        format!("raw.note_date 须为有效的 YYYY-MM-DD，且不晚于 UTC 今天 {today}")
                    )
                );
                value.to_owned()
            }
        };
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
        if let Some(parent) = raw.revision_of.as_deref() {
            return self.plan_revision(member, raw, parent, today);
        }
        let kind = match raw.kind.trim() {
            "" => "note",
            s => s,
        };
        super::revisions::validate_transcription(raw, kind)?;
        let fingerprint = content_sha256(&serde_json::to_string(&(title, kind, &raw.content))?);
        let render = |date: &str| render_raw_markdown(title, member, kind, date, &raw.content);
        let root = &self.config.vault_dir;
        // No source text is indexed. A prior receipt must still agree with
        // both the actor and the bytes in the vault after a possible revert.
        if let Some((path, day, previous)) = self.db.raw_receipt(member, &fingerprint)? {
            let full = safe_vault_path(root, &path)?;
            let text = render(&day);
            ensure!(
                !self.db.is_withdrawn(&path)?,
                super::reject(
                    "note_withdrawn",
                    "这份原稿已撤回。如需重新分享，请在「我的笔记」中恢复发布。"
                )
            );
            if path.starts_with(&format!("raw/{member}/"))
                && fs::read_to_string(&full).is_ok_and(|s| s == text)
            {
                // Preserve pre-note_date fingerprints and cross-day retries.
                // An explicit, conflicting day must never silently succeed.
                ensure!(
                    raw.note_date.is_none() || note_date == day,
                    super::reject(
                        "note_date_conflict",
                        format!("相同原稿已归档于 {day}（{path}），请核对日期。原稿不可改写。")
                    )
                );
                return Ok(RawArchive {
                    revision: None,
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
        let stem = format!(
            "raw/{member}/{}/{note_date}-{}",
            &note_date[..4],
            slugify(title)
        );
        let text = render(&note_date);
        let mut path = format!("{stem}.md");
        let mut suffix = 2;
        loop {
            let full = safe_vault_path(root, &path)?;
            let reused = full.exists();
            if (!reused && !self.db.is_withdrawn(&path)?)
                || (reused && fs::read_to_string(&full)? == text)
            {
                return Ok(RawArchive {
                    revision: None,
                    path,
                    full,
                    text,
                    day: note_date,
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
