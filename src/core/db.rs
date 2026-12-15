use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub path: String,
    pub doc_type: String,
    pub title: String,
    pub summary: String,
    pub contributors_json: String,
    pub tags_json: String,
    pub updated_at: String,
    pub content_hash: String,
}

#[derive(Debug, Clone)]
pub struct ChunkInput {
    pub heading: String,
    pub page_anchor: Option<u32>,
    pub content: String,
    pub embedding: Option<Vec<f32>>,
}

#[derive(Debug, Clone)]
pub struct FtsHit {
    pub doc_path: String,
    pub doc_type: String,
    pub title: String,
    pub heading: String,
    pub page_anchor: Option<u32>,
    pub content: String,
    pub score: f64,
}

#[derive(Debug, Clone)]
pub struct VectorChunk {
    pub id: i64,
    pub doc_path: String,
    pub doc_type: String,
    pub title: String,
    pub heading: String,
    pub page_anchor: Option<u32>,
    pub content: String,
    pub embedding: Vec<f32>,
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

            CREATE TABLE IF NOT EXISTS documents (
                path TEXT PRIMARY KEY,
                doc_type TEXT NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL,
                contributors_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                content_hash TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chunks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_path TEXT NOT NULL REFERENCES documents(path) ON DELETE CASCADE,
                heading TEXT NOT NULL,
                page_anchor INTEGER,
                content TEXT NOT NULL,
                embedding BLOB
            );
            CREATE INDEX IF NOT EXISTS idx_chunks_doc_path ON chunks(doc_path);

            CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts_en USING fts5(
                doc_path UNINDEXED,
                title,
                heading,
                content,
                tokenize = 'unicode61'
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts_cjk USING fts5(
                doc_path UNINDEXED,
                title,
                heading,
                content,
                tokenize = 'trigram'
            );

            CREATE TABLE IF NOT EXISTS rate_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                member_id TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_rate_member_ts ON rate_events(member_id, created_at);

            CREATE TABLE IF NOT EXISTS daily_ai_budget (
                day TEXT PRIMARY KEY,
                calls INTEGER NOT NULL DEFAULT 0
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

    pub fn enqueue_job(&self, id: &str, kind: &str, member_id: &str, payload_json: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO jobs (id, kind, member_id, status, payload_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'queued', ?4, ?5, ?6)",
            params![id, kind, member_id, payload_json, now, now],
        )?;
        Ok(())
    }

    /// Requeue any jobs left in `processing` state after an unclean process restart.
    pub fn recover_stale_processing_jobs(&self) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        let affected = conn.execute(
            "UPDATE jobs SET status = 'queued', updated_at = ?1 WHERE status = 'processing'",
            [&now],
        )?;
        Ok(affected)
    }

    pub fn claim_next_job(&self) -> Result<Option<JobRecord>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let row = tx
            .query_row(
                "SELECT id, kind, member_id, status, payload_json, result_json, commit_hash, error_message, created_at, updated_at
                 FROM jobs WHERE status = 'queued' ORDER BY created_at ASC, id ASC LIMIT 1",
                [],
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

        if let Some(mut job) = row {
            let now = Utc::now().to_rfc3339();
            tx.execute(
                "UPDATE jobs SET status = 'processing', updated_at = ?2 WHERE id = ?1",
                params![job.id, now],
            )?;
            job.status = "processing".to_string();
            job.updated_at = now;
            tx.commit()?;
            Ok(Some(job))
        } else {
            tx.commit()?;
            Ok(None)
        }
    }

