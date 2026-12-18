//! Opt-in elapsed time for visible, connected boards. No time is inferred
//! from API activity, a member's device last_seen or a browser clock.
use super::db::{Db, MemberRecord};
use anyhow::{ensure, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

const DAY: i64 = 86_400;
const MAX_GAP: i64 = 60;

pub(super) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS online_opt_in (
            member_id TEXT PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE
        );
        CREATE TABLE IF NOT EXISTS online_days (
            member_id TEXT NOT NULL REFERENCES members(id) ON DELETE CASCADE,
            day INTEGER NOT NULL, seconds INTEGER NOT NULL CHECK(seconds BETWEEN 0 AND 86400),
            first_at INTEGER NOT NULL, last_at INTEGER NOT NULL,
            PRIMARY KEY(member_id,day)
        );
        CREATE TRIGGER IF NOT EXISTS online_reset AFTER DELETE ON member_devices
          WHEN NOT EXISTS(SELECT 1 FROM member_devices WHERE member_id=OLD.member_id)
          BEGIN DELETE FROM online_opt_in WHERE member_id=OLD.member_id; END;
        -- Connection-local only. Restarting must never credit server downtime.
        CREATE TEMP TABLE IF NOT EXISTS visible_tabs (
            member_id TEXT NOT NULL, device_id TEXT NOT NULL, tab TEXT NOT NULL,
            seen INTEGER NOT NULL, PRIMARY KEY(member_id, device_id, tab)
        ) WITHOUT ROWID;
        CREATE TEMP TABLE IF NOT EXISTS counted_seconds (
            member_id TEXT NOT NULL, moment INTEGER NOT NULL, PRIMARY KEY(member_id,moment)
        ) WITHOUT ROWID;",
    )?;
    Ok(())
}

pub(super) fn change(conn: &Connection, member: &str, action: &str) -> Result<()> {
    if action == "time_enable" {
        conn.execute("INSERT OR IGNORE INTO online_opt_in VALUES(?1)", [member])?;
    } else {
        ensure!(
            matches!(action, "time_pause" | "time_clear"),
            "不支持的时长设置"
        );
        conn.execute("DELETE FROM online_opt_in WHERE member_id=?1", [member])?;
        conn.execute("DELETE FROM visible_tabs WHERE member_id=?1", [member])?;
        conn.execute("DELETE FROM counted_seconds WHERE member_id=?1", [member])?;
        if action == "time_clear" {
            conn.execute("DELETE FROM online_days WHERE member_id=?1", [member])?;
        }
    }
    Ok(())
}

pub(super) fn summary(conn: &Connection, member: &str, now: i64) -> Result<Value> {
    let day = now.div_euclid(DAY);
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM online_opt_in WHERE member_id=?1),
          coalesce(sum(seconds) FILTER (WHERE day=?2),0),
          coalesce(sum(seconds) FILTER (WHERE day BETWEEN ?2-6 AND ?2),0),
          coalesce(sum(seconds),0), max(last_at)
          FROM online_days WHERE member_id=?1",
        params![member, day],
        |r| {
            Ok(
                json!({"enabled":r.get::<_,bool>(0)?, "today":r.get::<_,i64>(1)?,
            "week": r.get::<_,i64>(2)?, "total":r.get::<_,i64>(3)?,
            "last_at":r.get::<_,Option<i64>>(4)?}),
            )
        },
    )?)
}

impl Db {
    pub fn board_pulse(&self, member: &MemberRecord, tab: &str, leaving: bool) -> Result<()> {
        self.record_visible(member, tab, leaving, Utc::now().timestamp())
    }

    fn record_visible(
        &self,
        member: &MemberRecord,
        tab: &str,
        leaving: bool,
        now: i64,
    ) -> Result<()> {
        ensure!(
            tab.len() == 32 && tab.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效的看板会话"
        );
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let who = &member.id;
        let device: Option<String> = tx
            .query_row(
                "SELECT d.id FROM member_devices d JOIN online_opt_in e USING(member_id)
             JOIN members m ON d.member_id=m.id
             WHERE m.id=?1 AND m.revoked=0 AND d.digest=?2",
                params![who, member.token_hash],
                |r| r.get(0),
            )
            .optional()?;
        let Some(device) = device else { return Ok(()) };
        tx.execute("DELETE FROM visible_tabs WHERE seen < ?1", [now - MAX_GAP])?;
        tx.execute(
            "DELETE FROM counted_seconds WHERE moment < ?1",
            [now - MAX_GAP],
        )?;
        let last: Option<i64> = tx
            .query_row(
                "SELECT seen FROM visible_tabs WHERE member_id=?1 AND device_id=?2 AND tab=?3",
                params![who, device, tab],
                |r| r.get(0),
            )
            .optional()?;
        if leaving {
            tx.execute(
                "DELETE FROM visible_tabs WHERE member_id=?1 AND device_id=?2 AND tab=?3",
                params![who, device, tab],
            )?;
        } else {
            if last.is_none() {
                let open: i64 = tx.query_row(
                    "SELECT count(*) FROM visible_tabs WHERE member_id=?1",
                    [who],
                    |r| r.get(0),
                )?;
                if open >= 32 {
                    return Ok(());
                }
            }
            tx.execute(
                "INSERT INTO visible_tabs VALUES(?1,?2,?3,?4)
                ON CONFLICT(member_id,device_id,tab) DO UPDATE SET seen=max(excluded.seen,seen)",
                params![who, device, tab, now],
            )?;
        }
        if let Some(start) = last.filter(|s| *s < now && now - *s <= MAX_GAP) {
            credit(&tx, who, start, now)?;
        }
        tx.commit()?;
        Ok(())
    }
}

