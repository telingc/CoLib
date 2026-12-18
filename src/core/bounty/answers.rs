//! An append-only, readable Markdown transcript per question. Lists contain
//! only one small summary per participant. Load the messages on explicit open.
use super::{
    clean_slug, content_sha256, safe_vault_path, solution_version, BodyWrite, BountyEntry,
    CommitBountyInput, MAX_BODY_BYTES,
};
use crate::core::reject;
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

pub const REWARD_SCOPES: [&str; 4] = ["first", "first_two", "accepted", "all_submitters"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnswerStatus {
    Submitted,
    ChangesRequested,
    Accepted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnswerThread {
    pub member_id: String,
    pub submission_id: String,
    pub round: u32,
    pub status: AnswerStatus,
    pub body_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_rank: Option<u32>,
    pub rewarded: bool,
    // Computed on exact reads. Never persisted as a decision.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

impl AnswerThread {
    fn outdated(&self, vault: &Path, revision: u32) -> bool {
        self.status != AnswerStatus::Accepted
            && (self.body_revision != revision
                || self.solution_slug.as_deref().is_some_and(|slug| {
                    solution_version(vault, slug).ok().as_deref() != self.solution_sha.as_deref()
                }))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnswerIndex {
    pub sha: String,
    pub threads: Vec<AnswerThread>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReplyKind {
    Submit,
    RequestChanges,
    Accept,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reply {
    pub kind: ReplyKind,
    pub actor_id: String,
    pub member_id: String,
    pub submission_id: String,
    pub created_at: String,
    pub body_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution_sha: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

fn render(id: &str, history: &[Reply]) -> Result<String> {
    let mut md = format!("# {id} · 方案与讨论\n");
    for item in history {
        let label = match item.kind {
            ReplyKind::Submit => "提交方案",
            ReplyKind::RequestChanges => "请求补充",
            ReplyKind::Accept => "采纳方案",
        };
        let mut meta = item.clone();
        meta.message.clear();
        md.push_str(&format!(
            "\n## @{} · {label} · {}\n<!-- colib {} -->\n",
            item.actor_id,
            item.created_at,
            serde_json::to_string(&meta)?
        ));
        if item.actor_id != item.member_id {
            md.push_str(&format!("\n回应 @{}\n", item.member_id));
        }
        if let Some(slug) = &item.solution_slug {
            md.push_str(&format!("\n解答页 [[{slug}]]\n"));
        }
        md.push('\n');
        // Quoting every line keeps user headings and comments out of the record boundaries.
        for line in item.message.lines() {
            md.push_str(if line.is_empty() { ">" } else { "> " });
            md.push_str(line);
            md.push('\n');
        }
    }
    Ok(md)
}

fn parse(id: &str, text: &str) -> Result<Vec<Reply>> {
    let mut history = Vec::new();
    for section in text.split("\n## ").skip(1) {
        let mut lines = section.lines().skip(1);
        let json = lines
            .next()
            .and_then(|line| line.strip_prefix("<!-- colib "))
            .and_then(|line| line.strip_suffix(" -->"))
            .context("方案记录格式不完整")?;
        let mut item: Reply = serde_json::from_str(json)?;
        item.message = lines
            .filter_map(|line| {
                if line == ">" {
                    Some("")
                } else {
                    line.strip_prefix("> ")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        history.push(item);
    }
    ensure!(
        render(id, &history)? == text,
        "方案记录格式不一致，请核对版本"
    );
    Ok(history)
}

impl BountyEntry {
    pub fn thread(&self, member: &str) -> Option<&AnswerThread> {
        self.answers
            .as_ref()?
            .threads
            .iter()
            .find(|t| t.member_id == member)
    }

    pub fn accepted_submission(&self, member: &str) -> Option<&str> {
        self.thread(member)
            .filter(|t| t.status == AnswerStatus::Accepted)
            .map(|t| t.submission_id.as_str())
    }

    fn project(&self, history: &[Reply]) -> Result<Vec<AnswerThread>> {
        let mut threads: Vec<AnswerThread> = Vec::new();
        let mut rank = 0;
        for item in history {
            ensure!(item.member_id != self.author_id, "发榜人不能提交自己的方案");
            let thread = threads.iter_mut().find(|t| t.member_id == item.member_id);
            match item.kind {
                ReplyKind::Submit => {
                    ensure!(item.actor_id == item.member_id, "提交人不符");
                    let latest = AnswerThread {
                        member_id: item.member_id.clone(),
                        submission_id: item.submission_id.clone(),
                        round: 1,
                        status: AnswerStatus::Submitted,
                        solution_slug: item.solution_slug.clone(),
                        solution_sha: item.solution_sha.clone(),
                        body_revision: item.body_revision,
                        accepted_rank: None,
                        rewarded: self.reward.is_some()
                            && self.reward_scope.as_deref() == Some("all_submitters"),
                        stale: false,
                    };
                    if let Some(t) = thread {
                        ensure!(t.status != AnswerStatus::Accepted, "已采纳的方案不可覆盖");
                        *t = AnswerThread {
                            round: t.round + 1,
                            ..latest
                        };
                    } else {
                        threads.push(latest);
                    }
                }
                ReplyKind::RequestChanges | ReplyKind::Accept => {
                    ensure!(item.actor_id == self.author_id, "回复人不符");
                    let t = thread.context("找不到对应的方案")?;
                    ensure!(
                        t.status == AnswerStatus::Submitted
                            && item.submission_id == t.submission_id,
                        "回复版本不一致"
                    );
                    if item.kind == ReplyKind::RequestChanges {
                        t.status = AnswerStatus::ChangesRequested;
                    } else {
                        rank += 1;
                        t.status = AnswerStatus::Accepted;
                        t.accepted_rank = Some(rank);
                        t.rewarded = self.reward.is_some()
                            && match self.reward_scope.as_deref() {
                                Some("first") => rank == 1,
                                Some("first_two") => rank <= 2,
                                _ => true,
                            };
                    }
                }
            }
        }
        Ok(threads)
    }

    fn transcript(&self, vault: &Path) -> Result<(Vec<Reply>, Option<String>)> {
        let Some(index) = &self.answers else {
            return Ok((Vec::new(), None));
        };
        let path = safe_vault_path(vault, &format!("bounties/{}.answers.md", self.id))?;
        let text = fs::read_to_string(path)
            .context("方案记录缺失，请先恢复对应版本")?
            .replace("\r\n", "\n");
        ensure!(
            content_sha256(&text) == index.sha,
            reject("answers_changed", "方案记录和登记版本不符，请先核对")
        );
        let history = parse(&self.id, &text)?;
        ensure!(
            self.project(&history)? == index.threads,
            "方案摘要和记录不符"
        );
        Ok((history, Some(text)))
    }

    pub(super) fn load_discussion(&mut self, vault: &Path) -> Result<()> {
        self.discussion = self.transcript(vault)?.0;
        if let Some(index) = self.answers.as_mut() {
            for thread in &mut index.threads {
                thread.stale = thread.outdated(vault, self.body_revision);
            }
        }
        Ok(())
    }

    pub(super) fn record_answer(
        &mut self,
        input: &CommitBountyInput,
        actor: &str,
        vault: &Path,
        now: DateTime<Utc>,
    ) -> Result<BodyWrite> {
        self.read_body(vault)?;
        let message = input
            .message
            .as_deref()
            .unwrap_or_default()
            .trim_start_matches('\u{feff}')
            .trim()
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        ensure!(
            message.len() <= MAX_BODY_BYTES && !message.contains('\0'),
            reject("invalid_reply", "每次回复最多 64 KiB，请检查内容")
        );
        let mut item = Reply {
            kind: ReplyKind::Submit,
            actor_id: actor.into(),
            member_id: actor.into(),
            submission_id: format!("{:032x}", rand::random::<u128>()),
            created_at: now.to_rfc3339_opts(SecondsFormat::Secs, true),
            body_revision: self.body_revision,
            solution_slug: None,
            solution_sha: None,
            message,
        };
        let stale = || reject("submission_changed", "方案已更新，请重读最新一轮后再操作");
        if input.action.trim() == "submit" {
            ensure!(
                self.author_id != actor && self.claimants.iter().any(|m| m == actor),
                reject("permission_denied", "请由接榜的其他成员提交方案")
            );
            ensure!(
                self.body_sha.as_deref().unwrap_or("") == input.body_sha.as_deref().unwrap_or(""),
                reject("body_changed", "题面已更新，请先重读题面，草稿仍可保留")
            );
            let current = self.thread(actor);
            ensure!(
                current.map(|t| &t.submission_id) == input.submission_id.as_ref(),
                stale()
            );
            if let Some(t) = current {
                ensure!(
                    t.status == AnswerStatus::ChangesRequested
                        || t.outdated(vault, self.body_revision),
                    reject("already_submitted", "方案已提交，等待发榜人回复")
                );
            }
            item.solution_slug = input.solution_slug.as_deref().map(clean_slug).transpose()?;
            item.solution_sha = item
                .solution_slug
                .as_deref()
                .map(|slug| solution_version(vault, slug))
                .transpose()?;
            ensure!(
                item.solution_sha == input.solution_sha,
                reject("solution_changed", "解答页已变更，请重读后再提交")
            );
            ensure!(
                !item.message.is_empty() || item.solution_slug.is_some(),
                reject("solution_required", "请写下方案或关联一篇已保存的解答页")
            );
        } else {
            ensure!(
                self.author_id == actor,
                reject("permission_denied", "只有发榜人可以请求补充或采纳方案")
            );
            let thread = self
                .answers
                .as_ref()
                .and_then(|a| {
                    a.threads
                        .iter()
                        .find(|t| Some(&t.submission_id) == input.submission_id.as_ref())
                })
                .filter(|t| t.status == AnswerStatus::Submitted)
                .ok_or_else(stale)?;
            item.member_id = thread.member_id.clone();
            item.submission_id = thread.submission_id.clone();
            item.kind = match input.action.trim() {
                "request_changes" => {
                    ensure!(
                        !item.message.is_empty(),
                        reject("feedback_required", "请告诉对方需要补充什么")
                    );
                    ReplyKind::RequestChanges
                }
                "accept" => {
                    ensure!(
                        !thread.outdated(vault, self.body_revision),
                        reject(
                            "submission_outdated",
                            "题面或解答页已变更，请让对方重新提交方案"
                        )
                    );
                    ReplyKind::Accept
                }
                _ => anyhow::bail!("未知回复类型"),
            };
        }
        let (mut history, previous) = self.transcript(vault)?;
        let path = safe_vault_path(vault, &format!("bounties/{}.answers.md", self.id))?;
        ensure!(
            previous.is_some() || !path.try_exists()?,
            "已有未登记的方案，未覆盖"
        );
        history.push(item);
        let markdown = render(&self.id, &history)?;
        self.answers = Some(AnswerIndex {
            sha: content_sha256(&markdown),
            threads: self.project(&history)?,
        });
        self.status = "claimed".into();
        Ok(BodyWrite {
            path,
            previous,
            markdown,
        })
    }

    pub(super) fn archive(
        &mut self,
        input: &CommitBountyInput,
        actor: &str,
        vault: &Path,
        now: DateTime<Utc>,
    ) -> Result<()> {
        ensure!(
            self.author_id == actor,
            reject("permission_denied", "只有发榜人可以归档")
        );
        let index = self
            .answers
            .as_ref()
            .ok_or_else(|| reject("acceptance_required", "请先采纳至少一份方案"))?;
        let first = index
            .threads
            .iter()
            .find(|t| t.accepted_rank == Some(1))
            .ok_or_else(|| reject("acceptance_required", "请先采纳至少一份方案"))?;
        ensure!(
            Some(&index.sha) == input.answers_sha.as_ref(),
            reject("answers_changed", "有新的提交或回复，请查看后再归档")
        );
        self.read_body(vault)?;
        let (history, _) = self.transcript(vault)?;
        self.resolution = history
            .iter()
            .find(|r| r.kind == ReplyKind::Accept && r.submission_id == first.submission_id)
            .map(|r| r.message.replace(['\r', '\n'], " "))
            .filter(|s| !s.is_empty() && s.chars().count() <= 500);
        // Legacy readers have a single solver/link. Every accepted answer is kept in the index.
        self.solved_by = Some(first.member_id.clone());
        self.solution_slug = first.solution_slug.clone();
        self.status = "solved".into();
        self.solved_at = Some(now.to_rfc3339_opts(SecondsFormat::Secs, true));
        Ok(())
    }
}
