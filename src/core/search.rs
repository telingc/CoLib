use crate::core::db::{Db, WikiNodeInput};
use crate::core::vault::{parse_open_questions, scan_wiki_pages};
use anyhow::Result;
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

/// Deterministic, zero-LLM index sync scanning strictly `wiki/` Markdown files into SQLite graph & FTS5 tables.
pub fn sync_wiki_index(vault_dir: &Path, db: &Db) -> Result<usize> {
    let scanned = scan_wiki_pages(vault_dir);
    let inputs: Vec<WikiNodeInput> = scanned
        .into_iter()
        .map(|p| WikiNodeInput {
            slug: p.slug,
            path: p.path,
            title: p.title,
            tags: p.tags,
            links: p.links,
            sources: p.sources,
            citations: p.citations,
            contributors: p.contributors,
            updated: p.updated,
            body: p.body,
            content_hash: p.content_hash,
        })
        .collect();
    db.replace_wiki_graph_index(&inputs)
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

    let cutoff = (Utc::now() - Duration::days(days.max(1)))
        .format("%Y-%m-%d")
        .to_string();

    let nodes = db.list_wiki_nodes()?;
    let bounties = parse_open_questions(vault_dir).unwrap_or_default();

    let mut topic_peers: BTreeMap<String, (String, HashMap<String, (Vec<String>, String)>)> =
        BTreeMap::new();

    let filter_lower = topic_filter
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    for node in &nodes {
        if !node.updated.is_empty() && node.updated.as_str() < cutoff.as_str() {
            continue;
        }
        if let Some(ref flt) = filter_lower {
            let hay = format!("{} {} {}", node.slug, node.title, node.tags.join(" ")).to_lowercase();
            if !hay.contains(flt) {
                continue;
            }
        }
        if node.contributors.is_empty() {
            continue;
        }
        let entry = topic_peers
            .entry(node.title.clone())
            .or_insert_with(|| (node.path.clone(), HashMap::new()));
        let label = if node.tags.is_empty() {
            format!("整理 [[{}]]", node.slug)
        } else {
            node.tags.iter().take(3).cloned().collect::<Vec<_>>().join(" · ")
        };
        for c in &node.contributors {
            let peer = entry
                .1
                .entry(c.clone())
                .or_insert_with(|| (Vec::new(), node.updated.clone()));
            if !peer.0.contains(&label) {
                peer.0.push(label.clone());
            }
            if node.updated > peer.1 {
                peer.1 = node.updated.clone();
            }
        }
    }

    for b in &bounties {
        if b.created_at.as_str() < cutoff.as_str() {
            continue;
        }
        if let Some(ref flt) = filter_lower {
            if !b.title.to_lowercase().contains(flt) && !b.citation.to_lowercase().contains(flt) {
                continue;
            }
        }
        let topic_key = format!("悬赏讨论: {}", b.citation);
        let entry = topic_peers
            .entry(topic_key)
            .or_insert_with(|| ("wiki/OPEN_QUESTIONS.md".to_string(), HashMap::new()));
        let p = entry
            .1
            .entry(b.author_id.clone())
            .or_insert_with(|| (Vec::new(), b.created_at.clone()));
        p.0.push(format!("{}: {}", b.id, truncate_chars(&b.title, 70)));
        if let Some(ref solver) = b.solved_by {
            let sp = entry
                .1
                .entry(solver.clone())
                .or_insert_with(|| (Vec::new(), b.created_at.clone()));
            sp.0.push(format!("已揭榜 {}", b.id));
        }
    }

    let mut result: Vec<StudyPeerTopic> = topic_peers
        .into_iter()
        .map(|(topic, (path, map))| {
            let mut peers: Vec<StudyPeerEntry> = map
                .into_iter()
                .map(|(member_id, (items, last_active))| StudyPeerEntry {
                    display_name: display_map
                        .get(&member_id)
                        .cloned()
                        .unwrap_or_else(|| member_id.clone()),
                    member_id,
                    recent_items: items,
                    last_active,
                })
                .collect();
            peers.sort_by(|a, b| b.last_active.cmp(&a.last_active));
            StudyPeerTopic { topic, path, peers }
        })
        .collect();

    result.sort_by(|a, b| b.peers.len().cmp(&a.peers.len()).then(a.topic.cmp(&b.topic)));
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