// Overlapping pings can arrive in different orders on two computers.
// The temporary set is bounded to a minute per member. Only the UTC day,
// first/last observed bounds and the union length persist in the vault DB.
fn credit(conn: &Connection, who: &str, mut start: i64, end: i64) -> Result<()> {
    let mut claim = conn.prepare_cached("INSERT OR IGNORE INTO counted_seconds VALUES(?1,?2)")?;
    while start < end {
        let day = start.div_euclid(DAY);
        let stop = end.min((day + 1) * DAY);
        let mut seconds = 0;
        for second in start..stop {
            seconds += claim.execute(params![who, second])?;
        }
        if seconds > 0 {
            conn.execute(
                "INSERT INTO online_days VALUES(?1,?2,?3,?4,?5)
                 ON CONFLICT(member_id,day) DO UPDATE SET
                    seconds=min(86400,seconds+excluded.seconds),
                    first_at=min(first_at,excluded.first_at),last_at=max(last_at,excluded.last_at)",
                params![who, day, seconds, start, stop],
            )?;
        }
        start = stop;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::auth::create_member;
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    fn stats(db: &Db, user: &str, now: i64) -> Value {
        summary(&db.conn.lock().unwrap(), user, now).unwrap()
    }
    #[test]
    fn consent_is_private_and_pause_clear_and_revocation_end_sessions() -> Result<()> {
        let db = Db::open_in_memory()?;
        let (owner, _) = create_member(&db, "a", "Member", false, None)?;
        let (admin, _) = create_member(&db, "b", "Admin", true, None)?;
        let personal = |action: &str| db.manage_devices(&owner, &json!({"action":action}));
        let clock = db.revisions()?;
        db.record_visible(&owner, A, false, 80)?;
        db.record_visible(&owner, A, false, 100)?;
        assert_eq!(personal("list")?["online"]["total"], 0);
        assert_eq!(personal("time_enable")?["online"]["enabled"], true);
        db.record_visible(&owner, A, false, 120)?;
        db.record_visible(&owner, A, false, 142)?;
        let other = db.manage_devices(&admin, &json!({"action":"list","member_id":"a"}))?;
        assert_eq!(other["online"]["total"], 0);
        assert_eq!(personal("time_pause")?["online"]["total"], 22);
        db.record_visible(&owner, A, true, 148)?;
        personal("time_enable")?;
        db.record_visible(&owner, A, false, 155)?;
        assert_eq!(personal("list")?["online"]["total"], 22);
        let clear = personal("time_clear")?;
        assert_eq!(clear["online"]["total"], 0);
        assert_eq!(clear["online"]["enabled"], false);
        assert_eq!(clear["online"]["last_at"], Value::Null);
        assert_eq!(clock, db.revisions()?);
        personal("time_enable")?;
        db.rotate_token("a", "next")?;
        assert!(personal("time_enable").is_err());
        assert_eq!(stats(&db, "a", 165)["enabled"], false);
        Ok(())
    }
    #[test]
    fn deduplicates_interleaved_devices_and_never_counts_hidden_gaps() -> Result<()> {
        let db = Db::open_in_memory()?;
        let (first, _) = create_member(&db, "member", "Test", false, None)?;
        db.conn.lock().unwrap().execute(
            "INSERT INTO member_devices(member_id,digest) VALUES('member','new')",
            [],
        )?;
        let second = db.device_member("member", "new")?.unwrap();
        db.manage_devices(&first, &json!({"action":"time_enable"}))?;
        assert!(db
            .record_visible(&first, "client-supplied-clock", false, 90)
            .is_err());
        db.record_visible(&first, A, false, 100)?;
        db.record_visible(&second, A, false, 105)?;
        db.record_visible(&second, A, false, 115)?;
        db.record_visible(&first, A, false, 120)?;
        db.record_visible(&first, B, false, 122)?;
        db.record_visible(&second, A, true, 125)?;
        db.record_visible(&first, B, true, 130)?;
        db.record_visible(&first, A, true, 131)?;
        db.record_visible(&first, A, true, 133)?;
        assert_eq!(stats(&db, "member", 133)["total"], 31);
        db.record_visible(&first, A, false, 141)?;
        db.record_visible(&first, A, false, 202)?;
        db.record_visible(&first, A, true, 212)?;
        let report = stats(&db, "member", 212);
        assert_eq!(report["total"], 41);
        assert_eq!(report["last_at"], 212);
        let rows: i64 =
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT count(*) FROM counted_seconds", [], |r| r.get(0))?;
        assert_eq!(rows, 10);
        Ok(())
    }
    #[test]
    fn splits_midnight_and_skips_downtime_after_restart() -> Result<()> {
        let temp = tempfile::TempDir::new()?;
        let path = temp.path().join("usage.db");
        let db = Db::open(&path)?;
        let (owner, _) = create_member(&db, "user", "Test", false, None)?;
        db.manage_devices(&owner, &json!({"action":"time_enable"}))?;
        db.record_visible(&owner, A, false, DAY - 8)?;
        db.record_visible(&owner, A, false, DAY + 12)?;
        assert_eq!(stats(&db, "user", DAY + 12)["today"], 12);
        assert_eq!(stats(&db, "user", DAY + 12)["week"], 20);
        drop(db);
        let db = Db::open(&path)?;
        db.record_visible(&owner, A, false, DAY + 34)?;
        db.record_visible(&owner, A, true, DAY + 40)?;
        let after = stats(&db, "user", DAY + 40);
        assert_eq!(after["today"], 18);
        assert_eq!(after["total"], 26);
        assert_eq!(stats(&db, "user", 7 * DAY)["week"], 18);
        assert_eq!(stats(&db, "user", 8 * DAY)["week"], 0);
        Ok(())
    }
}
