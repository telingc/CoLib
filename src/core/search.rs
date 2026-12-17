use crate::core::bounty::reward_label;
use crate::core::db::Db;
use crate::core::vault::{parse_open_questions, scan_wiki_pages, BookSummary, BountyEntry};
use anyhow::{Context, Result};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudyPeerEntry {
    pub member_id: String,
    pub display_name: String,
    pub recent_items: Vec<String>,
    pub last_active: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudyPeerTopic {
    pub topic: String,
    pub path: String,
    pub peers: Vec<StudyPeerEntry>,
}

/// Optional windows for catalogue and question lookups. An unqualified list
/// keeps the original all-items response for existing scripts.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    pub queries: Vec<String>,
    pub limit: Option<usize>,
    pub offset: usize,
}

pub struct ListPage<T> {
    pub items: Vec<T>,
    pub total: usize,
    pub offset: usize,
    pub next_offset: Option<usize>,
}

// A space narrows one search, while alternate spellings remain separate
// queries. The panel accepts full-width keyboard input as well.
fn search_term(term: &str) -> String {
    term.trim()
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn contains_words(haystack: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| haystack.contains(word))
}

impl ListQuery {
    fn select<T>(self, mut rows: Vec<T>, matches: impl Fn(&T, &[String]) -> bool) -> ListPage<T> {
        let terms: Vec<_> = self
            .queries
            .iter()
            .map(|s| search_term(s))
            .filter(|s| !s.is_empty())
            .collect();
        if !terms.is_empty() {
            rows.retain(|item| matches(item, &terms));
        }
        let total = rows.len();
        let offset = self.offset.min(total);
        let count = match self.limit {
            Some(limit) => limit.clamp(1, 100),
            None if !terms.is_empty() || offset > 0 => 8,
            None => total,
        };
        let end = offset.saturating_add(count).min(total);
        rows.truncate(end);
        rows.drain(..offset);
        ListPage {
            items: rows,
            total,
            offset,
            next_offset: (end < total).then_some(end),
        }
    }

    pub fn books(self, rows: Vec<BookSummary>) -> ListPage<BookSummary> {
        self.select(rows, |book, terms| {
            let format = match book.kind.to_ascii_lowercase().as_str() {
                "book" | "textbook" => "书籍 教材",
                "lecture" | "slides" | "notes" => "讲义 课件",
                "paper" | "article" => "论文",
                "other" => "资料",
                _ => "",
            };
            let hay = format!(
                "{}\n{}\n{} {}\n@{}",
                book.id, book.title, book.kind, format, book.uploader_id
            )
            .to_lowercase();
            terms.iter().any(|q| contains_words(&hay, q))
        })
    }

    pub fn bounties(self, rows: Vec<BountyEntry>) -> ListPage<BountyEntry> {
        self.select(rows, |b, terms| {
            let reward = b.reward.as_deref().unwrap_or("none");
            let hay = format!(
                "{}\n{}\n{}\n@{}\n@{}\n@{}\n{}\n{}\n{}\n{} {}",
                b.id,
                b.title,
                b.citation,
                b.author_id,
                b.claimants.join(" @"),
                b.solved_by.as_deref().unwrap_or_default(),
                b.resolution.as_deref().unwrap_or_default(),
                b.gap_slug.as_deref().unwrap_or_default(),
                b.solution_slug.as_deref().unwrap_or_default(),
                reward,
                reward_label(reward)
            )
            .to_lowercase();
            terms.iter().any(|q| {
                if q.strip_prefix("q-")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
                {
                    b.id.eq_ignore_ascii_case(q)
                } else {
                    contains_words(&hay, q)
                }
            })
        })
    }

    pub fn single_bounty_id(&self) -> Option<String> {
        let [only] = self.queries.as_slice() else {
            return None;
        };
        let normalized = search_term(only);
        let number = normalized.strip_prefix("q-")?;
        (!number.is_empty() && number.bytes().all(|c| c.is_ascii_digit()))
            .then(|| normalized.to_ascii_uppercase())
    }
}

/// Deterministic, zero-LLM index sync scanning strictly `wiki/` Markdown files into SQLite graph & FTS5 tables.
pub fn sync_wiki_index(vault_dir: &Path, db: &Db) -> Result<usize> {
    db.replace_wiki_graph_index(&scan_wiki_pages(vault_dir))
}

