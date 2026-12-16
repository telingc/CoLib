//! Markdown remains the source of truth. Each command validates one transition
//! under CoreService's existing write lock, before any raw or Wiki write.
use super::vault::{content_sha256, resolve_wiki_file_path, validate_wiki_slug};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

const FILE: &str = "wiki/OPEN_QUESTIONS.md";
const EMPTY: &str = "# 悬赏墙 Open Questions\n\n## 待解\n\n## 解答中\n\n## 已解决\n";
static ROW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^- \[( |x|X)\] \*\*(Q-\d+)\*\* \| (.+)$").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Assessment {
    pub id: String,
    pub reviewer_id: String,
    pub verdict: String,
    pub feedback: String,
    pub reviewed_at: String,
    pub solution_slug: Option<String>,
    pub solution_sha: Option<String>,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BountyEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assessment: Option<Assessment>,
    pub id: String,
    pub status: String,
    pub author_id: String,
    pub solved_by: Option<String>,
    pub title: String,
    pub citation: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claimants: Vec<String>,
    #[serde(default)]
    pub reward: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solved_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution_slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap_slug: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CommitBountyInput {
    pub verdict: Option<String>,
    pub solution_sha: Option<String>,
    pub review_id: Option<String>,
    pub action: String,
    pub title: Option<String>,
    pub citation: Option<String>,
    pub bounty_id: Option<String>,
    pub gap_slug: Option<String>,
    pub solution_slug: Option<String>,
    pub reward: Option<String>,
    pub resolution: Option<String>,
}

pub const REWARDS: [&str; 5] = ["none", "coffee", "milk_tea", "dessert", "meal"];

pub fn reward_label(code: &str) -> &str {
    match code {
        "coffee" => "咖啡",
        "milk_tea" => "奶茶",
        "dessert" => "甜点",
        "meal" => "请吃饭",
        _ => "无奖励",
    }
}

fn read_log(vault: &Path) -> Result<String> {
    match fs::read_to_string(vault.join(FILE)) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(EMPTY.to_string()),
        Err(e) => Err(e.into()),
    }
}

fn decode_field(value: &str) -> String {
    value.replace("&#124;", "|").replace("&amp;", "&")
}

fn encode_field(value: &str) -> String {
    value.replace('&', "&amp;").replace('|', "&#124;")
}

fn take_prefix<'a>(text: &mut &'a str, key: &str) -> Option<&'a str> {
    let (first, rest) = text.split_once('|')?;
    let value = first.trim().strip_prefix(key)?.trim();
    if value.is_empty() || !rest.contains('|') {
        return None;
    }
    *text = rest;
    Some(value)
}

