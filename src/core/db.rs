use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberRecord {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub light_color: String,
    pub dark_color: String,
    pub token_hash: String,
    pub revoked: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub kind: String,
    pub member_id: String,
    pub status: String,
    pub payload_json: String,
    pub result_json: Option<String>,
    pub commit_hash: Option<String>,
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct WikiNodeInput {
    pub slug: String,
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub sources: Vec<String>,
    pub citations: Vec<String>,
    pub contributors: Vec<String>,
    pub updated: String,
    pub body: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiNodeRow {
    pub slug: String,
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub sources: Vec<String>,
    pub citations: Vec<String>,
    pub contributors: Vec<String>,
    pub updated: String,
    pub body: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiDirEntry {
    pub slug: String,
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub contributors: Vec<String>,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiGap {
    pub slug: String,
    pub referenced_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiSearchHit {
    pub slug: String,
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub backlinks: Vec<String>,
    pub contributors: Vec<String>,
    pub sources_count: usize,
    pub updated: String,
    pub snippet: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberFocus {
    pub member_id: String,
    pub kind: String,
    pub target: String,
    pub rev: i64,
    pub updated_at: String,
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open SQLite DB at {}", path.display()))?;
        Self::init_conn(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init_conn(conn)
    }

    fn init_conn(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA busy_timeout = 5000;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS members (
                id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'member',
                light_color TEXT NOT NULL,
                dark_color TEXT NOT NULL,
                token_hash TEXT NOT NULL,
                revoked INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                member_id TEXT NOT NULL,
                status TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                result_json TEXT,
                commit_hash TEXT,
                error_message TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_jobs_status_created ON jobs(status, created_at);

            CREATE TABLE IF NOT EXISTS rate_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                member_id TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_rate_member_ts ON rate_events(member_id, created_at);

            CREATE TABLE IF NOT EXISTS wiki_nodes (
                slug TEXT PRIMARY KEY,
                path TEXT NOT NULL,
                title TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                links_json TEXT NOT NULL,
                sources_json TEXT NOT NULL,
                citations_json TEXT NOT NULL,
                contributors_json TEXT NOT NULL,
                updated TEXT NOT NULL,
                body TEXT NOT NULL,
                content_hash TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS wiki_tags (
                slug TEXT NOT NULL REFERENCES wiki_nodes(slug) ON DELETE CASCADE,
                tag TEXT NOT NULL,
                tag_lower TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_wiki_tags_lower ON wiki_tags(tag_lower);

            CREATE TABLE IF NOT EXISTS wiki_edges (
                from_slug TEXT NOT NULL REFERENCES wiki_nodes(slug) ON DELETE CASCADE,
                to_slug TEXT NOT NULL,
                PRIMARY KEY (from_slug, to_slug)
            );
            CREATE INDEX IF NOT EXISTS idx_wiki_edges_to ON wiki_edges(to_slug);

            CREATE TABLE IF NOT EXISTS wiki_sources (
                slug TEXT NOT NULL REFERENCES wiki_nodes(slug) ON DELETE CASCADE,
                raw_path TEXT NOT NULL,
                member_id TEXT NOT NULL,
                PRIMARY KEY (slug, raw_path)
            );
            CREATE INDEX IF NOT EXISTS idx_wiki_sources_raw ON wiki_sources(raw_path);

            CREATE VIRTUAL TABLE IF NOT EXISTS wiki_fts_en USING fts5(
                slug UNINDEXED,
                title,
                tags,
                body,
                tokenize = 'unicode61'
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS wiki_fts_cjk USING fts5(
                slug UNINDEXED,
                title,
                tags,
                body,
                tokenize = 'trigram'
            );

            CREATE TABLE IF NOT EXISTS member_focus (
                member_id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                target TEXT NOT NULL,
                rev INTEGER NOT NULL DEFAULT 1,
                updated_at TEXT NOT NULL
            );
            ",
        )?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn upsert_member(&self, member: &MemberRecord) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO members (id, display_name, role, light_color, dark_color, token_hash, revoked, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               display_name = excluded.display_name,
               role = excluded.role,
               light_color = excluded.light_color,
               dark_color = excluded.dark_color,
               token_hash = excluded.token_hash,
               revoked = excluded.revoked",
            params![
                member.id,
                member.display_name,
                member.role,
                member.light_color,
                member.dark_color,
                member.token_hash,
                if member.revoked { 1 } else { 0 },
                member.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_members(&self) -> Result<Vec<MemberRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, display_name, role, light_color, dark_color, token_hash, revoked, created_at
             FROM members ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(MemberRecord {
                id: row.get(0)?,
                display_name: row.get(1)?,
                role: row.get(2)?,
                light_color: row.get(3)?,
                dark_color: row.get(4)?,
                token_hash: row.get(5)?,
                revoked: row.get::<_, i64>(6)? != 0,
                created_at: row.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_member(&self, id: &str) -> Result<Option<MemberRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, display_name, role, light_color, dark_color, token_hash, revoked, created_at
             FROM members WHERE id = ?1",
        )?;
        let res = stmt
            .query_row([id], |row| {
                Ok(MemberRecord {
                    id: row.get(0)?,
                    display_name: row.get(1)?,
                    role: row.get(2)?,
                    light_color: row.get(3)?,
                    dark_color: row.get(4)?,
                    token_hash: row.get(5)?,
                    revoked: row.get::<_, i64>(6)? != 0,
                    created_at: row.get(7)?,
                })
            })
            .optional()?;
        Ok(res)
    }

    pub fn revoke_member(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let affected = conn.execute("UPDATE members SET revoked = 1 WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    pub fn record_commit_receipt(
        &self,
        id: &str,
        kind: &str,
        member_id: &str,
        summary: &str,
        commit_hash: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO jobs (id, kind, member_id, status, payload_json, result_json, commit_hash, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'done', ?4, ?4, ?5, ?6, ?6)",
            params![id, kind, member_id, summary, commit_hash, now],
        )?;
        Ok(())
    }

    pub fn mark_job_reverted(&self, id: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE jobs SET status = 'reverted', updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn get_job(&self, id: &str) -> Result<Option<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let res = conn
            .query_row(
                "SELECT id, kind, member_id, status, payload_json, result_json, commit_hash, error_message, created_at, updated_at
                 FROM jobs WHERE id = ?1",
                [id],
                |r| {
                    Ok(JobRecord {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        member_id: r.get(2)?,
                        status: r.get(3)?,
                        payload_json: r.get(4)?,
                        result_json: r.get(5)?,
                        commit_hash: r.get(6)?,
                        error_message: r.get(7)?,
                        created_at: r.get(8)?,
                        updated_at: r.get(9)?,
                    })
                },
            )
            .optional()?;
        Ok(res)
    }

    pub fn find_job_by_commit(&self, hash: &str) -> Result<Option<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let pattern = format!("{hash}%");
        let res = conn
            .query_row(
                "SELECT id, kind, member_id, status, payload_json, result_json, commit_hash, error_message, created_at, updated_at
                 FROM jobs WHERE commit_hash LIKE ?1 ORDER BY updated_at DESC LIMIT 1",
                [pattern],
                |r| {
                    Ok(JobRecord {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        member_id: r.get(2)?,
                        status: r.get(3)?,
                        payload_json: r.get(4)?,
                        result_json: r.get(5)?,
                        commit_hash: r.get(6)?,
                        error_message: r.get(7)?,
                        created_at: r.get(8)?,
                        updated_at: r.get(9)?,
                    })
                },
            )
            .optional()?;
        Ok(res)
    }

    pub fn list_recent_jobs(&self, limit: usize) -> Result<Vec<JobRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, kind, member_id, status, payload_json, result_json, commit_hash, error_message, created_at, updated_at
             FROM jobs ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(JobRecord {
                id: r.get(0)?,
                kind: r.get(1)?,
                member_id: r.get(2)?,
                status: r.get(3)?,
                payload_json: r.get(4)?,
                result_json: r.get(5)?,
                commit_hash: r.get(6)?,
                error_message: r.get(7)?,
                created_at: r.get(8)?,
                updated_at: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn replace_wiki_graph_index(&self, nodes: &[WikiNodeInput]) -> Result<usize> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;

        tx.execute("DELETE FROM wiki_fts_en", [])?;
        tx.execute("DELETE FROM wiki_fts_cjk", [])?;
        tx.execute("DELETE FROM wiki_edges", [])?;
        tx.execute("DELETE FROM wiki_tags", [])?;
        tx.execute("DELETE FROM wiki_sources", [])?;
        tx.execute("DELETE FROM wiki_nodes", [])?;

        let mut count = 0usize;
        for node in nodes {
            let tags_json = serde_json::to_string(&node.tags)?;
            let links_json = serde_json::to_string(&node.links)?;
            let sources_json = serde_json::to_string(&node.sources)?;
            let citations_json = serde_json::to_string(&node.citations)?;
            let contributors_json = serde_json::to_string(&node.contributors)?;

            tx.execute(
                "INSERT INTO wiki_nodes (
                    slug, path, title, tags_json, links_json, sources_json,
                    citations_json, contributors_json, updated, body, content_hash
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    node.slug,
                    node.path,
                    node.title,
                    tags_json,
                    links_json,
                    sources_json,
                    citations_json,
                    contributors_json,
                    node.updated,
                    node.body,
                    node.content_hash
                ],
            )?;

            for tag in &node.tags {
                let clean = tag.trim();
                if !clean.is_empty() {
                    tx.execute(
                        "INSERT INTO wiki_tags (slug, tag, tag_lower) VALUES (?1, ?2, ?3)",
                        params![node.slug, clean, clean.to_lowercase()],
                    )?;
                }
            }

            let mut seen_edges: BTreeSet<String> = BTreeSet::new();
            for link in &node.links {
                let clean = link.trim();
                if !clean.is_empty() && clean != node.slug && seen_edges.insert(clean.to_string()) {
                    tx.execute(
                        "INSERT INTO wiki_edges (from_slug, to_slug) VALUES (?1, ?2)",
                        params![node.slug, clean],
                    )?;
                }
            }

            let mut seen_sources: BTreeSet<String> = BTreeSet::new();
            for src in &node.sources {
                let clean = src.trim();
                if !clean.is_empty() && seen_sources.insert(clean.to_string()) {
                    let member_id = extract_member_from_raw_path(clean).unwrap_or_default();
                    tx.execute(
                        "INSERT INTO wiki_sources (slug, raw_path, member_id) VALUES (?1, ?2, ?3)",
                        params![node.slug, clean, member_id],
                    )?;
                }
            }

            let tags_joined = node.tags.join(" ");
            tx.execute(
                "INSERT INTO wiki_fts_en (slug, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
                params![node.slug, node.title, tags_joined, node.body],
            )?;
            tx.execute(
                "INSERT INTO wiki_fts_cjk (slug, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
                params![node.slug, node.title, tags_joined, node.body],
            )?;

            count += 1;
        }

        tx.commit()?;
        Ok(count)
    }

    pub fn list_wiki_nodes(&self) -> Result<Vec<WikiNodeRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT slug, path, title, tags_json, links_json, sources_json, citations_json,
                    contributors_json, updated, body, content_hash
             FROM wiki_nodes ORDER BY updated DESC, slug ASC",
        )?;
        let rows = stmt.query_map([], map_wiki_node_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_wiki_directory(&self) -> Result<Vec<WikiDirEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT slug, path, title, tags_json, contributors_json, updated
             FROM wiki_nodes ORDER BY slug ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let tags_json: String = r.get(3)?;
            let contrib_json: String = r.get(4)?;
            Ok(WikiDirEntry {
                slug: r.get(0)?,
                path: r.get(1)?,
                title: r.get(2)?,
                tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                contributors: serde_json::from_str(&contrib_json).unwrap_or_default(),
                updated: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_wiki_node(&self, slug: &str) -> Result<Option<WikiNodeRow>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT slug, path, title, tags_json, links_json, sources_json, citations_json,
                    contributors_json, updated, body, content_hash
             FROM wiki_nodes WHERE LOWER(slug) = LOWER(?1) LIMIT 1",
            [slug],
            map_wiki_node_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_wiki_neighbors(&self, slug: &str) -> Result<(Vec<String>, Vec<String>)> {
        let conn = self.conn.lock().unwrap();
        let mut links_stmt = conn
            .prepare("SELECT to_slug FROM wiki_edges WHERE LOWER(from_slug) = LOWER(?1) ORDER BY to_slug ASC")?;
        let links: Vec<String> = links_stmt
            .query_map([slug], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut back_stmt = conn
            .prepare("SELECT from_slug FROM wiki_edges WHERE LOWER(to_slug) = LOWER(?1) ORDER BY from_slug ASC")?;
        let backlinks: Vec<String> = back_stmt
            .query_map([slug], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok((links, backlinks))
    }

    pub fn find_wiki_gaps(&self) -> Result<Vec<WikiGap>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT e.to_slug, e.from_slug
             FROM wiki_edges e
             LEFT JOIN wiki_nodes n ON LOWER(n.slug) = LOWER(e.to_slug)
             WHERE n.slug IS NULL
             ORDER BY e.to_slug ASC, e.from_slug ASC",
        )?;
        let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (to_slug, from_slug) = row?;
            let entry = grouped.entry(to_slug).or_default();
            if !entry.contains(&from_slug) {
                entry.push(from_slug);
            }
        }
        Ok(grouped
            .into_iter()
            .map(|(slug, referenced_by)| WikiGap { slug, referenced_by })
            .collect())
    }

    pub fn find_wiki_slugs_for_raw(&self, raw_path: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT slug FROM wiki_sources WHERE raw_path = ?1 ORDER BY slug ASC")?;
        let slugs = stmt
            .query_map([raw_path], |r| r.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(slugs)
    }

    pub fn search_wiki_terms(&self, queries: &[String], limit: usize) -> Result<Vec<WikiSearchHit>> {
        let cleaned_terms: Vec<String> = queries
            .iter()
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty())
            .collect();
        if cleaned_terms.is_empty() {
            return Ok(Vec::new());
        }

        let conn = self.conn.lock().unwrap();
        let mut scores: HashMap<String, f64> = HashMap::new();
        let mut first_matched_term: HashMap<String, String> = HashMap::new();

        for term in &cleaned_terms {
            let term_lower = term.to_lowercase();
            let mut term_scores: HashMap<String, f64> = HashMap::new();

            // 1. YAML tags match (highest weight)
            {
                let mut stmt = conn.prepare("SELECT slug, tag_lower FROM wiki_tags")?;
                let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (slug, tag_lower) = row?;
                    if tag_lower == term_lower {
                        let e = term_scores.entry(slug).or_insert(0.0);
                        if 8.0 > *e {
                            *e = 8.0;
                        }
                    } else if tag_lower.contains(&term_lower) || (term_lower.chars().count() >= 3 && term_lower.contains(&tag_lower)) {
                        let e = term_scores.entry(slug).or_insert(0.0);
                        if 4.5 > *e {
                            *e = 4.5;
                        }
                    }
                }
            }

            // 2. Slug & Title match
            {
                let mut stmt = conn.prepare("SELECT slug, title FROM wiki_nodes")?;
                let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (slug, title) = row?;
                    let slug_l = slug.to_lowercase();
                    let title_l = title.to_lowercase();
                    if slug_l == term_lower || title_l == term_lower {
                        let e = term_scores.entry(slug).or_insert(0.0);
                        if 7.0 > *e {
                            *e = 7.0;
                        }
                    } else if slug_l.contains(&term_lower) || title_l.contains(&term_lower) {
                        let e = term_scores.entry(slug).or_insert(0.0);
                        if 5.0 > *e {
                            *e = 5.0;
                        }
                    }
                }
            }

            // 3. FTS5 English (unicode61)
            if let Some(fts_q) = build_en_fts_query(term) {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT slug, -bm25(wiki_fts_en) AS s FROM wiki_fts_en WHERE wiki_fts_en MATCH ?1 ORDER BY s DESC LIMIT 30",
                ) {
                    if let Ok(rows) = stmt.query_map([fts_q], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))) {
                        for row in rows.flatten() {
                            let bonus = 2.0 + row.1.max(0.0).min(4.0);
                            let e = term_scores.entry(row.0).or_insert(0.0);
                            *e += bonus;
                        }
                    }
                }
            }

            // 4. FTS5 CJK trigram (>=3 chars) or LIKE fallback (1-2 chars)
            if term.chars().count() >= 3 {
                let escaped = format!("\"{}\"", term.replace('"', "\"\""));
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT slug, -bm25(wiki_fts_cjk) AS s FROM wiki_fts_cjk WHERE wiki_fts_cjk MATCH ?1 ORDER BY s DESC LIMIT 30",
                ) {
                    if let Ok(rows) = stmt.query_map([escaped], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))) {
                        for row in rows.flatten() {
                            let bonus = 2.5 + row.1.max(0.0).min(4.0);
                            let e = term_scores.entry(row.0).or_insert(0.0);
                            *e += bonus;
                        }
                    }
                }
            } else {
                let pat = format!("%{}%", term.replace('%', "\\%").replace('_', "\\_"));
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT slug FROM wiki_nodes WHERE title LIKE ?1 ESCAPE '\\' OR tags_json LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\' LIMIT 30",
                ) {
                    if let Ok(rows) = stmt.query_map([pat], |r| r.get::<_, String>(0)) {
                        for slug in rows.flatten() {
                            let e = term_scores.entry(slug).or_insert(0.0);
                            *e += 2.5;
                        }
                    }
                }
            }

            for (slug, sc) in term_scores {
                if sc > 0.0 {
                    *scores.entry(slug.clone()).or_insert(0.0) += sc;
                    first_matched_term.entry(slug).or_insert_with(|| term.clone());
                }
            }
        }

        if scores.is_empty() {
            return Ok(Vec::new());
        }

        let mut ranked: Vec<(String, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
        ranked.truncate(limit);

        let mut out = Vec::with_capacity(ranked.len());
        for (slug, score) in ranked {
            if let Some(node) = conn
                .query_row(
                    "SELECT slug, path, title, tags_json, links_json, sources_json, citations_json,
                            contributors_json, updated, body, content_hash
                     FROM wiki_nodes WHERE slug = ?1",
                    [&slug],
                    map_wiki_node_row,
                )
                .optional()?
            {
                let mut links_stmt = conn.prepare(
                    "SELECT to_slug FROM wiki_edges WHERE from_slug = ?1 ORDER BY to_slug ASC",
                )?;
                let links: Vec<String> = links_stmt
                    .query_map([&slug], |r| r.get(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;

                let mut back_stmt = conn.prepare(
                    "SELECT from_slug FROM wiki_edges WHERE LOWER(to_slug) = LOWER(?1) ORDER BY from_slug ASC",
                )?;
                let backlinks: Vec<String> = back_stmt
                    .query_map([&slug], |r| r.get(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;

                let hint = first_matched_term
                    .get(&slug)
                    .map(String::as_str)
                    .unwrap_or("");
                let snippet = build_excerpt(&node.body, hint, 220);

                out.push(WikiSearchHit {
                    slug: node.slug,
                    path: node.path,
                    title: node.title,
                    tags: node.tags,
                    links,
                    backlinks,
                    contributors: node.contributors,
                    sources_count: node.sources.len(),
                    updated: node.updated,
                    snippet,
                    score,
                });
            }
        }

        Ok(out)
    }

    pub fn set_member_focus(&self, member_id: &str, kind: &str, target: &str) -> Result<MemberFocus> {
        let now = Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO member_focus (member_id, kind, target, rev, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT(member_id) DO UPDATE SET
               kind = excluded.kind,
               target = excluded.target,
               rev = member_focus.rev + 1,
               updated_at = excluded.updated_at",
            params![member_id, kind, target, now],
        )?;
        let focus = tx.query_row(
            "SELECT member_id, kind, target, rev, updated_at FROM member_focus WHERE member_id = ?1",
            [member_id],
            |r| {
                Ok(MemberFocus {
                    member_id: r.get(0)?,
                    kind: r.get(1)?,
                    target: r.get(2)?,
                    rev: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            },
        )?;
        tx.commit()?;
        Ok(focus)
    }

    pub fn get_member_focus(&self, member_id: &str) -> Result<Option<MemberFocus>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT member_id, kind, target, rev, updated_at FROM member_focus WHERE member_id = ?1",
            [member_id],
            |r| {
                Ok(MemberFocus {
                    member_id: r.get(0)?,
                    kind: r.get(1)?,
                    target: r.get(2)?,
                    rev: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn check_and_record_rate_limit(&self, member_id: &str, max_per_hour: usize) -> Result<bool> {
        let now = Utc::now().timestamp();
        let cutoff = now - 3600;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM rate_events WHERE created_at < ?1", [cutoff])?;
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM rate_events WHERE member_id = ?1 AND created_at >= ?2",
            params![member_id, cutoff],
            |r| r.get(0),
        )?;
        if (count as usize) >= max_per_hour {
            tx.commit()?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO rate_events (member_id, created_at) VALUES (?1, ?2)",
            params![member_id, now],
        )?;
        tx.commit()?;
        Ok(true)
    }
}

fn map_wiki_node_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<WikiNodeRow> {
    let tags_json: String = r.get(3)?;
    let links_json: String = r.get(4)?;
    let sources_json: String = r.get(5)?;
    let citations_json: String = r.get(6)?;
    let contributors_json: String = r.get(7)?;
    Ok(WikiNodeRow {
        slug: r.get(0)?,
        path: r.get(1)?,
        title: r.get(2)?,
        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
        links: serde_json::from_str(&links_json).unwrap_or_default(),
        sources: serde_json::from_str(&sources_json).unwrap_or_default(),
        citations: serde_json::from_str(&citations_json).unwrap_or_default(),
        contributors: serde_json::from_str(&contributors_json).unwrap_or_default(),
        updated: r.get(8)?,
        body: r.get(9)?,
        content_hash: r.get(10)?,
    })
}

fn extract_member_from_raw_path(rel_path: &str) -> Option<String> {
    let rest = rel_path.strip_prefix("raw/")?;
    let member = rest.split('/').next()?.trim();
    if member.is_empty() {
        None
    } else {
        Some(member.to_string())
    }
}

fn build_en_fts_query(query: &str) -> Option<String> {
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

fn build_excerpt(body: &str, needle: &str, max_chars: usize) -> String {
    let clean_body = body.trim();
    if clean_body.is_empty() {
        return String::new();
    }
    if !needle.is_empty() {
        let body_lower = clean_body.to_lowercase();
        let needle_lower = needle.to_lowercase();
        if let Some(byte_pos) = body_lower.find(&needle_lower) {
            let char_idx = body_lower[..byte_pos].chars().count();
            let start_char = char_idx.saturating_sub(45);
            let excerpt: String = clean_body
                .chars()
                .skip(start_char)
                .take(max_chars)
                .collect();
            let prefix = if start_char > 0 { "…" } else { "" };
            let suffix = if clean_body.chars().count() > start_char + max_chars {
                "…"
            } else {
                ""
            };
            return format!("{prefix}{}{suffix}", excerpt.replace('\n', " "));
        }
    }
    let taken: String = clean_body.chars().take(max_chars).collect();
    let suffix = if clean_body.chars().count() > max_chars {
        "…"
    } else {
        ""
    };
    format!("{}{suffix}", taken.replace('\n', " "))
}