    pub fn complete_job(&self, id: &str, result_json: &str, commit_hash: Option<&str>) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE jobs SET status = 'done', result_json = ?2, commit_hash = ?3, updated_at = ?4 WHERE id = ?1",
            params![id, result_json, commit_hash, now],
        )?;
        Ok(())
    }

    pub fn fail_job(&self, id: &str, error: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE jobs SET status = 'failed', error_message = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, error, now],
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

    pub fn replace_document_with_chunks(&self, doc: &DocumentRecord, chunks: &[ChunkInput]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;

        // Clean existing FTS rows for this path
        tx.execute("DELETE FROM chunks_fts_en WHERE doc_path = ?1", [&doc.path])?;
        tx.execute("DELETE FROM chunks_fts_cjk WHERE doc_path = ?1", [&doc.path])?;
        tx.execute("DELETE FROM chunks WHERE doc_path = ?1", [&doc.path])?;

        tx.execute(
            "INSERT INTO documents (path, doc_type, title, summary, contributors_json, tags_json, updated_at, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(path) DO UPDATE SET
               doc_type = excluded.doc_type,
               title = excluded.title,
               summary = excluded.summary,
               contributors_json = excluded.contributors_json,
               tags_json = excluded.tags_json,
               updated_at = excluded.updated_at,
               content_hash = excluded.content_hash",
            params![
                doc.path,
                doc.doc_type,
                doc.title,
                doc.summary,
                doc.contributors_json,
                doc.tags_json,
                doc.updated_at,
                doc.content_hash
            ],
        )?;

        for ch in chunks {
            let blob = ch.embedding.as_ref().map(|vec| encode_f32_blob(vec));
            tx.execute(
                "INSERT INTO chunks (doc_path, heading, page_anchor, content, embedding)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    doc.path,
                    ch.heading,
                    ch.page_anchor.map(|p| p as i64),
                    ch.content,
                    blob
                ],
            )?;
            let row_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO chunks_fts_en (rowid, doc_path, title, heading, content)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![row_id, doc.path, doc.title, ch.heading, ch.content],
            )?;
            tx.execute(
                "INSERT INTO chunks_fts_cjk (rowid, doc_path, title, heading, content)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![row_id, doc.path, doc.title, ch.heading, ch.content],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    pub fn clear_all_documents(&self) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM chunks_fts_en", [])?;
        tx.execute("DELETE FROM chunks_fts_cjk", [])?;
        tx.execute("DELETE FROM chunks", [])?;
        tx.execute("DELETE FROM documents", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_document_hash(&self, path: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let res = conn
            .query_row(
                "SELECT content_hash FROM documents WHERE path = ?1",
                [path],
                |r| r.get(0),
            )
            .optional()?;
        Ok(res)
    }

    pub fn list_documents(&self) -> Result<Vec<DocumentRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT path, doc_type, title, summary, contributors_json, tags_json, updated_at, content_hash
             FROM documents ORDER BY updated_at DESC, path ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DocumentRecord {
                path: r.get(0)?,
                doc_type: r.get(1)?,
                title: r.get(2)?,
                summary: r.get(3)?,
                contributors_json: r.get(4)?,
                tags_json: r.get(5)?,
                updated_at: r.get(6)?,
                content_hash: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn search_fts_en(&self, fts_query: &str, scope_prefix: Option<&str>, limit: usize) -> Result<Vec<FtsHit>> {
        let conn = self.conn.lock().unwrap();
        let prefix_like = scope_prefix.map(|s| format!("{s}%"));
        let sql = if prefix_like.is_some() {
            "SELECT c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, -bm25(chunks_fts_en) AS score
             FROM chunks_fts_en
             JOIN chunks c ON c.id = chunks_fts_en.rowid
             JOIN documents d ON d.path = c.doc_path
             WHERE chunks_fts_en MATCH ?1 AND c.doc_path LIKE ?2
             ORDER BY score DESC
             LIMIT ?3"
        } else {
            "SELECT c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, -bm25(chunks_fts_en) AS score
             FROM chunks_fts_en
             JOIN chunks c ON c.id = chunks_fts_en.rowid
             JOIN documents d ON d.path = c.doc_path
             WHERE chunks_fts_en MATCH ?1
             ORDER BY score DESC
             LIMIT ?2"
        };

        let mut stmt = conn.prepare(sql)?;
        let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<FtsHit> {
            Ok(FtsHit {
                doc_path: r.get(0)?,
                doc_type: r.get(1)?,
                title: r.get(2)?,
                heading: r.get(3)?,
                page_anchor: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
                content: r.get(5)?,
                score: r.get(6)?,
            })
        };

        let mut out = Vec::new();
        if let Some(pref) = prefix_like {
            let rows = stmt.query_map(params![fts_query, pref, limit as i64], mapper)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let rows = stmt.query_map(params![fts_query, limit as i64], mapper)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn search_fts_cjk(&self, raw_query: &str, scope_prefix: Option<&str>, limit: usize) -> Result<Vec<FtsHit>> {
        let conn = self.conn.lock().unwrap();
        let prefix_like = scope_prefix.map(|s| format!("{s}%"));
        let char_count = raw_query.chars().count();

        if char_count >= 3 {
            // FTS5 trigram supports >=3 chars cleanly using quoted phrase
            let escaped = format!("\"{}\"", raw_query.replace('"', "\"\""));
            let sql = if prefix_like.is_some() {
                "SELECT c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, -bm25(chunks_fts_cjk) AS score
                 FROM chunks_fts_cjk
                 JOIN chunks c ON c.id = chunks_fts_cjk.rowid
                 JOIN documents d ON d.path = c.doc_path
                 WHERE chunks_fts_cjk MATCH ?1 AND c.doc_path LIKE ?2
                 ORDER BY score DESC
                 LIMIT ?3"
            } else {
                "SELECT c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, -bm25(chunks_fts_cjk) AS score
                 FROM chunks_fts_cjk
                 JOIN chunks c ON c.id = chunks_fts_cjk.rowid
                 JOIN documents d ON d.path = c.doc_path
                 WHERE chunks_fts_cjk MATCH ?1
                 ORDER BY score DESC
                 LIMIT ?2"
            };
            let mut stmt = conn.prepare(sql)?;
            let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<FtsHit> {
                Ok(FtsHit {
                    doc_path: r.get(0)?,
                    doc_type: r.get(1)?,
                    title: r.get(2)?,
                    heading: r.get(3)?,
                    page_anchor: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
                    content: r.get(5)?,
                    score: r.get(6)?,
                })
            };
            let mut out = Vec::new();
            if let Some(pref) = prefix_like {
                let rows = stmt.query_map(params![escaped, pref, limit as i64], mapper)?;
                for r in rows {
                    out.push(r?);
                }
            } else {
                let rows = stmt.query_map(params![escaped, limit as i64], mapper)?;
                for r in rows {
                    out.push(r?);
                }
            }
            return Ok(out);
        }

        // Short 1-2 char fallback via LIKE so short CJK queries like "旋度" always hit
        let like_pat = format!("%{}%", raw_query.replace('%', "\\%").replace('_', "\\_"));
        let sql = if prefix_like.is_some() {
            "SELECT c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, 1.0 AS score
             FROM chunks c
             JOIN documents d ON d.path = c.doc_path
             WHERE (d.title LIKE ?1 ESCAPE '\\' OR c.heading LIKE ?1 ESCAPE '\\' OR c.content LIKE ?1 ESCAPE '\\')
               AND c.doc_path LIKE ?2
             LIMIT ?3"
        } else {
            "SELECT c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, 1.0 AS score
             FROM chunks c
             JOIN documents d ON d.path = c.doc_path
             WHERE (d.title LIKE ?1 ESCAPE '\\' OR c.heading LIKE ?1 ESCAPE '\\' OR c.content LIKE ?1 ESCAPE '\\')
             LIMIT ?2"
        };
        let mut stmt = conn.prepare(sql)?;
        let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<FtsHit> {
            Ok(FtsHit {
                doc_path: r.get(0)?,
                doc_type: r.get(1)?,
                title: r.get(2)?,
                heading: r.get(3)?,
                page_anchor: r.get::<_, Option<i64>>(4)?.map(|v| v as u32),
                content: r.get(5)?,
                score: r.get(6)?,
            })
        };
        let mut out = Vec::new();
        if let Some(pref) = prefix_like {
            let rows = stmt.query_map(params![like_pat, pref, limit as i64], mapper)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let rows = stmt.query_map(params![like_pat, limit as i64], mapper)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn fetch_vector_chunks(&self, scope_prefix: Option<&str>) -> Result<Vec<VectorChunk>> {
        let conn = self.conn.lock().unwrap();
        let prefix_like = scope_prefix.map(|s| format!("{s}%"));
        let sql = if prefix_like.is_some() {
            "SELECT c.id, c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, c.embedding
             FROM chunks c
             JOIN documents d ON d.path = c.doc_path
             WHERE c.embedding IS NOT NULL AND c.doc_path LIKE ?1"
        } else {
            "SELECT c.id, c.doc_path, d.doc_type, d.title, c.heading, c.page_anchor, c.content, c.embedding
             FROM chunks c
             JOIN documents d ON d.path = c.doc_path
             WHERE c.embedding IS NOT NULL"
        };

        let mut stmt = conn.prepare(sql)?;
        let mapper = |r: &rusqlite::Row<'_>| -> rusqlite::Result<VectorChunk> {
            let blob: Vec<u8> = r.get(7)?;
            Ok(VectorChunk {
                id: r.get(0)?,
                doc_path: r.get(1)?,
                doc_type: r.get(2)?,
                title: r.get(3)?,
                heading: r.get(4)?,
                page_anchor: r.get::<_, Option<i64>>(5)?.map(|v| v as u32),
                content: r.get(6)?,
                embedding: decode_f32_blob(&blob),
            })
        };

        let mut out = Vec::new();
        if let Some(pref) = prefix_like {
            let rows = stmt.query_map([pref], mapper)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let rows = stmt.query_map([], mapper)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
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

    pub fn consume_ai_budget(&self, daily_limit: usize) -> Result<bool> {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let current: Option<i64> = tx
            .query_row(
                "SELECT calls FROM daily_ai_budget WHERE day = ?1",
                [&today],
                |r| r.get(0),
            )
            .optional()?;
        let used = current.unwrap_or(0) as usize;
        if used >= daily_limit {
            tx.commit()?;
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO daily_ai_budget (day, calls) VALUES (?1, 1)
             ON CONFLICT(day) DO UPDATE SET calls = calls + 1",
            [&today],
        )?;
        tx.commit()?;
        Ok(true)
    }
}

pub fn encode_f32_blob(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &v in vec {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

pub fn decode_f32_blob(blob: &[u8]) -> Vec<f32> {
    let mut out = Vec::with_capacity(blob.len() / 4);
    for chunk in blob.chunks_exact(4) {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    out
}
