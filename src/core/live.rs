//! Durable, content-free change cursors. A poll never reads Markdown, the
//! dashboard JSON or the graph unless the caller actually missed a change.
use super::db::Db;
use anyhow::{ensure, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub(super) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS board_clock (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1),
            epoch TEXT NOT NULL, board INTEGER NOT NULL, graph INTEGER NOT NULL,
            books INTEGER NOT NULL, bounties INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO board_clock VALUES(1,lower(hex(randomblob(8))),1,1,1,1);
         CREATE TRIGGER IF NOT EXISTS member_added AFTER INSERT ON members BEGIN
            UPDATE board_clock SET board=board+1;
         END;
         CREATE TRIGGER IF NOT EXISTS member_changed AFTER UPDATE ON members BEGIN
            UPDATE board_clock SET board=board+1;
         END;
         CREATE TABLE IF NOT EXISTS inbox (
            id INTEGER PRIMARY KEY AUTOINCREMENT, member_id TEXT NOT NULL, actor_id TEXT NOT NULL,
            kind TEXT NOT NULL, target TEXT NOT NULL, title TEXT NOT NULL,
            created_at TEXT NOT NULL, seen INTEGER NOT NULL DEFAULT 0, event TEXT NOT NULL,
            UNIQUE(member_id,event,kind,target)
         );
         CREATE INDEX IF NOT EXISTS inbox_member ON inbox(member_id,id DESC);
         CREATE INDEX IF NOT EXISTS inbox_read_order ON inbox(member_id,seen,id DESC);
         CREATE TABLE IF NOT EXISTS opened_acceptances (
            notice_id INTEGER PRIMARY KEY REFERENCES inbox(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS submission_receipts (
            member_id TEXT NOT NULL, request_id TEXT NOT NULL, fingerprint TEXT NOT NULL,
            result TEXT NOT NULL, commit_hash TEXT, PRIMARY KEY (member_id,request_id)
         );
         CREATE INDEX IF NOT EXISTS submission_commit ON submission_receipts(commit_hash);
         CREATE TABLE IF NOT EXISTS raw_receipts (
            member_id TEXT NOT NULL, fingerprint TEXT NOT NULL, path TEXT NOT NULL,
            archived_on TEXT NOT NULL, commit_hash TEXT, PRIMARY KEY(member_id,fingerprint)
         );
         CREATE TABLE IF NOT EXISTS pdf_upload_tickets (
            ticket_hash TEXT PRIMARY KEY, member_id TEXT NOT NULL, expires INTEGER NOT NULL,
            purpose TEXT NOT NULL, owner_hash TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS pdf_ticket_expiry ON pdf_upload_tickets(expires);
         CREATE INDEX IF NOT EXISTS pdf_ticket_member ON pdf_upload_tickets(member_id);",
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum Change {
    Board,
    Wiki,
    Books,
    Bounties,
    All,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Revisions {
    pub epoch: String,
    pub board: i64,
    pub graph: i64,
    pub books: i64,
    pub bounties: i64,
    pub day: String,
}

#[derive(Debug, Serialize)]
pub struct Notice {
    pub id: i64,
    pub actor_id: String,
    pub kind: String,
    pub target: String,
    pub title: String,
    pub created_at: String,
    pub seen: bool,
}

#[derive(Debug, Serialize)]
pub struct Inbox {
    pub cursor: String,
    pub unread: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Notice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

impl Db {
    /// A page grant can be exchanged once for a small batch of individual
    /// PDF grants. Neither credential can read files, call MCP or post Markdown.
    pub fn pdf_grants(
        &self,
        member: &super::db::MemberRecord,
        page: bool,
        count: u8,
    ) -> Result<Vec<String>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let now = Utc::now().timestamp();
        tx.execute("DELETE FROM pdf_upload_tickets WHERE expires<=?1", [now])?;
        // Bound abandoned upload windows without limiting successful uploads.
        let issued: i64 = tx.query_row(
            "SELECT count(*) FROM pdf_upload_tickets WHERE member_id=?1 AND owner_hash=?2",
            params![member.id, member.token_hash],
            |r| r.get(0),
        )?;
        if issued + i64::from(count) > 120 {
            return Err(super::reject(
                "rate_limited",
                "打开的上传页面过多，请稍后重试",
            ));
        }
        let mut grants = Vec::new();
        for _ in 0..count {
            let grant = hex::encode(rand::random::<[u8; 32]>());
            tx.execute(
                "INSERT INTO pdf_upload_tickets(ticket_hash,member_id,expires,purpose,owner_hash)
                VALUES(?1,?2,?3,?4,?5)",
                params![
                    super::auth::hash_token(&grant),
                    member.id,
                    now + if page { 180 } else { 900 },
                    if page { "page" } else { "pdf" },
                    member.token_hash
                ],
            )?;
            grants.push(grant);
        }
        tx.commit()?;
        Ok(grants)
    }

    pub fn redeem_pdf_grant(
        &self,
        grant: &str,
        page: bool,
    ) -> Result<Option<super::db::MemberRecord>> {
        if grant.len() != 64 {
            return Ok(None);
        }
        let owner:Option<(String, String)>=self.conn.lock().unwrap().query_row(
            "DELETE FROM pdf_upload_tickets WHERE ticket_hash=?1 AND purpose=?2 AND expires>?3
             AND EXISTS (SELECT 1 FROM member_devices d WHERE d.member_id=pdf_upload_tickets.member_id AND d.digest=owner_hash)
             RETURNING member_id,owner_hash",
             params![super::auth::hash_token(grant),if page{"page"}else{"pdf"},Utc::now().timestamp()],
             |r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        match owner {
            Some((id, hash)) => self.device_member(&id, &hash),
            None => Ok(None),
        }
    }

    pub(super) fn raw_receipt(
        &self,
        member: &str,
        key: &str,
    ) -> Result<Option<(String, String, Option<String>)>> {
        Ok(self.conn.lock().unwrap().query_row(
            "SELECT path,archived_on,commit_hash FROM raw_receipts WHERE member_id=?1 AND fingerprint=?2",
            params![member,key], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?)
    }

    pub(super) fn remember_raw(
        &self,
        member: &str,
        key: &str,
        path: &str,
        day: &str,
        hash: Option<&str>,
    ) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "INSERT OR REPLACE INTO raw_receipts(member_id,fingerprint,path,archived_on,commit_hash)
             VALUES(?1,?2,?3,?4,?5)",params![member,key,path,day,hash])?;
        Ok(())
    }

    /// Let other processes invalidate their clients after a full CLI rebuild.
    pub fn invalidate_dashboard(&self) -> Result<()> {
        self.changed(Change::All)
    }

    pub(super) fn changed(&self, change: Change) -> Result<()> {
        let (graph, books, bounties) = match change {
            Change::Board => (0, 0, 0),
            // A linked answer may have changed, invalidating its assessment.
            Change::Wiki => (1, 0, 1),
            Change::Books => (0, 1, 0),
            Change::Bounties => (0, 0, 1),
            Change::All => (1, 1, 1),
        };
        self.conn.lock().unwrap().execute(
            "UPDATE board_clock SET board=board+1,graph=graph+?1,books=books+?2,bounties=bounties+?3",
            params![graph,books,bounties])?;
        Ok(())
    }

    pub fn revisions(&self) -> Result<Revisions> {
        Ok(self.conn.lock().unwrap().query_row(
            "SELECT epoch,board,graph,books,bounties FROM board_clock WHERE singleton=1",
            [],
            |r| {
                Ok(Revisions {
                    epoch: r.get(0)?,
                    board: r.get(1)?,
                    graph: r.get(2)?,
                    books: r.get(3)?,
                    bounties: r.get(4)?,
                    day: Utc::now().date_naive().to_string(),
                })
            },
        )?)
    }

    pub(super) fn notify(
        &self,
        member: &str,
        actor: &str,
        kind: &str,
        target: &str,
        title: &str,
        event: &str,
    ) -> Result<()> {
        if member == actor || member.is_empty() {
            return Ok(());
        }
        self.conn.lock().unwrap().execute(
            "INSERT OR IGNORE INTO inbox(member_id,actor_id,kind,target,title,created_at,event)
             SELECT ?1,?2,?3,?4,?5,?6,?7 WHERE EXISTS (SELECT 1 FROM members WHERE id=?1 AND revoked=0)",
            params![member,actor,kind,target,title.chars().take(180).collect::<String>(),Utc::now().to_rfc3339(),event])?;
        Ok(())
    }

    pub fn inbox(&self, member: &str, since: Option<&str>, only_unread: bool) -> Result<Inbox> {
        self.inbox_page(member, since, only_unread, None)
    }

    /// Continue in the same unread-first order used by the bell. The seek
    /// key is not an authorization capability. Every query is member-scoped.
    pub fn inbox_page(
        &self,
        member: &str,
        since: Option<&str>,
        only_unread: bool,
        after: Option<&str>,
    ) -> Result<Inbox> {
        const SIZE: usize = 40;
        let (seen, before) = match after {
            None => (false, i64::MAX),
            Some(key) => {
                let (group, id) = key.split_once('-').unwrap_or_default();
                let before = id.parse::<i64>().unwrap_or_default();
                ensure!(matches!(group, "0" | "1") && before > 0, "无效的通知页码");
                (group == "1", before)
            }
        };
        let conn = self.conn.lock().unwrap();
        // Separate index seeks avoid counting the entire read history on every poll.
        let (last, unread): (i64, i64) = conn.query_row(
            "SELECT COALESCE((SELECT id FROM inbox WHERE member_id=?1 ORDER BY id DESC LIMIT 1),0),
             (SELECT COUNT(*) FROM inbox WHERE member_id=?1 AND seen=0)",
            [member],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let cursor = format!("{last}-{unread}");
        let mut next = None;
        let items = if after.is_none() && since == Some(cursor.as_str()) {
            None
        } else {
            let mut stmt = conn.prepare_cached(
                "SELECT id,actor_id,kind,target,title,created_at,seen FROM inbox
                 WHERE member_id=?1 AND seen BETWEEN ?2 AND ?3 AND (seen>?2 OR id<?4)
                 ORDER BY seen,id DESC LIMIT ?5",
            )?;
            let rows = stmt.query_map(
                params![member, seen, !only_unread, before, (SIZE + 1) as i64],
                |r| {
                    Ok(Notice {
                        id: r.get(0)?,
                        actor_id: r.get(1)?,
                        kind: r.get(2)?,
                        target: r.get(3)?,
                        title: r.get(4)?,
                        created_at: r.get(5)?,
                        seen: r.get(6)?,
                    })
                },
            )?;
            let mut page = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            if page.len() > SIZE {
                page.truncate(SIZE);
                let last = &page[SIZE - 1];
                next = Some(format!("{}-{}", u8::from(last.seen), last.id));
            }
            Some(page)
        };
        Ok(Inbox {
            cursor,
            unread,
            items,
            next,
        })
    }

    /// Distinct from "seen": marking all read or polling a dashboard never
    /// consumes a celebration. Only one device can insert this receipt.
    pub(crate) fn open_acceptance(
        &self,
        member: &str,
        id: i64,
        target: &str,
        author: &str,
    ) -> Result<bool> {
        ensure!(id > 0, "需要有效的通知编号");
        let conn = self.conn.lock().unwrap();
        let won = conn.execute(
            "INSERT OR IGNORE INTO opened_acceptances(notice_id)
             SELECT id FROM inbox WHERE id=?1 AND member_id=?2 AND kind='accept'
             AND target=?3 AND actor_id=?4",
            params![id, member, target, author],
        )?;
        Ok(won == 1)
    }

    /// The highest visible id prevents a concurrent arrival from being marked read.
    pub fn mark_seen(&self, member: &str, id: i64, through: bool) -> Result<()> {
        ensure!(id > 0, "需要有效的通知编号");
        self.conn.lock().unwrap().execute(
            "UPDATE inbox SET seen=1 WHERE member_id=?1 AND (id=?2 OR (?3 AND id<?2))",
            params![member, id, through],
        )?;
        Ok(())
    }

    pub fn receipt(
        &self,
        member: &str,
        key: &str,
        fingerprint: Option<&str>,
    ) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let saved:Option<(String,String)>=conn.query_row(
            "SELECT fingerprint,result FROM submission_receipts WHERE member_id=?1 AND request_id=?2",
            params![member,key],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
        let Some((prior, body)) = saved else {
            return Ok(None);
        };
        ensure!(
            fingerprint.is_none_or(|current| current == prior),
            super::reject(
                "request_id_conflict",
                "request_id conflict: 同一请求编号已用于其他内容，拒绝覆盖"
            )
        );
        ensure!(
            !body.is_empty(),
            super::reject(
                "request_reverted",
                "request_id reverted: 该笔提交已回滚，请确认后使用新编号"
            )
        );
        Ok(Some(body))
    }

    pub(super) fn save_receipt(
        &self,
        member: &str,
        key: &str,
        fingerprint: &str,
        body: &str,
        commit: Option<&str>,
    ) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "INSERT INTO submission_receipts(member_id,request_id,fingerprint,result,commit_hash)
             VALUES(?1,?2,?3,?4,?5)",
            params![member, key, fingerprint, body, commit],
        )?;
        Ok(())
    }

    pub(super) fn forget_event(&self, hash: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE submission_receipts SET result='' WHERE commit_hash=?1",
            [hash],
        )?;
        tx.execute("DELETE FROM inbox WHERE event=?1", [hash])?;
        tx.execute("DELETE FROM raw_receipts WHERE commit_hash=?1", [hash])?;
        tx.commit()?;
        Ok(())
    }
}
