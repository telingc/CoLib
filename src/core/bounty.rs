//! Markdown remains the source of truth. Each command validates one transition
//! under CoreService's existing write lock, before any raw or Wiki write.
mod answers;
use super::vault::{
    content_sha256, replace_file, resolve_wiki_file_path, safe_vault_path, validate_wiki_slug,
};
pub use answers::{AnswerIndex, AnswerStatus, AnswerThread, Reply, ReplyKind, REWARD_SCOPES};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const FILE: &str = "wiki/OPEN_QUESTIONS.md";
pub const MAX_BODY_BYTES: usize = 64 * 1024;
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_sha: Option<String>,
    #[serde(default)]
    pub body_revision: u32,
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BountyEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<AnswerIndex>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discussion: Vec<Reply>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assessment: Option<Assessment>,
    pub id: String,
    pub status: String,
    pub author_id: String,
    pub solved_by: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_sha: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub body_revision: u32,
    // Populated only for an exact Q-id lookup, never a board/list snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_body: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submission_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers_sha: Option<String>,
    pub verdict: Option<String>,
    pub solution_sha: Option<String>,
    pub review_id: Option<String>,
    pub action: String,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown_body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_sha: Option<String>,
    pub citation: Option<String>,
    pub bounty_id: Option<String>,
    pub gap_slug: Option<String>,
    pub solution_slug: Option<String>,
    pub reward: Option<String>,
    pub resolution: Option<String>,
}

pub const REWARDS: [&str; 6] = ["none", "coffee", "milk_tea", "dessert", "meal", "custom"];

fn is_zero(value: &u32) -> bool {
    *value == 0
}

fn body_path(vault: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.strip_prefix("Q-")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        "invalid bounty id"
    );
    safe_vault_path(vault, &format!("bounties/{id}.md"))
}

fn normalize_body(value: &str) -> Result<String> {
    let value = value.trim_start_matches('\u{feff}');
    ensure!(
        value.len() <= MAX_BODY_BYTES && !value.trim().is_empty() && !value.contains('\0'),
        super::reject(
            "invalid_bounty_body",
            "题面须为非空 UTF-8 Markdown，最多 64 KiB"
        )
    );
    Ok(value.replace("\r\n", "\n").replace('\r', "\n"))
}

