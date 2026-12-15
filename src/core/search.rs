use crate::core::db::{ChunkInput, Db, DocumentRecord, FtsHit};
use crate::core::gemini::AiBackend;
use crate::core::vault::{
    extract_title, load_graph, normalize_rel_path, parse_frontmatter, parse_open_questions,
    split_markdown_chunks, content_sha256,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: String,
    pub doc_type: String,
    pub title: String,
    pub heading: String,
    pub page_anchor: Option<u32>,
    pub snippet: String,
    pub score: f64,
    pub backlinks: Vec<String>,
}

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

pub async fn index_single_markdown(
    vault_dir: &Path,
    db: &Db,
    ai: &dyn AiBackend,
    rel_path: &str,
) -> Result<bool> {
    let full_path = vault_dir.join(rel_path);
    if !full_path.is_file() {
        return Ok(false);
    }
    let raw = fs::read_to_string(&full_path)?;
    let hash = content_sha256(&raw);
    if db.get_document_hash(rel_path)?.as_deref() == Some(hash.as_str()) {
        return Ok(false);
    }

    let (fm, body) = parse_frontmatter(&raw);
    let title = extract_title(&fm, body, rel_path);
    let doc_type = if !fm.doc_type.is_empty() {
        fm.doc_type.clone()
    } else if rel_path.starts_with("raw/") {
        "raw".to_string()
    } else if rel_path.starts_with("library/") {
        "library".to_string()
    } else if rel_path.starts_with("wiki/concepts/") {
        "concept".to_string()
    } else if rel_path.starts_with("wiki/topics/") {
        "topic".to_string()
    } else {
        "source".to_string()
    };

    let mut contributors = fm.contributors.clone();
    if rel_path.starts_with("raw/") {
        let parts: Vec<&str> = rel_path.split('/').collect();
        if parts.len() >= 2 && !contributors.iter().any(|c| c == parts[1]) {
            contributors.push(parts[1].to_string());
        }
    }

    let parsed_chunks = split_markdown_chunks(body, &title);
    let mut chunk_inputs = Vec::with_capacity(parsed_chunks.len());
    for ch in parsed_chunks {
        let embed_input = format!("{title} | {}\n{}", ch.heading, ch.content);
        let embedding = match ai.embed(&embed_input, "RETRIEVAL_DOCUMENT").await {
            Ok(vec) => Some(vec),
            Err(_) => None,
        };
        chunk_inputs.push(ChunkInput {
            heading: ch.heading,
            page_anchor: ch.page_anchor,
            content: ch.content,
            embedding,
        });
    }

    let updated_at = if !fm.updated.trim().is_empty() {
        fm.updated.trim().to_string()
    } else {
        Utc::now().format("%Y-%m-%d").to_string()
    };

    let doc = DocumentRecord {
        path: rel_path.to_string(),
        doc_type,
        title,
        summary: fm.summary.clone(),
        contributors_json: serde_json::to_string(&contributors)?,
        tags_json: serde_json::to_string(&fm.tags)?,
        updated_at,
        content_hash: hash,
    };

    db.replace_document_with_chunks(&doc, &chunk_inputs)?;
    Ok(true)
}

pub async fn reindex_vault(
    vault_dir: &Path,
    db: &Db,
    ai: &dyn AiBackend,
    force_full: bool,
) -> Result<usize> {
    if force_full {
        db.clear_all_documents()?;
    }
    let mut count = 0usize;
    for dir_name in ["wiki", "library", "raw"] {
        let root = vault_dir.join(dir_name);
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(&root).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_file() || p.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            if index_single_markdown(vault_dir, db, ai, &rel).await? {
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xf = x as f64;
        let yf = y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

pub fn sanitize_fts_query(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(str::trim)
        .filter(|s| s.chars().count() >= 2)
        .map(|s| format!("\"{}\"", s.replace('"', "")))
        .collect();
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" OR "))
    }
}

