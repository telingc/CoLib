//! Private member status and short-lived browser/device grants. Keep activity
//! out of members: its update trigger invalidates the shared dashboard.
use super::db::{Db, MemberRecord};
use anyhow::{ensure, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;

pub(super) fn migrate(conn: &Connection) -> Result<()> {
    // Connection init can race with the CLI on the same database.
    let tx = rusqlite::Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('member_invitations') WHERE name='kind')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        tx.execute("ALTER TABLE member_invitations ADD COLUMN kind TEXT NOT NULL DEFAULT 'join' CHECK(kind IN ('join','replace','restore'))",[])?;
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS member_activity(
        member_id TEXT PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE,
        activated_at INTEGER,last_seen INTEGER,client TEXT,version TEXT
    );
    CREATE TABLE IF NOT EXISTS installer_grants(
        digest TEXT PRIMARY KEY,
        kind TEXT NOT NULL CHECK(kind IN ('browser','device')),
        invite_hash TEXT NOT NULL REFERENCES member_invitations(invite_hash) ON DELETE CASCADE,
        expires_at INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS grant_invite ON installer_grants(invite_hash);
    CREATE INDEX IF NOT EXISTS grant_expiry ON installer_grants(expires_at);",
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Serialize)]
pub struct MemberStatus {
    id: String,
    display_name: String,
    role: String,
    color: String,
    revoked: bool,
    created: bool,
    activated_at: Option<i64>,
    last_seen: Option<i64>,
    client: Option<String>,
    version: Option<String>,
    pending: Option<String>,
    expires_at: Option<i64>,
    cancel_id: Option<String>,
}

impl Db {
    pub fn member_statuses(&self) -> Result<Vec<MemberStatus>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt=conn.prepare_cached("WITH pending AS (
              SELECT * FROM member_invitations WHERE expires_at>?1
            )
            SELECT m.id,m.display_name,m.role,m.light_color,m.revoked,1,
                   a.activated_at,a.last_seen,a.client,a.version,p.kind,p.expires_at,p.invite_hash
            FROM members m LEFT JOIN member_activity a ON a.member_id=m.id
            LEFT JOIN pending p ON p.member_id=m.id
            UNION ALL
            SELECT p.member_id,p.display_name,'member','',0,0,NULL,NULL,NULL,NULL,p.kind,p.expires_at,p.invite_hash
            FROM pending p WHERE p.kind='join'
            ORDER BY 3,6 DESC,1")?;
        let rows = stmt.query_map([Utc::now().timestamp()], |r| {
            Ok(MemberStatus {
                id: r.get(0)?,
                display_name: r.get(1)?,
                role: r.get(2)?,
                color: r.get(3)?,
                revoked: r.get(4)?,
                created: r.get(5)?,
                activated_at: r.get(6)?,
                last_seen: r.get(7)?,
                client: r.get(8)?,
                version: r.get(9)?,
                pending: r.get(10)?,
                expires_at: r.get(11)?,
                cancel_id: r.get(12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // Only the CLI may manage admins. Recheck in the same transaction as the
    // revocation, including when a stale panel still shows an ordinary member.
    pub fn disable_ordinary(&self, id: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.execute(
                "UPDATE members SET revoked=1 WHERE id=?1 AND role='member' AND revoked=0",
                [id]
            )? == 1,
            "只能停用已启用的普通成员，请刷新成员列表。"
        );
        tx.execute("DELETE FROM member_invitations WHERE member_id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    // Untrusted client hints are for display only. At most one timestamp
    // write per five minutes, with immediate updates for a version change.
    pub fn record_connection(&self, member: &MemberRecord, client: Option<&str>) -> Result<()> {
        self.record_device_connection(member, client, None)
    }

    pub fn record_device_connection(
        &self,
        member: &MemberRecord,
        client: Option<&str>,
        platform: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let version = member.client_version.as_deref();
        let now = Utc::now().timestamp();
        let mut stmt = conn.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM member_devices
            WHERE member_id=?1 AND digest=?5 AND last_seen>?2 AND (?3 IS NULL OR client=?3)
            AND (?4 IS NULL OR version=?4) AND (?6 IS NULL OR platform=?6))",
        )?;
        if !stmt.query_row(
            params![
                member.id,
                now - 300,
                client,
                version,
                member.token_hash,
                platform
            ],
            |r| r.get::<_, bool>(0),
        )? {
            conn.execute(
                "UPDATE member_devices SET last_seen=?1,client=coalesce(?2,client),
                announced=coalesce(announced,version,?3),version=coalesce(?3,version),
                platform=coalesce(?4,platform) WHERE member_id=?5 AND digest=?6",
                params![now, client, version, platform, member.id, member.token_hash],
            )?;
            conn.execute(
                "INSERT INTO member_activity(member_id,last_seen,client,version)
                SELECT member_id,?2,?3,?4 FROM member_devices WHERE member_id=?1 AND digest=?5
                ON CONFLICT(member_id) DO UPDATE SET last_seen=excluded.last_seen,
                client=coalesce(excluded.client,client),version=coalesce(excluded.version,version)",
                params![member.id, now, client, version, member.token_hash],
            )?;
        }
        Ok(())
    }

    pub fn remember_browser(&self, invite_hash: &str, browser: &str) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().timestamp();
        tx.execute("DELETE FROM installer_grants WHERE expires_at<=?1", [now])?;
        let created = tx.execute(
            "INSERT INTO installer_grants(digest,kind,invite_hash,expires_at)
            SELECT ?1,'browser',invite_hash,min(expires_at,?3+900)
            FROM member_invitations WHERE invite_hash=?2 AND expires_at>?3
            AND (SELECT count(*) FROM installer_grants WHERE invite_hash=?2)<48",
            params![browser, invite_hash, now],
        )?;
        tx.commit()?;
        Ok(created == 1)
    }

    pub fn grant_info(&self, digest: &str, kind: &str) -> Result<Option<(String, String, String)>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .query_row(
                "SELECT i.member_id,i.kind,i.invite_hash FROM installer_grants g
            JOIN member_invitations i USING(invite_hash)
            WHERE g.digest=?1 AND g.kind=?2 AND g.expires_at>?3 AND i.expires_at>?3",
                params![digest, kind, Utc::now().timestamp()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }

    pub fn approve_device(&self, browser: &str, challenge: &str, id: &str) -> Result<bool> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed=tx.execute("INSERT OR IGNORE INTO installer_grants(digest,kind,invite_hash,expires_at)
            SELECT ?1,'device',g.invite_hash,min(i.expires_at,?4+600)
            FROM installer_grants g JOIN member_invitations i USING(invite_hash)
            WHERE g.kind='browser' AND g.digest=?2 AND i.member_id=?3 AND g.expires_at>?4 AND i.expires_at>?4",
            params![challenge,browser,id,Utc::now().timestamp()])?;
        if changed != 1 {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM installer_grants WHERE digest=?1 AND kind='browser'",
            [browser],
        )?;
        tx.commit()?;
        Ok(true)
    }
}