pub fn reward_label(code: &str) -> &str {
    match code {
        "coffee" => "咖啡",
        "milk_tea" => "奶茶",
        "dessert" => "甜点",
        "meal" => "请吃饭",
        "custom" => "作者自定",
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
    // A missing scope on a legacy ticket keeps its old snapshot byte-for-byte.
    // Readers apply the default (all accepted members) at display time.
    let reward_scope = reward.as_ref().and_then(|_| {
        let mut rest = tail;
        let scope = take_prefix(&mut rest, "scope:").filter(|s| REWARD_SCOPES.contains(s))?;
        tail = rest;
        Some(scope.to_string())
    });
    let mut rest = tail;
    let answers = take_prefix(&mut rest, "answers:")
        .and_then(|s| serde_json::from_str::<AnswerIndex>(&decode_field(s)).ok());
    if answers.is_some() {
        tail = rest;
    }
    // An old citation may itself start with "body:" and be followed by a
    // question containing pipes. Consume only our versioned column.
    let mut rest = tail;
    let (body_revision, body_sha) = take_prefix(&mut rest, "body:")
        .and_then(|field| field.split_once(':'))
        .and_then(|(rev, sha)| Some((rev.parse::<u32>().ok()?, sha)))
        .map(|(rev, sha)| {
            tail = rest;
            (rev, Some(sha.to_owned()))
        })
        .unwrap_or_default();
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
        reward_scope,
        answers,
        discussion: Vec::new(),
        resolution,
        solved_by,
        solved_at,
        solution_slug,
        gap_slug,
        title: decode_field(title.trim()),
        body_sha,
        body_revision,
        markdown_body: None,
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
    pub(super) fn with_details(mut self, vault: &Path) -> Result<Self> {
        self.markdown_body = self.read_body(vault)?;
        self.load_discussion(vault)?;
        Ok(self)
    }

    fn read_body(&self, vault: &Path) -> Result<Option<String>> {
        let Some(expected) = &self.body_sha else {
            return Ok(None);
        };
        let path = body_path(vault, &self.id)?;
        let metadata = fs::metadata(&path).context("题面缺失，请先恢复对应版本")?;
        ensure!(
            metadata.is_file() && metadata.len() <= MAX_BODY_BYTES as u64,
            "无效的题面文件"
        );
        let text = normalize_body(&fs::read_to_string(path)?)?;
        ensure!(
            self.body_revision > 0 && &content_sha256(&text) == expected,
            super::reject("body_changed", "题面与登记的版本不符，请先核对")
        );
        Ok(Some(text))
    }

    // An Agent assessment is advisory. Only an explicit answer acceptance
    // by the author can unlock archiving.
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
            r.stale = r.body_sha != self.body_sha
                || r.body_revision != self.body_revision
                || (r.reviewer_id != self.author_id && !self.claimants.contains(&r.reviewer_id))
                || r.solution_slug.as_deref().is_some_and(|slug| {
                    solution_version(vault, slug).ok().as_deref() != r.solution_sha.as_deref()
                        || r.solution_sha.is_none()
                });
            if self.answers.is_none()
                && !r.stale
                && r.verdict == "pass"
                && r.solution_slug.is_some()
            {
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
        if let Some(scope) = &self.reward_scope {
            line.push_str(&format!("scope:{scope} | "));
        }
        if let Some(answers) = &self.answers {
            let data = serde_json::to_string(answers).expect("serializable answer index");
            line.push_str(&format!("answers:{} | ", encode_field(&data)));
        }
        if let Some(sha) = &self.body_sha {
            line.push_str(&format!("body:{}:{sha} | ", self.body_revision));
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
            "reviewed" => "## 解答中",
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
            "edit" => {
                ensure!(
                    self.author_id == member,
                    super::reject("permission_denied", "只有发榜人可以修改题面")
                );
                ensure!(
                    input.body_sha.as_deref() == Some(self.body_sha.as_deref().unwrap_or("")),
                    super::reject(
                        "body_changed",
                        "题面已更新，请重读后合并。草稿未覆盖线上内容。"
                    )
                );
            }
            "claim" => {
                ensure!(!joined, "你已接下这份悬赏");
                self.status = "claimed".into();
                self.claimants.push(member.into());
            }
            "release" => {
                ensure!(joined, "你尚未接榜");
                ensure!(
                    self.thread(member).is_none(),
                    super::reject(
                        "already_submitted",
                        "已提交的方案与讨论会保留，不能撤销接榜"
                    )
                );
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
                ensure!(
                    input.body_sha == self.body_sha,
                    super::reject(
                        "body_changed",
                        "请读取本题最新的完整题面，并在评阅中传入其 body_sha"
                    )
                );
                self.read_body(vault)?;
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
                    body_sha: self.body_sha.clone(),
                    body_revision: self.body_revision,
                    reviewed_at: now.to_rfc3339_opts(SecondsFormat::Secs, true),
                    stale: false,
                });
            }
            "submit" | "request_changes" | "accept" => {} // validated with the transcript below
            "archive" => self.archive(input, member, vault, now)?,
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
    body: Option<BodyWrite>,
}

struct BodyWrite {
    path: PathBuf,
    previous: Option<String>,
    markdown: String,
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
        ensure!(
            input.markdown_body.is_none() || matches!(action, "open" | "edit"),
            "只能在发布或修改题面时提交 Markdown"
        );
        ensure!(
            action != "edit" || input.markdown_body.is_some(),
            "缺少题面"
        );
        let mut entry = if action == "open" {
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
            let scope = input.reward_scope.as_deref().unwrap_or("accepted");
            ensure!(REWARD_SCOPES.contains(&scope), "未知奖励范围，请重新选择");
            BountyEntry {
                id,
                status: "open".into(),
                author_id: member.into(),
                body_sha: None,
                body_revision: 0,
                markdown_body: None,
                title: title.replace(['\n', '\r'], " "),
                citation: citation.replace(['\n', '\r'], " "),
                created_at: now.date_naive().to_string(),
                gap_slug: input.gap_slug.as_deref().map(clean_slug).transpose()?,
                solution_slug: None,
                assessment: None,
                claimants: Vec::new(),
                reward: (reward != "none").then(|| reward.to_string()),
                reward_scope: (reward != "none").then(|| scope.to_string()),
                answers: None,
                discussion: Vec::new(),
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

        let body = if matches!(action, "submit" | "accept" | "request_changes") {
            Some(entry.record_answer(input, member, vault, now)?)
        } else if let Some(text) = &input.markdown_body {
            let markdown = normalize_body(text)?;
            let path = body_path(vault, &entry.id)?;
            let previous = entry.read_body(vault)?;
            ensure!(
                previous.is_some() || !path.try_exists()?,
                "已有未登记的同名题面，未覆盖"
            );
            ensure!(previous.as_deref() != Some(&markdown), "题面没有变化");
            entry.body_sha = Some(content_sha256(&markdown));
            entry.body_revision = entry.body_revision.checked_add(1).context("题面版本溢出")?;
            entry = entry.checked(vault);
            Some(BodyWrite {
                path,
                previous,
                markdown,
            })
        } else {
            None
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
        Ok(Self { entry, text, body })
    }

    pub fn write(&self, vault: &Path) -> Result<()> {
        let log = safe_vault_path(vault, FILE)?;
        let Some(body) = &self.body else {
            return replace_file(log, &self.text);
        };
        fs::create_dir_all(body.path.parent().context("invalid bounty path")?)?;
        replace_file(&body.path, &body.markdown)?;
        if let Err(err) = replace_file(log, &self.text) {
            match &body.previous {
                Some(old) => replace_file(&body.path, old)?,
                None => fs::remove_file(&body.path)?,
            }
            return Err(err);
        }
        Ok(())
    }
}