pub fn find_study_peers(
    vault_dir: &Path,
    db: &Db,
    topic_filter: Option<&str>,
    days: i64,
) -> Result<Vec<StudyPeerTopic>> {
    let members = db.list_members()?;
    let display_map: HashMap<String, String> = members
        .into_iter()
        .map(|m| (m.id, m.display_name))
        .collect();

    let window = Duration::try_days(days.max(1)).context("invalid peer activity window")?;
    let cutoff = Utc::now()
        .checked_sub_signed(window)
        .context("invalid peer activity window")?
        .format("%Y-%m-%d")
        .to_string();

    let nodes = db.list_wiki_directory()?;
    let bounties = parse_open_questions(vault_dir).unwrap_or_default();

    let mut topic_peers = BTreeMap::<String, StudyPeerTopic>::new();

    // A member may contribute several notes or bounties for the same topic.
    let mut record = |topic: &str, path: &str, member: &str, date: &str, label: String| {
        let group = topic_peers
            .entry(topic.to_string())
            .or_insert_with(|| StudyPeerTopic {
                topic: topic.to_string(),
                path: path.to_string(),
                peers: Vec::new(),
            });
        if let Some(peer) = group.peers.iter_mut().find(|peer| peer.member_id == member) {
            if !peer.recent_items.contains(&label) {
                peer.recent_items.push(label);
            }
            if date > peer.last_active.as_str() {
                peer.last_active = date.to_string();
            }
        } else {
            group.peers.push(StudyPeerEntry {
                member_id: member.to_string(),
                display_name: display_map
                    .get(member)
                    .cloned()
                    .unwrap_or_else(|| member.to_string()),
                recent_items: vec![label],
                last_active: date.to_string(),
            });
        }
    };

    let filter_lower = topic_filter
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    for node in &nodes {
        if !node.updated.is_empty() && node.updated.as_str() < cutoff.as_str() {
            continue;
        }
        if let Some(ref flt) = filter_lower {
            let hay =
                format!("{} {} {}", node.slug, node.title, node.tags.join(" ")).to_lowercase();
            if !hay.contains(flt) {
                continue;
            }
        }
        if node.contributors.is_empty() {
            continue;
        }
        let label = if node.tags.is_empty() {
            format!("整理 [[{}]]", node.slug)
        } else {
            node.tags
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ")
        };
        for member in &node.contributors {
            record(
                &node.title,
                &node.path,
                member,
                &node.updated,
                label.clone(),
            );
        }
    }

    for b in &bounties {
        if let Some(ref flt) = filter_lower {
            if !b.title.to_lowercase().contains(flt) && !b.citation.to_lowercase().contains(flt) {
                continue;
            }
        }
        let topic = if b.citation.is_empty() {
            &b.title
        } else {
            &b.citation
        };
        let topic_key = format!("悬赏讨论: {topic}");
        let path = "wiki/OPEN_QUESTIONS.md";
        if b.created_at.as_str() >= cutoff.as_str() {
            record(
                &topic_key,
                path,
                &b.author_id,
                &b.created_at,
                format!("{}: {}", b.id, truncate_chars(&b.title, 70)),
            );
        }
        // A review can happen long after publication. A claim alone records
        // no activity date, so don't assign the author's date to participants.
        if let Some(ref reviewer) = b.solved_by {
            let date = b
                .solved_at
                .as_deref()
                .and_then(|s| s.get(..10))
                .unwrap_or(&b.created_at);
            if date >= cutoff.as_str() {
                let action = if b.resolution.is_some() {
                    "已验收"
                } else {
                    "已解决"
                };
                record(
                    &topic_key,
                    path,
                    reviewer,
                    date,
                    format!("{action} {}", b.id),
                );
            }
        }
    }

    let mut result: Vec<_> = topic_peers.into_values().collect();
    for topic in &mut result {
        topic.peers.sort_by(|a, b| {
            b.last_active
                .cmp(&a.last_active)
                .then_with(|| a.member_id.cmp(&b.member_id))
        });
    }
    result.sort_by(|a, b| {
        b.peers
            .len()
            .cmp(&a.peers.len())
            .then(a.topic.cmp(&b.topic))
    });
    Ok(result)
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}
