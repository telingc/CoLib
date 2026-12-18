//! Device credentials are private to an account. A printed code selects a
//! challenge, never authenticates a request. The installer keeps its proof and
//! generates its own permanent token. Only digests reach the database.
use super::db::{map_member, Db, MemberRecord};
use anyhow::{ensure, Context, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use subtle::ConstantTimeEq;

pub(super) fn migrate(conn: &Connection) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS member_devices(
            id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
            member_id TEXT NOT NULL REFERENCES members(id) ON DELETE CASCADE,
            digest TEXT NOT NULL,
            name TEXT NOT NULL DEFAULT '', platform TEXT, client TEXT, version TEXT,
            created_at INTEGER NOT NULL DEFAULT (unixepoch()), last_seen INTEGER,
            announced TEXT,
            UNIQUE(member_id,digest)
        );
        CREATE TABLE IF NOT EXISTS device_requests(
            challenge TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE,
            platform TEXT NOT NULL, expires INTEGER NOT NULL,
            sponsor TEXT REFERENCES member_devices(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS device_request_expiry ON device_requests(expires);
        CREATE INDEX IF NOT EXISTS device_sponsor ON device_requests(sponsor);
        CREATE TABLE IF NOT EXISTS release_seen(
            member_id TEXT NOT NULL REFERENCES members(id) ON DELETE CASCADE,
            version TEXT NOT NULL, PRIMARY KEY(member_id,version)
        );
        -- Upgrade the original credential in place. Removing that device
        -- retires the legacy digest so reopening the DB cannot resurrect it.
        INSERT OR IGNORE INTO member_devices(member_id,digest,last_seen,client,version,created_at)
            SELECT m.id,m.token_hash,a.last_seen,a.client,a.version,
              coalesce(a.activated_at,unixepoch(m.created_at),unixepoch())
            FROM members m LEFT JOIN member_activity a ON a.member_id=m.id
            WHERE m.revoked=0 AND m.token_hash<>'';
        CREATE TRIGGER IF NOT EXISTS devices_join AFTER INSERT ON members
        WHEN NEW.revoked=0 AND NEW.token_hash<>'' BEGIN
            INSERT INTO member_devices(member_id,digest) VALUES(NEW.id,NEW.token_hash);
        END;
        -- CLI rotation, suspension, recovery and invitation redemption
        -- invalidate linked devices and their unused grants atomically.
        CREATE TRIGGER IF NOT EXISTS devices_reset AFTER UPDATE OF token_hash,revoked ON members
        WHEN NEW.revoked=1 OR (NEW.token_hash<>'' AND
              (NEW.token_hash<>OLD.token_hash OR NEW.revoked<>OLD.revoked)) BEGIN
            DELETE FROM member_devices WHERE member_id=NEW.id;
            INSERT INTO member_devices(member_id,digest)
                SELECT NEW.id,NEW.token_hash WHERE NEW.revoked=0;
        END;
        CREATE TRIGGER IF NOT EXISTS devices_discard AFTER DELETE ON member_devices BEGIN
            DELETE FROM pdf_upload_tickets WHERE member_id=OLD.member_id AND owner_hash=OLD.digest;
        END;",
    )?;
    tx.commit()?;
    Ok(())
}

fn normalize_code(input: &str) -> Result<String> {
    let code = input.replace([' ', '-'], "").to_ascii_uppercase();
    ensure!(
        code.len() == 10 && code.bytes().all(|v| v.is_ascii_hexdigit()),
        "请输入新设备上显示的 10 位配对码。"
    );
    Ok(code)
}

impl Db {
    /// Trusted local --member sessions attach to a surviving device. A
    /// retired primary credential stays retired even after a restart.
    pub fn local_device(&self, member: &str) -> Result<Option<MemberRecord>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row(
            "SELECT m.id,m.display_name,m.role,m.light_color,m.dark_color,d.digest,m.revoked,m.created_at
             FROM members m JOIN member_devices d ON d.member_id=m.id
             WHERE m.id=?1 AND m.revoked=0 ORDER BY (m.token_hash=d.digest) DESC,d.created_at,d.id LIMIT 1",
            [member],map_member).optional()?)
    }

    pub(crate) fn device_member(
        &self,
        member_id: &str,
        digest: &str,
    ) -> Result<Option<MemberRecord>> {
        let conn = self.conn.lock().unwrap();
        // Compare every device for this member, regardless of where it matched.
        let mut stmt = conn.prepare_cached(
            "SELECT m.id,m.display_name,m.role,m.light_color,m.dark_color,d.digest,m.revoked,m.created_at
             FROM members m JOIN member_devices d ON d.member_id=m.id WHERE m.id=?1 AND m.revoked=0",
        )?;
        let mut found = None;
        for row in stmt.query_map([member_id], map_member)? {
            let m = row?;
            if bool::from(m.token_hash.as_bytes().ct_eq(digest.as_bytes())) {
                found = Some(m);
            }
        }
        Ok(found)
    }

    pub fn begin_device_request(&self, challenge: &str, platform: &str) -> Result<Option<String>> {
        ensure!(
            matches!(platform, "macOS" | "Windows" | "Linux")
                && challenge.len() == 64
                && challenge.bytes().all(|v| v.is_ascii_hexdigit()),
            "配对请求无效"
        );
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().timestamp();
        tx.execute("DELETE FROM device_requests WHERE expires<=?1", [now])?;
        let code = hex::encode_upper(rand::random::<[u8; 5]>());
        let added = tx.execute(
            "INSERT OR IGNORE INTO device_requests(challenge,code,platform,expires)
              SELECT ?1,?2,?3,?4 WHERE (SELECT count(*) FROM device_requests)<256",
            params![challenge, code, platform, now + 300],
        )?;
        tx.commit()?;
        Ok((added == 1).then_some(code))
    }

    pub fn approved_device(&self, challenge: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row(
            "SELECT d.member_id FROM device_requests r JOIN member_devices d ON d.id=r.sponsor
             JOIN members m ON d.member_id=m.id WHERE r.challenge=?1 AND r.expires>?2 AND m.revoked=0",
             params![challenge,Utc::now().timestamp()], |r|r.get(0),
        ).optional()?)
    }

    pub fn activate_device(
        &self,
        challenge: &str,
        id: &str,
        digest: &str,
    ) -> Result<Option<String>> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let added=tx.execute("INSERT OR IGNORE INTO member_devices(member_id,digest,platform)
              SELECT d.member_id,?3,r.platform FROM device_requests r JOIN member_devices d ON d.id=r.sponsor
              JOIN members m ON m.id=d.member_id
              WHERE r.challenge=?1 AND d.member_id=?2 AND m.revoked=0 AND r.expires>?4",
              params![challenge,id,digest,Utc::now().timestamp()])?;
        if added != 1 {
            return Ok(None);
        }
        tx.execute(
            "DELETE FROM device_requests WHERE challenge=?1",
            [challenge],
        )?;
        tx.commit()?;
        Ok(Some(id.to_owned()))
    }

    // Device labels and activity are only returned via app-only metadata.
    pub fn manage_devices(&self, member: &MemberRecord, args: &Value) -> Result<Value> {
        let field = |key: &str| args[key].as_str().unwrap_or("").trim();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let caller: String = tx
            .query_row(
                "SELECT d.id FROM member_devices d JOIN members m ON m.id=d.member_id
            WHERE m.id=?1 AND d.digest=?2 AND m.revoked=0",
                params![member.id, member.token_hash],
                |r| r.get(0),
            )
            .optional()?
            .context("当前连接已失效，请重新连接。")?;
        let now = Utc::now().timestamp();
        match field("action") {
            "list" => {}
            action @ ("time_enable" | "time_pause" | "time_clear") => {
                super::online::change(&tx, &member.id, action)?;
            }
            "inspect" => {
                let code = normalize_code(field("code"))?;
                let item=tx.query_row("SELECT platform,expires,challenge FROM device_requests
                    WHERE code=?1 AND expires>?2 AND sponsor IS NULL",params![code,now],
                    |r|Ok(json!({"platform":r.get::<_,String>(0)?,"expires":r.get::<_,i64>(1)?,
                    "challenge":r.get::<_,String>(2)?}))).optional()?.context("配对码有误、已使用或已过期。请在新设备上重试。")?;
                return Ok(json!({"request":item}));
            }
            "approve" => {
                let code = normalize_code(field("code"))?;
                ensure!(
                    tx.execute(
                        "UPDATE device_requests SET sponsor=?1 WHERE code=?2
                      AND challenge=?3 AND expires>?4 AND sponsor IS NULL",
                        params![caller, code, field("challenge"), now]
                    )? == 1,
                    "配对码已失效。请在新设备上重新生成。"
                );
            }
            "rename" => {
                let name = field("name");
                ensure!(
                    (1..=32).contains(&name.chars().count()) && !name.chars().any(char::is_control),
                    "设备名称须为 1 至 32 个字符。"
                );
                ensure!(
                    tx.execute(
                        "UPDATE member_devices SET name=?1 WHERE id=?2 AND member_id=?3",
                        params![name, field("id"), member.id]
                    )? == 1,
                    "找不到该设备。"
                );
            }
            "remove" => {
                let id = field("id");
                ensure!(id != caller, "请使用另一台设备移除本机。");
                let digest: String = tx
                    .query_row(
                        "DELETE FROM member_devices WHERE id=?1 AND member_id=?2 RETURNING digest",
                        params![id, member.id],
                        |r| r.get(0),
                    )
                    .optional()?
                    .context("找不到该设备。")?;
                tx.execute(
                    "UPDATE members SET token_hash='' WHERE id=?1 AND token_hash=?2",
                    params![member.id, digest],
                )?;
            }
            "seen" => {
                ensure!(
                    field("version") == env!("CARGO_PKG_VERSION"),
                    "看板已更新，请重新打开。"
                );
                tx.execute(
                    "INSERT OR IGNORE INTO release_seen VALUES(?1,?2)",
                    params![member.id, field("version")],
                )?;
                if member.client_version.as_deref() == Some(crate::CLIENT_VERSION) {
                    tx.execute(
                        "UPDATE member_devices SET announced=?1 WHERE id=?2",
                        params![crate::CLIENT_VERSION, caller],
                    )?;
                }
                tx.commit()?;
                return Ok(json!({"seen":true}));
            }
            _ => anyhow::bail!("请选择设备操作。"),
        }
        let devices = {
            let mut stmt=tx.prepare("SELECT id,name,platform,client,version,last_seen,created_at
               FROM member_devices WHERE member_id=?1 ORDER BY (id=?2) DESC,last_seen DESC,created_at DESC")?;
            let rows = stmt.query_map(params![member.id, caller], |r| {
                let id: String = r.get(0)?;
                Ok(
                    json!({"id":id,"current":id==caller,"name":r.get::<_,String>(1)?,
                "platform":r.get::<_,Option<String>>(2)?,"client":r.get::<_,Option<String>>(3)?,
                "version":r.get::<_,Option<String>>(4)?,"last_seen":r.get::<_,Option<i64>>(5)?,
                "created_at":r.get::<_,i64>(6)?}),
                )
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let online = super::online::summary(&tx, &member.id, now)?;
        tx.commit()?;
        Ok(json!({"viewer_id":member.id,"devices":devices,"online":online}))
    }

    pub fn panel_status(&self, member: &MemberRecord) -> Result<(Value, bool)> {
        let conn = self.conn.lock().unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let mut stmt=conn.prepare_cached("SELECT NOT EXISTS(SELECT 1 FROM release_seen WHERE member_id=?1 AND version=?2),
           EXISTS(SELECT 1 FROM member_devices WHERE member_id=?1 AND digest=?3 AND announced IS NOT NULL AND announced<>?4),
           EXISTS(SELECT 1 FROM online_opt_in WHERE member_id=?1)")?;
        let (fresh, upgraded, tracking): (bool, bool, bool) = stmt.query_row(
            params![member.id, version, member.token_hash, crate::CLIENT_VERSION],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok((
            json!({"version":version, "unseen":fresh,"client":member.client_version,
            "updated":upgraded && member.client_version.as_deref()==Some(crate::CLIENT_VERSION)}),
            tracking,
        ))
    }
}