pub async fn search_library(
    vault_dir: &Path,
    db: &Db,
    ai: &dyn AiBackend,
    query: &str,
    mode: &str,
    scope: &str,
    limit: usize,
) -> Result<Vec<SearchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let scope_prefix = match scope {
        "wiki" => Some("wiki/"),
        "library" => Some("library/"),
        "raw" => Some("raw/"),
        _ => None,
    };

    let fetch_limit = (limit * 3).max(15);

    // Keyword retrieval (English unicode61 + CJK trigram/LIKE)
    let mut keyword_hits: Vec<FtsHit> = Vec::new();
    if mode != "semantic" {
        if let Some(fts_q) = sanitize_fts_query(trimmed) {
            if let Ok(en) = db.search_fts_en(&fts_q, scope_prefix, fetch_limit) {
                keyword_hits.extend(en);
            }
        }
        if let Ok(cjk) = db.search_fts_cjk(trimmed, scope_prefix, fetch_limit) {
            keyword_hits.extend(cjk);
        }
    }

    // Semantic vector retrieval
    let mut semantic_hits: Vec<FtsHit> = Vec::new();
    if mode != "keyword" {
        if let Ok(q_vec) = ai.embed(trimmed, "RETRIEVAL_QUERY").await {
            let candidates = db.fetch_vector_chunks(scope_prefix)?;
            let mut scored: Vec<(f64, FtsHit)> = candidates
                .into_iter()
                .map(|c| {
                    let sim = cosine_similarity(&q_vec, &c.embedding);
                    (
                        sim,
                        FtsHit {
                            doc_path: c.doc_path,
                            doc_type: c.doc_type,
                            title: c.title,
                            heading: c.heading,
                            page_anchor: c.page_anchor,
                            content: c.content,
                            score: sim,
                        },
                    )
                })
                .filter(|(sim, _)| *sim > 0.05)
                .collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            semantic_hits = scored.into_iter().take(fetch_limit).map(|(_, h)| h).collect();
        }
    }

    // Reciprocal Rank Fusion (RRF) across keyword & semantic rankings
    let mut rrf_scores: HashMap<String, (f64, FtsHit)> = HashMap::new();
    let k = 60.0f64;

    // Deduplicate keyword hits by (doc_path, heading) preserving top score
    let mut kw_seen = std::collections::HashSet::new();
    let mut kw_rank = 0usize;
    for hit in keyword_hits {
        let key = format!("{}::{}", hit.doc_path, hit.heading);
        if kw_seen.insert(key.clone()) {
            let add = 1.0 / (k + (kw_rank as f64) + 1.0);
            kw_rank += 1;
            rrf_scores
                .entry(hit.doc_path.clone())
                .and_modify(|(s, _)| *s += add)
                .or_insert((add, hit));
        }
    }

    let mut sem_seen = std::collections::HashSet::new();
    let mut sem_rank = 0usize;
    for hit in semantic_hits {
        if sem_seen.insert(hit.doc_path.clone()) {
            let add = 1.0 / (k + (sem_rank as f64) + 1.0);
            sem_rank += 1;
            rrf_scores
                .entry(hit.doc_path.clone())
                .and_modify(|(s, existing)| {
                    *s += add;
                    if existing.content.len() < hit.content.len() {
                        *existing = hit.clone();
                    }
                })
                .or_insert((add, hit));
        }
    }

    let graph = load_graph(vault_dir).unwrap_or(crate::core::vault::GraphData {
        generated_at: String::new(),
        nodes: Vec::new(),
    });
    let backlink_lookup: HashMap<String, Vec<String>> = graph
        .nodes
        .into_iter()
        .map(|n| (n.path, n.backlinks))
        .collect();

    let mut combined: Vec<(f64, FtsHit)> = rrf_scores.into_values().collect();
    combined.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let out = combined
        .into_iter()
        .take(limit)
        .map(|(score, hit)| {
            let snippet = truncate_chars(&hit.content, 360);
            let backlinks = backlink_lookup
                .get(&hit.doc_path)
                .cloned()
                .unwrap_or_default();
            SearchHit {
                path: hit.doc_path,
                doc_type: hit.doc_type,
                title: hit.title,
                heading: hit.heading,
                page_anchor: hit.page_anchor,
                snippet,
                score,
                backlinks,
            }
        })
        .collect();

    Ok(out)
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

    let docs = db.list_documents()?;
    let bounties = parse_open_questions(vault_dir).unwrap_or_default();

    let mut topic_peers: BTreeMap<String, (String, HashMap<String, (Vec<String>, String)>)> =
        BTreeMap::new();

    let filter_lower = topic_filter.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());

    for doc in &docs {
        if !doc.path.starts_with("wiki/concepts/") && !doc.path.starts_with("wiki/topics/") {
            continue;
        }
        if doc.updated_at.as_str() < cutoff.as_str() {
            continue;
        }
        if let Some(ref flt) = filter_lower {
            let hay = format!("{} {} {}", doc.title, doc.summary, doc.tags_json).to_lowercase();
            if !hay.contains(flt) {
                continue;
            }
        }

        let contributors: Vec<String> = serde_json::from_str(&doc.contributors_json).unwrap_or_default();
        if contributors.is_empty() {
            continue;
        }
        let entry = topic_peers
            .entry(doc.title.clone())
            .or_insert_with(|| (doc.path.clone(), HashMap::new()));
        for c in contributors {
            let peer = entry.1.entry(c).or_insert_with(|| (Vec::new(), doc.updated_at.clone()));
            if !doc.summary.is_empty() {
                peer.0.push(truncate_chars(&doc.summary, 90));
            }
            if doc.updated_at > peer.1 {
                peer.1 = doc.updated_at.clone();
            }
        }
    }

    // Also include recent raw submissions & bounties grouped cleanly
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

    // Include recent raw submissions grouped by tags/date if no wiki concept matched yet
    for doc in &docs {
        if !doc.path.starts_with("raw/") || doc.updated_at.as_str() < cutoff.as_str() {
            continue;
        }
        if let Some(ref flt) = filter_lower {
            if !doc.title.to_lowercase().contains(flt) && !doc.summary.to_lowercase().contains(flt) {
                continue;
            }
        }
        let contributors: Vec<String> = serde_json::from_str(&doc.contributors_json).unwrap_or_default();
        if let Some(author) = contributors.first() {
            let tags: Vec<String> = serde_json::from_str(&doc.tags_json).unwrap_or_default();
            let topic_key = tags.first().cloned().unwrap_or_else(|| doc.title.clone());
            let entry = topic_peers
                .entry(topic_key)
                .or_insert_with(|| (doc.path.clone(), HashMap::new()));
            let p = entry
                .1
                .entry(author.clone())
                .or_insert_with(|| (Vec::new(), doc.updated_at.clone()));
            p.0.push(format!("投递《{}》", doc.title));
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

    // Prioritize topics with multiple peers studying together!
    result.sort_by(|a, b| b.peers.len().cmp(&a.peers.len()).then(a.topic.cmp(&b.topic)));
    Ok(result)
}

pub fn find_recent_duplicate_candidates(db: &Db, threshold: f64) -> Result<Vec<(String, String, f64)>> {
    let chunks = db.fetch_vector_chunks(Some("wiki/concepts/"))?;
    let mut doc_vecs: HashMap<String, Vec<f32>> = HashMap::new();
    for ch in chunks {
        doc_vecs.entry(ch.doc_path).or_insert(ch.embedding);
    }
    let paths: Vec<String> = doc_vecs.keys().cloned().collect();
    let mut pairs = Vec::new();
    for i in 0..paths.len() {
        for j in (i + 1)..paths.len() {
            let a = &doc_vecs[&paths[i]];
            let b = &doc_vecs[&paths[j]];
            let sim = cosine_similarity(a, b);
            if sim >= threshold {
                pairs.push((paths[i].clone(), paths[j].clone(), sim));
            }
        }
    }
    pairs.sort_by(|x, y| y.2.partial_cmp(&x.2).unwrap_or(std::cmp::Ordering::Equal));
    Ok(pairs)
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

pub fn parse_rfc3339_date(ts: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(ts).ok().map(|dt| dt.with_timezone(&Utc))
}