fn parse_row(line: &str) -> Option<BountyEntry> {
    let cap = ROW.captures(line.trim())?;
    let checked = &cap[1] != " ";
    let mut columns = cap[3].splitn(3, '|').map(str::trim);
    let author_id = columns.next()?.trim_start_matches('@').to_string();
    let created_at = columns.next()?.to_string();
    let mut tail = columns.next()?;
    let solved_by = if checked {
        take_prefix(&mut tail, "solved:").map(|s| s.trim_start_matches('@').to_string())
    } else {
        None
    };
    let claimants: Vec<String> = take_prefix(&mut tail, "claimed:@")
        .map(|names| {
            names
                .split(',')
                .map(|s| s.trim().trim_start_matches('@').to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let solved_at = if checked {
        take_prefix(&mut tail, "solved_at:").map(String::from)
    } else {
        None
    };
    let wiki = |s: &str| {
        s.trim_start_matches("[[")
            .trim_end_matches("]]")
            .to_string()
    };
    let solution_slug = if checked {
        take_prefix(&mut tail, "solution:").map(wiki)
    } else {
        None
    };
    let gap_slug = take_prefix(&mut tail, "gap:").map(wiki);
    let reward = take_prefix(&mut tail, "reward:").map(String::from);
    let resolution = if checked {
        take_prefix(&mut tail, "review:").map(decode_field)
    } else {
        None
    };
    let assessment = take_prefix(&mut tail, "assessment:")
        .and_then(|s| serde_json::from_str::<Assessment>(&decode_field(s)).ok());
    let (citation, title) = tail.split_once('|')?;
    // Older files may contain raw pipes inside the question or an optional image suffix.
    let (title, image) = match title.rsplit_once('|') {
        Some((before, last)) if last.trim().starts_with("img:") => {
            let image = last.trim()[4..].trim();
            (before, (!image.is_empty()).then(|| image.to_string()))
        }
        _ => (title, None),
    };
    Some(BountyEntry {
        id: cap[2].to_string(),
        status: (if checked {
            "solved"
        } else if !claimants.is_empty() {
            "claimed"
        } else {
            "open"
        })
        .to_string(),
        author_id,
        assessment,
        created_at,
        claimants,
        reward,
        resolution,
        solved_by,
        solved_at,
        solution_slug,
        gap_slug,
        title: decode_field(title.trim()),
        citation: decode_field(citation.trim()),
        image,
    })
}

/// Status requests need one row, not the titles, images and reviews of every ticket.
pub(super) fn find_bounty(vault: &Path, id: &str) -> Result<BountyEntry> {
    let log = read_log(vault)?;
    let marker = format!("**{}** | ", id.trim().to_ascii_uppercase());
    let mut found = log
        .lines()
        .filter(|line| {
            line.trim_start()
                .split_once("] ")
                .is_some_and(|(_, tail)| tail.starts_with(&marker))
        })
        .filter_map(parse_row);
    let entry = found
        .next()
        .with_context(|| format!("未找到悬赏 {id}，请刷新"))?;
    ensure!(
        found.next().is_none(),
        "悬赏编号冲突，请检查 OPEN_QUESTIONS.md"
    );
    Ok(entry.checked(vault))
}

pub fn parse_open_questions(vault: &Path) -> Result<Vec<BountyEntry>> {
    Ok(read_log(vault)?
        .lines()
        .filter_map(parse_row)
        .map(|e| e.checked(vault))
        .collect())
}

pub fn next_bounty_id(entries: &[BountyEntry]) -> String {
    let max_num = entries
        .iter()
        .filter_map(|b| b.id.strip_prefix("Q-")?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("Q-{:03}", max_num.saturating_add(1))
}

impl BountyEntry {
    // Archive eligibility is derived from the bytes on disk. Never trust
    // the version supplied by an open tab or a cached dashboard snapshot.
    fn checked(mut self, vault: &Path) -> Self {
        if self.status == "solved" {
            return self;
        }
        self.status = if self.claimants.is_empty() {
            "open"
        } else {
            "claimed"
        }
        .into();
        if let Some(r) = self.assessment.as_mut() {
            r.stale = (r.reviewer_id != self.author_id && !self.claimants.contains(&r.reviewer_id))
                || r.solution_slug.as_deref().is_some_and(|slug| {
                    solution_version(vault, slug).ok().as_deref() != r.solution_sha.as_deref()
                        || r.solution_sha.is_none()
                });
            if !r.stale && r.verdict == "pass" && r.solution_slug.is_some() {
                self.status = "reviewed".into();
            }
        }
        self
    }

    fn line(&self) -> String {
        let mark = if self.status == "solved" { 'x' } else { ' ' };
        let mut line = format!(
            "- [{mark}] **{}** | @{} | {} | ",
            self.id, self.author_id, self.created_at
        );
        if let Some(actor) = &self.solved_by {
            line.push_str(&format!("solved:@{actor} | "));
        }
        if !self.claimants.is_empty() {
            line.push_str(&format!("claimed:@{} | ", self.claimants.join(",@")));
        }
        if let Some(at) = &self.solved_at {
            line.push_str(&format!("solved_at:{at} | "));
        }
        if let Some(slug) = &self.solution_slug {
            line.push_str(&format!("solution:[[{slug}]] | "));
        }
        if let Some(slug) = &self.gap_slug {
            line.push_str(&format!("gap:[[{slug}]] | "));
        }
        if let Some(reward) = &self.reward {
            line.push_str(&format!("reward:{reward} | "));
        }
        if let Some(review) = &self.resolution {
            line.push_str(&format!("review:{} | ", encode_field(review)));
        }
        if let Some(review) = &self.assessment {
            let data = serde_json::to_string(review).expect("serializable assessment");
            line.push_str(&format!("assessment:{} | ", encode_field(&data)));
        }
        line.push_str(&format!(
            "{} | {}",
            encode_field(&self.citation),
            encode_field(&self.title)
        ));
        if let Some(image) = &self.image {
            line.push_str(&format!(" | img:{image}"));
        }
        line
    }

    fn heading(&self) -> &'static str {
        match self.status.as_str() {
            "claimed" => "## 解答中",
            "reviewed" => "## 待归档",
            "solved" => "## 已解决",
            _ => "## 待解",
        }
    }

    fn transition(
        &mut self,
        input: &CommitBountyInput,
        member: &str,
        vault: &Path,
        now: DateTime<Utc>,
    ) -> Result<()> {
        ensure!(
            self.status != "solved",
            super::reject(
                "already_archived",
                format!("{} 已解决，请刷新悬赏", self.id)
            )
        );
        let joined = self.claimants.iter().any(|id| id == member);
        let action = input.action.trim();
        match action {
            "claim" => {
                ensure!(!joined, "你已接下这份悬赏");
                self.status = "claimed".into();
                self.claimants.push(member.into());
            }
            "release" => {
                ensure!(joined, "你尚未接榜");
                self.claimants.retain(|id| id != member);
                if self.claimants.is_empty() {
                    self.status = "open".into();
                }
            }
            "review" => {
                ensure!(
                    joined || self.author_id == member,
                    super::reject("permission_denied", "请由发榜人或接榜成员的 Agent 评阅")
                );
                let verdict = input.verdict.as_deref().unwrap_or("");
                ensure!(
                    matches!(verdict, "pass" | "revise"),
                    "评阅结果必须是 pass 或 revise"
                );
                let feedback = input
                    .resolution
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.chars().count() <= 3000)
                    .context("请在 resolution 中写明结论、证据与待补充项，最多 3000 字")?;
                let slug = input
                    .solution_slug
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(clean_slug)
                    .transpose()?;
                ensure!(
                    verdict != "pass" || slug.is_some(),
                    super::reject("solution_required", "通过评阅需要已提交的解答页")
                );
                let version = slug
                    .as_deref()
                    .map(|s| solution_version(vault, s))
                    .transpose()?;
                ensure!(
                    version == input.solution_sha,
                    super::reject(
                        "solution_changed",
                        "conflict: 解答版本不符，请用 read 重读并重新评阅"
                    )
                );
                self.assessment = Some(Assessment {
                    id: format!("{:032x}", rand::random::<u128>()),
                    reviewer_id: member.into(),
                    verdict: verdict.into(),
                    feedback: feedback.into(),
                    solution_slug: slug,
                    solution_sha: version,
                    reviewed_at: now.to_rfc3339_opts(SecondsFormat::Secs, true),
                    stale: false,
                });
            }
            "archive" => {
                ensure!(
                    joined || self.author_id == member,
                    super::reject("permission_denied", "仅发榜人或接榜人可确认归档")
                );
                let r = self
                    .assessment
                    .as_ref()
                    .ok_or_else(|| super::reject("review_required", "尚未评阅"))?;
                ensure!(
                    self.status == "reviewed"
                        && !r.stale
                        && r.verdict == "pass"
                        && Some(&r.id) == input.review_id.as_ref(),
                    super::reject("review_stale", "conflict: 评阅未通过或已经失效，请重新评阅")
                );
                self.resolution = Some(r.feedback.replace(['\r', '\n'], " "));
                self.status = "solved".into();
                self.solved_by = Some(member.into());
                self.solved_at = Some(now.to_rfc3339_opts(SecondsFormat::Secs, true));
                self.solution_slug = r.solution_slug.clone();
            }
            _ => bail!("unknown bounty action '{action}'"),
        }
        Ok(())
    }
}

fn solution_version(vault: &Path, slug: &str) -> Result<String> {
    let slug = clean_slug(slug)?;
    let (_, file) = resolve_wiki_file_path(vault, &slug)
        .with_context(|| format!("未找到解答页 wiki/{slug}.md"))?;
    Ok(content_sha256(&fs::read_to_string(file)?))
}

fn clean_slug(s: &str) -> Result<String> {
    let slug = validate_wiki_slug(s)?;
    ensure!(
        !slug.contains(['|', '[', ']', '\r', '\n']),
        "invalid bounty wiki slug"
    );
    Ok(slug)
}

pub struct BountyChange {
    pub entry: BountyEntry,
    text: String,
}

impl BountyChange {
    pub fn prepare(
        vault: &Path,
        input: &CommitBountyInput,
        member: &str,
        now: DateTime<Utc>,
    ) -> Result<Self> {
        ensure!(
            !member.contains(['|', ',', '@', '\r', '\n']),
            "invalid bounty member id"
        );
        let log = read_log(vault)?;
        let mut entries: Vec<_> = log.lines().filter_map(parse_row).collect();
        let action = input.action.trim();
        let entry = if action == "open" {
            let title = input.title.as_deref().unwrap_or("").trim();
            ensure!(
                !title.is_empty(),
                "bounty.title is required when action='open'"
            );
            let citation = input
                .citation
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("待关联出处");
            let id = next_bounty_id(&entries);
            ensure!(!entries.iter().any(|b| b.id == id), "no free bounty id");
            let reward = input.reward.as_deref().unwrap_or("none");
            ensure!(REWARDS.contains(&reward), "未知奖励，请重新选择");
            BountyEntry {
                id,
                status: "open".into(),
                author_id: member.into(),
                title: title.replace(['\n', '\r'], " "),
                citation: citation.replace(['\n', '\r'], " "),
                created_at: now.date_naive().to_string(),
                gap_slug: input.gap_slug.as_deref().map(clean_slug).transpose()?,
                solution_slug: None,
                assessment: None,
                claimants: Vec::new(),
                reward: (reward != "none").then(|| reward.to_string()),
                resolution: None,
                solved_by: None,
                solved_at: None,
                image: None,
            }
        } else {
            let bid = input.bounty_id.as_deref().unwrap_or("").trim();
            ensure!(!bid.is_empty(), "bounty.bounty_id is required");
            entries.retain(|b| b.id.eq_ignore_ascii_case(bid));
            ensure!(entries.len() == 1, "未找到唯一的悬赏 {bid}，请刷新");
            let mut entry = entries.pop().context("missing bounty")?.checked(vault);
            entry.transition(input, member, vault, now)?;
            entry.checked(vault)
        };

        // Only move the affected line. Preserve prose, legacy rows and other members' formatting.
        let sep = if log.contains("\r\n") { "\r\n" } else { "\n" };
        let matching = log
            .lines()
            .filter(|line| ROW.captures(line.trim()).is_some_and(|c| c[2] == entry.id))
            .count();
        ensure!(
            matching == usize::from(action != "open"),
            "悬赏编号冲突，请检查 OPEN_QUESTIONS.md"
        );
        let mut lines: Vec<_> = log
            .lines()
            .filter(|line| !ROW.captures(line.trim()).is_some_and(|c| c[2] == entry.id))
            .collect();
        let heading = entry.heading();
        let index = match lines.iter().position(|l| l.trim() == heading) {
            Some(i) => i,
            None => {
                let i = lines
                    .iter()
                    .position(|l| l.trim() == "## 已解决")
                    .unwrap_or(lines.len());
                lines.splice(i..i, [heading, ""]);
                i
            }
        };
        let row = entry.line();
        let first = index + 1;
        let offset = usize::from(lines.get(first).is_some_and(|l| l.trim().is_empty()));
        lines.insert(first + offset, &row);
        let text = lines.join(sep) + sep;
        Ok(Self { entry, text })
    }

    pub fn write(&self, vault: &Path) -> Result<()> {
        super::vault::replace_file(vault.join(FILE), &self.text)?;
        Ok(())
    }
}
