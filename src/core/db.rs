use super::lookup::{exercises, fold, Exercise, Filter};
use anyhow::{ensure, Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

#[derive(Serialize)]
pub(crate) struct WriteWindow {
    pub remaining: usize,
    pub next_in_seconds: Option<i64>,
}

impl WriteWindow {
    pub(crate) fn retry_after(&self) -> Option<i64> {
        (self.remaining == 0).then_some(self.next_in_seconds.unwrap_or(3601))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberRecord {
    pub id: String,
    pub display_name: String,
    pub role: String,
    pub light_color: String,
    pub dark_color: String,
    #[serde(skip)]
    pub token_hash: String,
    pub revoked: bool,
    pub created_at: String,
    #[serde(skip)]
    pub client_version: Option<String>,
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

pub type WikiNodeInput = WikiNodeRow;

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
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub matched_citations: Vec<String>,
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
    pub(super) conn: Arc<Mutex<Connection>>,
    // An indexed but empty vault is ready too. Never persist this hint:
    // a process restart still checks the files and repairs the index.
    wiki_ready: Arc<AtomicBool>,
}

fn has_wiki_nodes(conn: &Connection) -> Result<bool> {
    Ok(
        conn.query_row("SELECT EXISTS(SELECT 1 FROM wiki_nodes)", [], |row| {
            row.get(0)
        })?,
    )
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

            CREATE TABLE IF NOT EXISTS member_invitations (
                member_id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                invite_hash TEXT NOT NULL UNIQUE,
                expires_at INTEGER NOT NULL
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
            CREATE INDEX IF NOT EXISTS idx_jobs_created ON jobs(created_at);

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

            CREATE INDEX IF NOT EXISTS idx_wiki_nodes_slug_lower ON wiki_nodes(LOWER(slug));
            CREATE INDEX IF NOT EXISTS idx_wiki_names ON wiki_nodes(slug, title);
            CREATE TABLE IF NOT EXISTS wiki_names (
              docid INTEGER PRIMARY KEY, slug TEXT UNIQUE REFERENCES wiki_nodes(slug) ON DELETE CASCADE,
              slug_key TEXT NOT NULL,title_key TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS wiki_exercises (
              slug TEXT NOT NULL REFERENCES wiki_nodes(slug) ON DELETE CASCADE, number TEXT NOT NULL, citation TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_wiki_exercise_number ON wiki_exercises(number);
            CREATE INDEX IF NOT EXISTS idx_wiki_exercise_slug ON wiki_exercises(slug);
            CREATE TABLE IF NOT EXISTS wiki_gap_edges (
              target TEXT NOT NULL,source TEXT NOT NULL, PRIMARY KEY(target,source)
            ) WITHOUT ROWID;

            CREATE TABLE IF NOT EXISTS wiki_tags (
                slug TEXT NOT NULL REFERENCES wiki_nodes(slug) ON DELETE CASCADE,
                tag TEXT NOT NULL,
                tag_lower TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_wiki_tags_lower ON wiki_tags(tag_lower);
            CREATE INDEX IF NOT EXISTS idx_wiki_tag_slug ON wiki_tags(slug);

            CREATE TABLE IF NOT EXISTS wiki_edges (
                from_slug TEXT NOT NULL REFERENCES wiki_nodes(slug) ON DELETE CASCADE,
                to_slug TEXT NOT NULL,
                PRIMARY KEY (from_slug, to_slug)
            );
            CREATE INDEX IF NOT EXISTS idx_wiki_edges_to ON wiki_edges(to_slug);
            CREATE INDEX IF NOT EXISTS idx_wiki_edges_from_lower ON wiki_edges(LOWER(from_slug), to_slug);
            CREATE INDEX IF NOT EXISTS idx_wiki_edges_to_lower ON wiki_edges(LOWER(to_slug), from_slug);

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

        super::live::migrate(&conn)?;
        super::service::migrate_notebook(&conn)?;
        super::members::migrate(&conn)?;
        super::devices::migrate(&conn)?;
        super::online::migrate(&conn)?;
        let migrate = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM wiki_nodes n
            LEFT JOIN wiki_names d ON n.slug=d.slug WHERE d.slug IS NULL)",
            [],
            |r| r.get::<_, bool>(0),
        )?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            wiki_ready: Arc::default(),
        };
        if migrate {
            db.replace_wiki_graph_index(&db.list_wiki_nodes()?)?;
        }
        Ok(db)
    }

    /// New accounts and invitations never replace an existing identity,
    /// including a revoked one. A CLI token rotation is a separate operation.
    pub fn insert_member(&self, member: &MemberRecord) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        insert_member(&tx, member)?;
        tx.execute(
            "DELETE FROM member_invitations WHERE member_id = ?1",
            [&member.id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn rotate_token(&self, id: &str, token_hash: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.execute(
                "UPDATE members SET token_hash=?1, revoked=0 WHERE id=?2",
                [token_hash, id]
            )? == 1,
            "没有找到要更新的成员"
        );
        tx.execute("DELETE FROM member_invitations WHERE member_id=?1", [id])?;
        tx.execute("UPDATE member_activity SET client=NULL,version=NULL,last_seen=NULL,activated_at=NULL WHERE member_id=?1",[id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_members(&self) -> Result<Vec<MemberRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare_cached(
            "SELECT id, display_name, role, light_color, dark_color, token_hash, revoked, created_at
             FROM members ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_member)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_member(&self, id: &str) -> Result<Option<MemberRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare_cached(
            "SELECT id, display_name, role, light_color, dark_color, token_hash, revoked, created_at
             FROM members WHERE id = ?1",
        )?;
        Ok(stmt.query_row([id], map_member).optional()?)
    }

    pub fn revoke_member(&self, id: &str) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let cancelled = tx.execute("DELETE FROM member_invitations WHERE member_id = ?1", [id])?;
        let affected = tx.execute("UPDATE members SET revoked = 1 WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(affected + cancelled > 0)
    }

    pub(super) fn issue_invitation(
        &self,
        id: &str,
        name: &str,
        hash: &str,
        expires: i64,
        kind: &str,
    ) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = tx
            .query_row("SELECT role,revoked FROM members WHERE id=?1", [id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            })
            .optional()?;
        match (kind, current) {
            ("join", None) => (),
            ("join", Some(_)) => {
                anyhow::bail!("该 ID 已有账号，请在成员列表中选择重新邀请或恢复。")
            }
            ("replace", Some((role, false))) | ("restore", Some((role, true)))
                if role == "member" => {}
            _ => anyhow::bail!(
                "无法操作该账号，请刷新列表并确认成员状态。管理员账号须在服务器管理。"
            ),
        }
        // Delete + insert also invalidates all browser/device tickets for the old link.
        tx.execute(
            "DELETE FROM member_invitations WHERE expires_at<=?1 OR member_id=?2",
            params![Utc::now().timestamp(), id],
        )?;
        tx.execute(
            "INSERT INTO member_invitations(member_id,display_name,invite_hash,expires_at,kind)
            VALUES (?1,?2,?3,?4,?5)",
            params![id, name, hash, expires, kind],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn cancel_invitation(&self, id: &str, hash: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "DELETE FROM member_invitations WHERE member_id=?1 AND invite_hash=?2",
            [id, hash],
        )? == 1)
    }

    pub(super) fn pending_invitation(&self, hash: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare_cached(
            "SELECT member_id FROM member_invitations WHERE invite_hash=?1 AND expires_at>?2",
        )?;
        Ok(stmt
            .query_row(params![hash, Utc::now().timestamp()], |row| row.get(0))
            .optional()?)
    }

    /// Serialize with CLI writes as well as parallel HTTP installations.
    /// A failed credential change rolls back the invitation and its device grants.
    pub(super) fn redeem_invitation(
        &self,
        hash: &str,
        make: impl FnOnce(String, String, usize) -> MemberRecord,
    ) -> Result<Option<String>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let invite = tx
            .query_row(
                "DELETE FROM member_invitations WHERE invite_hash=?1 AND expires_at>?2
            RETURNING member_id,display_name,kind",
                params![hash, Utc::now().timestamp()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, name, kind)) = invite else {
            return Ok(None);
        };
        let count = tx.query_row("SELECT COUNT(*) FROM members", [], |row| row.get(0))?;
        let member = make(id, name, count);
        if kind == "join" {
            insert_member(&tx, &member)?;
        } else if tx.execute(
            "UPDATE members SET token_hash=?1,revoked=0 WHERE id=?2 AND role='member'
             AND revoked=?3 AND token_hash<>?1 AND NOT EXISTS (
               SELECT 1 FROM member_devices WHERE member_id=?2 AND digest=?1)",
            params![member.token_hash, member.id, kind == "restore"],
        )? != 1
        {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO member_activity(member_id,activated_at) VALUES(?1,?2)
            ON CONFLICT(member_id) DO UPDATE SET activated_at=excluded.activated_at,
            last_seen=NULL,client=NULL,version=NULL",
            params![member.id, Utc::now().timestamp()],
        )?;
        tx.commit()?;
        Ok(Some(member.id))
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
                 FROM jobs WHERE commit_hash != '' AND (commit_hash LIKE ?1 OR ?2 LIKE commit_hash || '%') ORDER BY updated_at DESC LIMIT 1",
                params![pattern,hash],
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
             FROM jobs ORDER BY created_at DESC, rowid DESC LIMIT ?1",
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

    pub(super) fn ensure_wiki_index(
        &self,
        scan: impl FnOnce() -> Vec<WikiNodeInput>,
    ) -> Result<()> {
        if self.wiki_ready.load(Ordering::Acquire) {
            return Ok(());
        }
        if !self.has_wiki_nodes()? {
            let nodes = scan();
            if !nodes.is_empty() {
                self.write_wiki_index(&nodes, true)?;
            }
        }
        self.wiki_ready.store(true, Ordering::Release);
        Ok(())
    }

    pub fn replace_wiki_graph_index(&self, nodes: &[WikiNodeInput]) -> Result<usize> {
        self.write_wiki_index(nodes, false)
    }

    fn write_wiki_index(&self, nodes: &[WikiNodeInput], bootstrap: bool) -> Result<usize> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        // An authoritative rebuild or a first submission can finish while the
        // reader scans Markdown. A cold read must never undo that newer work.
        if bootstrap && (self.wiki_ready.load(Ordering::Acquire) || has_wiki_nodes(&tx)?) {
            return Ok(0);
        }

        // Maintain stable FTS rowids across ordinary commits. A full boot
        // also repairs pre-0.5 databases whose FTS tables used implicit IDs.
        let mut saved = HashMap::new();
        let mut reset = false;
        {
            let mut stmt = tx.prepare(
                "SELECT n.slug,n.content_hash,n.path,n.links_json,n.sources_json,d.docid
                FROM wiki_nodes n LEFT JOIN wiki_names d ON n.slug=d.slug",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let Some(id) = row.get::<_, Option<i64>>(5)? else {
                    reset = true;
                    break;
                };
                saved.insert(
                    row.get::<_, String>(0)?,
                    (
                        id,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ),
                );
            }
        }
        let mut unchanged = BTreeSet::new();
        if reset {
            tx.execute_batch(
                "DELETE FROM wiki_fts_en; DELETE FROM wiki_fts_cjk; DELETE FROM wiki_nodes;",
            )?;
        } else {
            for node in nodes {
                if let Some((_, hash, path, links, sources)) = saved.get(&node.slug) {
                    if !hash.is_empty()
                        && *hash == node.content_hash
                        && *path == node.path
                        && *links == serde_json::to_string(&node.links)?
                        && *sources == serde_json::to_string(&node.sources)?
                    {
                        unchanged.insert(&node.slug);
                    }
                }
            }
            let mut en = tx.prepare("DELETE FROM wiki_fts_en WHERE rowid=?1")?;
            let mut zh = tx.prepare("DELETE FROM wiki_fts_cjk WHERE rowid=?1")?;
            let mut remove = tx.prepare("DELETE FROM wiki_nodes WHERE slug=?1")?;
            for (slug, (id, ..)) in &saved {
                if !unchanged.contains(slug) {
                    en.execute([id])?;
                    zh.execute([id])?;
                    remove.execute([slug])?;
                }
            }
        }

        {
            let mut names =
                tx.prepare("INSERT INTO wiki_names(slug,slug_key,title_key) VALUES(?1,?2,?3)")?;
            let mut citations =
                tx.prepare("INSERT INTO wiki_exercises(slug,number,citation) VALUES(?1,?2,?3)")?;
            let mut wiki_nodes = tx.prepare(
                "INSERT INTO wiki_nodes (
                    slug, path, title, tags_json, links_json, sources_json,
                    citations_json, contributors_json, updated, body, content_hash
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            let mut wiki_tags =
                tx.prepare("INSERT INTO wiki_tags (slug, tag, tag_lower) VALUES (?1, ?2, ?3)")?;
            let mut wiki_edges =
                tx.prepare("INSERT INTO wiki_edges (from_slug, to_slug) VALUES (?1, ?2)")?;
            let mut wiki_sources = tx.prepare(
                "INSERT INTO wiki_sources (slug, raw_path, member_id) VALUES (?1, ?2, ?3)",
            )?;
            let mut wiki_fts_en = tx.prepare(
                "INSERT INTO wiki_fts_en (rowid,slug,title,tags,body) VALUES (?1,?2,?3,?4,?5)",
            )?;
            let mut wiki_fts_cjk = tx.prepare(
                "INSERT INTO wiki_fts_cjk (rowid,slug,title,tags,body) VALUES (?1,?2,?3,?4,?5)",
            )?;
            for node in nodes {
                if unchanged.contains(&node.slug) {
                    continue;
                }
                let tags_json = serde_json::to_string(&node.tags)?;
                let links_json = serde_json::to_string(&node.links)?;
                let sources_json = serde_json::to_string(&node.sources)?;
                let citations_json = serde_json::to_string(&node.citations)?;
                let contributors_json = serde_json::to_string(&node.contributors)?;

                wiki_nodes.execute(params![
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
                ])?;

                names.execute(params![node.slug, fold(&node.slug), fold(&node.title)])?;
                let id = tx.last_insert_rowid();
                for citation in &node.citations {
                    for number in exercises(citation) {
                        citations.execute(params![node.slug, number, citation])?;
                    }
                }
                for tag in &node.tags {
                    let clean = tag.trim();
                    if !clean.is_empty() {
                        wiki_tags.execute(params![node.slug, clean, fold(clean)])?;
                    }
                }

                let mut seen_edges: BTreeSet<&str> = BTreeSet::new();
                for link in &node.links {
                    let clean = link.trim();
                    if !clean.is_empty() && clean != node.slug && seen_edges.insert(clean) {
                        wiki_edges.execute(params![node.slug, clean])?;
                    }
                }

                let mut seen_sources: BTreeSet<&str> = BTreeSet::new();
                for src in &node.sources {
                    let clean = src.trim();
                    if !clean.is_empty() && seen_sources.insert(clean) {
                        let member_id = extract_member_from_raw_path(clean).unwrap_or_default();
                        wiki_sources.execute(params![node.slug, clean, member_id])?;
                    }
                }

                let tags_joined = node.tags.join(" ");
                wiki_fts_en.execute(params![id, node.slug, node.title, tags_joined, node.body])?;
                // Keep the searchable aliases in trigram columns as well as
                // the original tokens in unicode61. A newline cannot occur
                // inside a folded query, so adjacent aliases cannot fuse.
                let titles = format!("{}\n{}", fold(&node.slug), fold(&node.title));
                let aliases = node
                    .tags
                    .iter()
                    .map(|s| fold(s))
                    .collect::<Vec<_>>()
                    .join("\n");
                wiki_fts_cjk.execute(params![id, node.slug, titles, aliases, node.body])?;
            }
        }
        tx.execute_batch(
            "DELETE FROM wiki_gap_edges;
            INSERT INTO wiki_gap_edges SELECT e.to_slug,e.from_slug FROM wiki_edges e
            LEFT JOIN wiki_nodes n ON LOWER(n.slug)=LOWER(e.to_slug) WHERE n.slug IS NULL;",
        )?;
        tx.commit()?;
        self.wiki_ready.store(true, Ordering::Release);
        Ok(nodes.len())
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

    pub fn has_wiki_nodes(&self) -> Result<bool> {
        has_wiki_nodes(&self.conn.lock().unwrap())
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
        let mut stmt =
            conn.prepare("SELECT target,source FROM wiki_gap_edges ORDER BY target,source")?;
        let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (to_slug, from_slug) = row?;
            // (from_slug, to_slug) is the primary key and the anti-join preserves uniqueness.
            grouped.entry(to_slug).or_default().push(from_slug);
        }
        Ok(grouped
            .into_iter()
            .map(|(slug, referenced_by)| WikiGap {
                slug,
                referenced_by,
            })
            .collect())
    }

    pub fn find_wiki_slugs_for_raw(&self, raw_path: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT slug FROM wiki_sources WHERE raw_path = ?1 ORDER BY slug ASC")?;
        let slugs = stmt
            .query_map([raw_path], |r| r.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        Ok(slugs)
    }

    pub fn search_wiki_terms(
        &self,
        queries: &[String],
        limit: usize,
    ) -> Result<Vec<WikiSearchHit>> {
        self.search_filtered(queries, limit, Filter::default())
    }

    pub fn search_filtered(
        &self,
        queries: &[String],
        limit: usize,
        filter: Filter<'_>,
    ) -> Result<Vec<WikiSearchHit>> {
        let allowed = filter.allowed(&self.conn.lock().unwrap())?;
        self.search_allowed(queries, limit, allowed.as_ref())
    }

    pub(super) fn search_allowed(
        &self,
        queries: &[String],
        limit: usize,
        allowed: Option<&HashSet<String>>,
    ) -> Result<Vec<WikiSearchHit>> {
        let start = std::time::Instant::now();
        let terms: Vec<_> = queries
            .iter()
            .map(|q| q.trim())
            .filter(|q| !q.is_empty())
            .map(|term| (term, fold(term)))
            .collect();
        if terms.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        let conn = self.conn.lock().unwrap();
        let mut scores: HashMap<String, f64> = HashMap::new();
        let mut first_matched_term = HashMap::new();

        let mut matched_refs = HashMap::<String, Vec<String>>::new();
        let strict = terms.iter().any(|(t, _)| Exercise::query(t).is_some());
        for (term, term_lower) in terms {
            if strict {
                let Some(reference) = Exercise::query(term) else {
                    continue;
                };
                let mut stmt = conn
                    .prepare_cached("SELECT slug,citation FROM wiki_exercises WHERE number=?1")?;
                let mut rows = stmt.query([&reference.number])?;
                while let Some(row) = rows.next()? {
                    let citation: String = row.get(1)?;
                    if reference.matches(&citation) {
                        let slug: String = row.get(0)?;
                        *scores.entry(slug.clone()).or_default() += 30.0;
                        first_matched_term.entry(slug.clone()).or_insert(term);
                        let list = matched_refs.entry(slug).or_default();
                        if !list.contains(&citation) {
                            list.push(citation)
                        }
                    }
                }
                continue;
            }
            let mut term_scores = HashMap::<String, f64>::new();
            let mixed = mixed_parts(&term_lower);
            let trigram = term_lower.chars().nth(2).is_some();
            let escaped = format!("\"{}\"", term_lower.replace('"', "\"\""));
            if trigram {
                // Use the trigram postings instead of walking every title
                // and every tag for each alias in a multi-term query.
                let mut stmt = conn.prepare_cached(
                    "SELECT slug,title,tags FROM wiki_fts_cjk WHERE wiki_fts_cjk MATCH ?1",
                )?;
                let mut rows = stmt.query([format!("{{title tags}} : {escaped}")])?;
                while let Some(row) = rows.next()? {
                    let title: String = row.get(1)?;
                    let tags: String = row.get(2)?;
                    let score = if tags.lines().any(|s| s == term_lower) {
                        20.0
                    } else if title.lines().any(|s| s == term_lower) {
                        18.0
                    } else if title.contains(&term_lower) {
                        5.0
                    } else if tags.contains(&term_lower) {
                        4.5
                    } else {
                        continue;
                    };
                    term_scores.insert(row.get(0)?, score);
                }
                // A Chinese question may contain a complete, shorter tag.
                if mixed.is_none()
                    && term_lower
                        .chars()
                        .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
                {
                    let mut stmt = conn.prepare_cached(
                        "SELECT DISTINCT slug FROM wiki_tags WHERE instr(?1,tag_lower)>0",
                    )?;
                    for row in stmt.query_map([&term_lower], |r| r.get::<_, String>(0))? {
                        term_scores.entry(row?).or_insert(4.5);
                    }
                }
            } else {
                let mut stmt = conn.prepare_cached(
                    "SELECT slug,CASE WHEN slug_key=?1 OR title_key=?1 THEN 18 ELSE 5 END
                     FROM wiki_names WHERE instr(slug_key,?1) OR instr(title_key,?1)
                     UNION ALL
                     SELECT slug,CASE WHEN tag_lower=?1 THEN 20 ELSE 4.5 END
                     FROM wiki_tags WHERE instr(tag_lower,?1)",
                )?;
                let mut rows = stmt.query([&term_lower])?;
                while let Some(row) = rows.next()? {
                    let score = term_scores.entry(row.get(0)?).or_default();
                    *score = score.max(row.get::<_, f64>(1)?);
                }
            }

            // A filter can remove the first 30 FTS hits. Keep reading in
            // rank order until we actually have 30 eligible candidates.
            let cap = if allowed.is_some() { -1 } else { 30 };
            let include = |s: &String| allowed.is_none_or(|set| set.contains(s));
            let mut ranked_terms = |sql: &str, query: &str, base: f64| -> Result<()> {
                let mut stmt = conn.prepare_cached(sql)?;
                let mut rows = stmt.query(params![query, cap])?;
                let mut count = 0;
                while let Some(row) = rows.next()? {
                    let slug = row.get(0)?;
                    if !include(&slug) {
                        continue;
                    }
                    let bonus = base + row.get::<_, f64>(1)?.clamp(0.0, 4.0);
                    *term_scores.entry(slug).or_default() += bonus;
                    count += 1;
                    if count >= 30 {
                        break;
                    }
                }
                Ok(())
            };
            if let Some(fts_q) = build_en_fts_query(&term_lower).filter(|_| mixed.is_none()) {
                ranked_terms("SELECT slug,-bm25(wiki_fts_en) AS s FROM wiki_fts_en WHERE wiki_fts_en MATCH ?1 ORDER BY s DESC LIMIT ?2",&fts_q,2.0)?;
            }
            if trigram {
                ranked_terms("SELECT slug,-bm25(wiki_fts_cjk) AS s FROM wiki_fts_cjk WHERE wiki_fts_cjk MATCH ?1 ORDER BY s DESC LIMIT ?2",&escaped,2.5)?;
            } else {
                let (query, pattern) = if !term.bytes().any(|b| b.is_ascii_alphabetic()) {
                    ("SELECT slug,0.0 FROM wiki_nodes WHERE instr(title,?1) OR instr(tags_json,?1) OR instr(body,?1) LIMIT ?2",term.to_string())
                } else {
                    ("SELECT slug,0.0 FROM wiki_nodes WHERE title LIKE ?1 ESCAPE '\\' OR tags_json LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\' LIMIT ?2",
                    format!("%{}%",term.replace('\\',"\\\\").replace('%',"\\%").replace('_',"\\_")))
                };
                ranked_terms(query, &pattern, 2.5)?;
            }
            // A Latin name often occurs in a reference and its Chinese
            // qualifier in the text. Match every part in the same Wiki,
            // including one/two-character terms too short for FTS5 trigrams.
            if let Some(parts) = &mixed {
                // An all-short query such as "QR 分解" can use unicode61
                // postings for its Latin token instead of scanning every Wiki.
                let trigrams = parts.iter().any(|part| part.chars().nth(2).is_some());
                let (indexed, short): (Vec<&str>, Vec<&str>) =
                    parts.iter().copied().partition(|part| {
                        if trigrams {
                            part.chars().nth(2).is_some()
                        } else {
                            part.is_ascii()
                        }
                    });
                let query = indexed
                    .iter()
                    .map(|part| format!("\"{part}\""))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let table = if trigrams {
                    "wiki_fts_cjk"
                } else {
                    "wiki_fts_en"
                };
                let mut stmt = conn.prepare_cached(&format!(
                    "SELECT slug,-bm25({table}) FROM {table}
                     WHERE {table} MATCH ?1 AND NOT EXISTS (
                        SELECT 1 FROM json_each(?2) AS p WHERE
                        instr(lower(title),p.value)=0 AND instr(lower(tags),p.value)=0 AND instr(lower(body),p.value)=0
                     ) ORDER BY 2 DESC LIMIT ?3"))?;
                let mut rows = stmt.query(params![query, serde_json::to_string(&short)?, cap])?;
                let mut count = 0;
                while let Some(row) = rows.next()? {
                    let slug: String = row.get(0)?;
                    if !include(&slug) {
                        continue;
                    }
                    let score = 1.5 + row.get::<_, f64>(1)?.clamp(0.0, 2.0);
                    term_scores.entry(slug.clone()).or_insert(score);
                    first_matched_term.entry(slug).or_insert_with(|| {
                        term.split(|c: char| !c.is_ascii_alphanumeric())
                            .max_by_key(|part| part.len())
                            .unwrap_or(term)
                    });
                    count += 1;
                    if count == 30 {
                        break;
                    }
                }
            }
            if allowed.is_some() {
                term_scores.retain(|slug, _| include(slug));
            }

            // When a whole Chinese question has no literal result, rank
            // overlapping title words without treating them as verified claims.
            if term_scores.is_empty() && trigram && mixed.is_none() {
                let chars: Vec<_> = term.chars().take(160).collect();
                let pairs = chars
                    .windows(2)
                    .filter(|w| w.iter().all(|c| ('\u{3400}'..='\u{9fff}').contains(c)))
                    .map(|w| w.iter().collect::<String>())
                    .filter(|s| {
                        !matches!(
                            s.as_str(),
                            "为什"
                                | "什么"
                                | "如何"
                                | "为何"
                                | "怎么"
                                | "是否"
                                | "请问"
                                | "解释"
                                | "有关"
                                | "求解"
                        )
                    })
                    .collect::<BTreeSet<_>>();
                if !pairs.is_empty() {
                    let mut stmt = conn.prepare_cached("SELECT slug,title_key FROM wiki_names")?;
                    let mut rows = stmt.query([])?;
                    while let Some(row) = rows.next()? {
                        let title: String = row.get(1)?;
                        let n = pairs.iter().filter(|s| title.contains(s.as_str())).count();
                        if n > 0 {
                            term_scores.insert(row.get(0)?, n as f64 * 0.4);
                        }
                    }
                }
            }
            for (slug, sc) in term_scores {
                if sc > 0.0 {
                    *scores.entry(slug.clone()).or_insert(0.0) += sc;
                    first_matched_term.entry(slug).or_insert(term);
                }
            }
        }

        if let Some(allowed) = allowed {
            scores.retain(|k, _| allowed.contains(k));
        }
        if scores.is_empty() {
            return Ok(Vec::new());
        }

        let matched = std::time::Instant::now();
        let mut ranked: Vec<(String, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.0.cmp(&b.0))
        });
        ranked.truncate(limit);
        let sorted = std::time::Instant::now();

        let mut out = Vec::with_capacity(ranked.len());
        // Fetch only the returned fields. Keep the two edge lookups indexed
        // and ordered, and avoid decoding sources and citations for a count.
        let mut node_stmt = conn.prepare_cached(
            "SELECT path, title, tags_json, contributors_json, updated, body,
                json_array_length(sources_json),
                (SELECT json_group_array(to_slug ORDER BY to_slug) FROM wiki_edges WHERE from_slug = ?1),
                (SELECT json_group_array(from_slug ORDER BY from_slug) FROM wiki_edges WHERE LOWER(to_slug) = LOWER(?1))
             FROM wiki_nodes WHERE slug = ?1",
        )?;
        for (slug, score) in ranked {
            let hint = first_matched_term.get(&slug).copied().unwrap_or("");
            let hit = node_stmt
                .query_row([&slug], |r| {
                    let array = |i: usize| -> rusqlite::Result<Vec<String>> {
                        Ok(serde_json::from_str(&r.get::<_, String>(i)?).unwrap_or_default())
                    };
                    Ok(WikiSearchHit {
                        matched_citations: matched_refs.remove(&slug).unwrap_or_default(),
                        slug: slug.clone(),
                        path: r.get(0)?,
                        title: r.get(1)?,
                        tags: array(2)?,
                        contributors: array(3)?,
                        updated: r.get(4)?,
                        snippet: build_excerpt(&r.get::<_, String>(5)?, hint, 220),
                        sources_count: r.get(6)?,
                        links: array(7)?,
                        backlinks: array(8)?,
                        score,
                    })
                })
                .optional()?;
            if let Some(hit) = hit {
                out.push(hit);
            }
        }

        tracing::debug!(target:"colib::timings", hits=out.len(),
            match_us=(matched-start).as_micros() as u64,
            sort_us=(sorted-matched).as_micros() as u64,
            hydrate_us=sorted.elapsed().as_micros() as u64,
            "search_done");
        Ok(out)
    }

    pub fn set_member_focus(
        &self,
        member_id: &str,
        kind: &str,
        target: &str,
    ) -> Result<MemberFocus> {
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

    /// Show capacity without spending a write on a private preview.
    pub(crate) fn write_window(&self, member_id: &str, max_per_hour: usize) -> Result<WriteWindow> {
        self.write_limit(member_id, max_per_hour, false)
    }

    /// Reserve one write, or report how many seconds until a slot opens.
    pub fn reserve_write(&self, member_id: &str, max_per_hour: usize) -> Result<Option<i64>> {
        Ok(self
            .write_limit(member_id, max_per_hour, true)?
            .retry_after())
    }

    fn write_limit(
        &self,
        member_id: &str,
        max_per_hour: usize,
        reserve: bool,
    ) -> Result<WriteWindow> {
        let now = Utc::now().timestamp();
        let cutoff = now - 3600;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if reserve {
            tx.execute("DELETE FROM rate_events WHERE created_at < ?1", [cutoff])?;
        }
        let (count, oldest): (i64, Option<i64>) = tx.query_row(
            "SELECT COUNT(*), MIN(created_at) FROM rate_events WHERE member_id = ?1 AND created_at >= ?2",
            params![member_id, cutoff],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let remaining = max_per_hour.saturating_sub(count as usize);
        if reserve && remaining != 0 {
            tx.execute(
                "INSERT INTO rate_events (member_id, created_at) VALUES (?1, ?2)",
                params![member_id, now],
            )?;
        }
        tx.commit()?;
        Ok(WriteWindow {
            remaining,
            next_in_seconds: oldest.map(|timestamp| timestamp - cutoff + 1),
        })
    }
}

pub(super) fn map_member(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemberRecord> {
    Ok(MemberRecord {
        id: row.get(0)?,
        display_name: row.get(1)?,
        role: row.get(2)?,
        light_color: row.get(3)?,
        dark_color: row.get(4)?,
        token_hash: row.get(5)?,
        revoked: row.get(6)?,
        created_at: row.get(7)?,
        client_version: None,
    })
}

fn insert_member(conn: &Connection, m: &MemberRecord) -> Result<()> {
    let inserted=conn.execute(
        "INSERT INTO members (id, display_name, role, light_color, dark_color, token_hash, revoked, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT(id) DO NOTHING",
        params![m.id,m.display_name,m.role,m.light_color,m.dark_color,m.token_hash,m.revoked,m.created_at])?;
    ensure!(
        inserted == 1,
        "成员已存在。如需更换该成员的密钥，请显式使用 member rotate。"
    );
    Ok(())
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

// Split at script boundaries, including unspaced forms like "Hankel变换".
// Require an indexed component so a mixed search never scans every body.
fn mixed_parts(term: &str) -> Option<Vec<&str>> {
    let class = |c: char| {
        if c.is_ascii_alphanumeric() {
            1
        } else if ('\u{3400}'..='\u{9fff}').contains(&c) {
            2
        } else {
            0
        }
    };
    if !term.bytes().any(|b| b.is_ascii_alphabetic()) || !term.chars().any(|c| class(c) == 2) {
        return None;
    }
    let mut kind = 0;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in term
        .char_indices()
        .chain(std::iter::once((term.len(), '\0')))
    {
        let next = class(c);
        if kind != next {
            if kind != 0 {
                parts.push(&term[start..i]);
            }
            start = i;
            kind = next;
        }
    }
    (parts.len() <= 16).then_some(parts)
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
        Some(terms.join(" AND "))
    }
}

fn build_excerpt(body: &str, needle: &str, max_chars: usize) -> String {
    let body = body.trim();
    let start = if needle.chars().any(|c| c.is_uppercase() || c.is_lowercase()) {
        let folded = body.to_lowercase();
        folded.find(&needle.to_lowercase()).and_then(|pos| {
            let skip = folded[..pos].chars().count().saturating_sub(45);
            body.char_indices().nth(skip).map(|(i, _)| i)
        })
    } else {
        body.find(needle)
            .and_then(|pos| body[..pos].char_indices().rev().nth(44).map(|(i, _)| i))
    }
    .unwrap_or(0);
    let excerpt = &body[start..];
    let end = excerpt
        .char_indices()
        .nth(max_chars)
        .map_or(excerpt.len(), |(i, _)| i);
    let prefix = if start > 0 { "…" } else { "" };
    let suffix = if end < excerpt.len() { "…" } else { "" };
    format!("{prefix}{}{suffix}", excerpt[..end].replace('\n', " "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::vault::scan_wiki_pages;
    use std::fs;

    #[test]
    fn empty_index_is_ready_until_the_first_write_or_explicit_rebuild() -> Result<()> {
        let db = Db::open_in_memory()?;
        db.ensure_wiki_index(Vec::new)?;
        db.clone()
            .ensure_wiki_index(|| panic!("already scanned the empty vault"))?;
        let temp = tempfile::tempdir()?;
        fs::create_dir(temp.path().join("wiki"))?;
        fs::write(
            temp.path().join("wiki/first.md"),
            "# First note\n\npublished",
        )?;
        db.replace_wiki_graph_index(&scan_wiki_pages(temp.path()))?;
        db.ensure_wiki_index(|| panic!("the new note was already indexed"))?;
        assert_eq!(db.search_wiki_terms(&["published".into()], 4)?.len(), 1);
        db.replace_wiki_graph_index(&[])?;
        db.ensure_wiki_index(|| panic!("an empty rebuild is authoritative"))?;
        assert!(!db.has_wiki_nodes()?);
        Ok(())
    }

    #[test]
    fn cold_scan_cannot_replace_a_concurrent_first_submission_or_rebuild() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        fs::create_dir(tmp.path().join("wiki"))?;
        let file = tmp.path().join("wiki/field.md");
        fs::write(&file, "# Original\n\nobsolete")?;
        let before = scan_wiki_pages(tmp.path());
        fs::write(&file, "# Latest\n\npublished")?;
        let after = scan_wiki_pages(tmp.path());
        let path = tmp.path().join("db.sqlite");
        let reader = Db::open(&path)?;
        let writer = Db::open(&path)?;
        reader.ensure_wiki_index(|| {
            // A second connection commits after our file scan, before our insert.
            writer.replace_wiki_graph_index(&after).unwrap();
            before.clone()
        })?;
        assert_eq!(reader.list_wiki_directory()?[0].title, "Latest");
        assert_eq!(reader.search_wiki_terms(&["published".into()], 2)?.len(), 1);
        let fresh = Db::open_in_memory()?;
        fresh.ensure_wiki_index(|| {
            fresh.replace_wiki_graph_index(&[]).unwrap();
            before
        })?;
        assert!(!fresh.has_wiki_nodes()?);
        Ok(())
    }
}
