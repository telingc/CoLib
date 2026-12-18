//! Immutable note revisions. A known parent has exactly one possible successor.
//! Derive its name from the first file, without indexing any original text.
use super::{
    receipts::RawArchive,
    reject,
    service::{CommitRawInput, CoreService},
    vault::{
        content_sha256, parse_raw_markdown, read_raw_source_meta, render_raw_with_revision,
        safe_vault_path, RawSourceMeta,
    },
};
use anyhow::{ensure, Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawRevision {
    pub root: String,
    pub previous: String,
    pub number: u32,
    pub revised_on: String,
}

pub(super) fn numbered(root: &str, number: u32) -> String {
    if number == 1 {
        root.to_owned()
    } else {
        format!("{}--v{number}.md", root.trim_end_matches(".md"))
    }
}

pub(super) fn study_day<'a>(path: &'a str, member: &str) -> Result<&'a str> {
    let invalid = || {
        reject(
            "invalid_revision",
            "请用本人已发布原稿的完整 raw 路径作为 revision_of",
        )
    };
    let mut parts = path.split('/');
    ensure!(
        parts.next() == Some("raw") && parts.next() == Some(member),
        reject("permission_denied", "只能修订自己发布的原稿")
    );
    let year = parts.next().ok_or_else(invalid)?;
    let file = parts
        .next()
        .and_then(|s| s.strip_suffix(".md"))
        .ok_or_else(invalid)?;
    let date = file.get(..10).ok_or_else(invalid)?;
    ensure!(
        parts.next().is_none()
            && year.len() == 4
            && date.starts_with(year)
            && !file.contains(['\\', ':', '\n', '\r', '\0'])
            && file.len() > 11
            && file.as_bytes()[10] == b'-'
            && NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok_and(|day| day.to_string() == date),
        invalid()
    );
    Ok(date)
}

impl RawRevision {
    pub(super) fn check(&self, path: &str, member: &str, day: &str) -> Result<()> {
        ensure!(
            self.number >= 2
                && study_day(&self.root, member)? == day
                && numbered(&self.root, self.number) == path
                && numbered(&self.root, self.number - 1) == self.previous,
            reject("invalid_revision", "原稿版本链与存档路径不符，请核对前一版")
        );
        Ok(())
    }
}

/// Only names with the reserved suffix need a header check during a full
/// activity rebuild. A legacy filename alone never hides a contribution.
pub(super) fn is_revision(vault: &Path, path: &str) -> bool {
    if !path.contains("--v") {
        return false;
    }
    let Some(member) = path.split('/').nth(1) else {
        return false;
    };
    let Ok(day) = study_day(path, member) else {
        return false;
    };
    super::vault::read_raw_source_meta(vault, path, None, "")
        .revision
        .is_some_and(|v| v.check(path, member, day).is_ok())
}

pub(super) fn latest_path(
    vault: &Path,
    path: &str,
    revision: Option<&RawRevision>,
) -> Option<String> {
    let member = path.split('/').nth(1)?;
    let day = study_day(path, member).ok()?;
    let (root, mut number) = if let Some(r) = revision {
        r.check(path, member, day).ok()?;
        (r.root.as_str(), r.number)
    } else {
        (path, 1)
    };
    let mut latest = None;
    while let Some(next) = number.checked_add(1) {
        let candidate = numbered(root, next);
        if !safe_vault_path(vault, &candidate).is_ok_and(|p| p.is_file())
            || !is_revision(vault, &candidate)
        {
            break;
        }
        latest = Some(candidate);
        number = next;
    }
    latest
}

pub(super) fn validate_transcription(raw: &CommitRawInput, kind: &str) -> Result<()> {
    if kind == "handwritten" {
        ensure!(
            raw.transcription_confirmed == Some(true),
            reject(
                "transcription_unconfirmed",
                "手写转写需先由本人核对，再带 transcription_confirmed=true 发布"
            )
        );
        ensure!(
            !raw.content.contains("⟦待核"),
            reject(
                "transcription_unresolved",
                "转写中仍有 ⟦待核…⟧ 标记。请核对后提交，不要猜测缺失符号"
            )
        );
    }
    Ok(())
}

impl CoreService {
    pub(super) fn plan_revision(
        &self,
        member: &str,
        raw: &CommitRawInput,
        parent: &str,
        today: NaiveDate,
    ) -> Result<RawArchive> {
        let day = study_day(parent, member)?;
        ensure!(
            !day.starts_with("0000")
                && day <= today.to_string().as_str()
                && raw.note_date.as_deref().is_none_or(|d| d == day),
            reject("note_date_conflict", "修订沿用首稿的学习日期，不能改写日期")
        );
        let vault = &self.config.vault_dir;
        let source = safe_vault_path(vault, parent)?;
        ensure!(
            source.is_file(),
            reject("invalid_revision", "未找到上一版原稿，请核对 revision_of")
        );
        let text = fs::read_to_string(&source)?;
        let (fm, previous_body) = parse_raw_markdown(&text);
        ensure!(
            fm.updated == day && fm.contributors.as_slice() == [member],
            reject("invalid_revision", "原稿日期或署名与路径不符，请先核对")
        );
        let (root, number) = if let Some(r) = &fm.colib_revision {
            r.check(parent, member, day)?;
            ensure!(
                safe_vault_path(vault, &r.root)?.is_file()
                    && safe_vault_path(vault, &r.previous)?.is_file(),
                reject("invalid_revision", "原稿历史不完整，请先恢复版本")
            );
            (r.root.clone(), r.number)
        } else {
            (parent.to_owned(), 1)
        };
        let previous_kind = fm.tags.first().map(String::as_str).unwrap_or("note");
        // A client may send its default "note" kind on every request. Do not
        // let that erase a handwritten origin or bypass author confirmation.
        let kind = if previous_kind == "handwritten" || raw.kind.trim().is_empty() {
            previous_kind
        } else {
            raw.kind.trim()
        };
        validate_transcription(raw, kind)?;
        let next = number.checked_add(1).context("原稿版本超限")?;
        let path = numbered(&root, next);
        let full = safe_vault_path(vault, &path)?;
        let mut revision = RawRevision {
            root,
            previous: parent.to_owned(),
            number: next,
            revised_on: today.to_string(),
        };
        let fingerprint = content_sha256(&serde_json::to_string(&(
            "revision",
            parent,
            raw.title.trim(),
            kind,
            &raw.content,
        ))?);
        let mut candidate = render_raw_with_revision(
            raw.title.trim(),
            member,
            kind,
            day,
            &raw.content,
            Some(&revision),
        );
        let unchanged = kind == previous_kind && parse_raw_markdown(&candidate).1 == previous_body;
        let mut reused = false;
        let mut previous = None;
        if full.try_exists()? {
            let conflict = || {
                reject(
                    "raw_revision_conflict",
                    format!("该原稿已有后续版本。请先 read({parent}) 查看最新路径并合并"),
                )
            };
            ensure!(full.is_file(), conflict());
            let existing = fs::read_to_string(&full)?;
            let (meta, _) = parse_raw_markdown(&existing);
            let prior = meta.colib_revision.ok_or_else(conflict)?;
            revision.revised_on = prior.revised_on.clone();
            ensure!(revision == prior, conflict());
            candidate = render_raw_with_revision(
                raw.title.trim(),
                member,
                kind,
                day,
                &raw.content,
                Some(&revision),
            );
            ensure!(
                existing == candidate && latest_path(vault, &path, Some(&revision)).is_none(),
                conflict()
            );
            reused = true;
            previous = self
                .db
                .raw_receipt(member, &fingerprint)?
                .filter(|(p, _, _)| p == &path)
                .and_then(|(_, _, hash)| hash);
        } else if unchanged {
            return Ok(RawArchive {
                path: parent.into(),
                full: source,
                text,
                day: day.into(),
                fingerprint,
                previous: None,
                reused: true,
                revision: fm.colib_revision,
            });
        }
        Ok(RawArchive {
            path,
            full,
            text: candidate,
            day: day.into(),
            fingerprint,
            previous,
            reused,
            revision: Some(revision),
        })
    }
}

/// Only the reader looks up sibling editions. Sources on the Wiki and in
/// agent replies remain the editions the author actually cited. Walk each
/// family once and reuse headers already loaded for the cited versions.
pub(super) fn related_editions(
    vault: &Path,
    sources: &[RawSourceMeta],
    remote: Option<&str>,
    branch: &str,
) -> Vec<RawSourceMeta> {
    use std::{
        borrow::Cow,
        collections::{HashMap, HashSet},
    };
    let known: HashMap<_, _> = sources.iter().map(|s| (s.path.as_str(), s)).collect();
    let mut seen = HashSet::new();
    let mut others = Vec::new();
    for source in sources {
        let member = &source.member_id;
        let Ok(day) = study_day(&source.path, member) else {
            continue;
        };
        let root = match &source.revision {
            Some(r) if r.check(&source.path, member, day).is_ok() => &r.root,
            Some(_) => continue,
            None => &source.path,
        };
        if !seen.insert(root) {
            continue;
        }
        let start = others.len();
        let mut found = false;
        for number in 1..=u32::MAX {
            let path = numbered(root, number);
            let meta = match known.get(path.as_str()) {
                Some(meta) => Cow::Borrowed(*meta),
                None => {
                    if !safe_vault_path(vault, &path).is_ok_and(|p| p.is_file()) {
                        break;
                    }
                    Cow::Owned(read_raw_source_meta(vault, &path, remote, branch))
                }
            };
            if number > 1
                && !meta.revision.as_ref().is_some_and(|r| {
                    r.root == *root && r.number == number && r.check(&path, member, day).is_ok()
                })
            {
                break;
            }
            found |= path == source.path;
            if let Cow::Owned(edition) = meta {
                others.push(edition);
            }
        }
        // A missing link must not attach an unrelated, similarly named file.
        if found {
            others[start..].reverse();
        } else {
            others.truncate(start);
        }
    }
    others
}
