//! Only the panel can authorize a fixed set of new, individually checked notes.
//! The worker has no access to local files or AI. It holds the same single-writer
//! lock as interactive confirmation for one item at a time, including recovery.
use super::*;

pub(super) fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS note_publications(
           member_id TEXT NOT NULL, id TEXT NOT NULL, device TEXT NOT NULL,
           hash TEXT NOT NULL, items TEXT NOT NULL, total INTEGER NOT NULL,
           completed INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL DEFAULT 'queued',
           message TEXT NOT NULL DEFAULT '', dismissed INTEGER NOT NULL DEFAULT 0,
           PRIMARY KEY(member_id,id)
         );
         CREATE UNIQUE INDEX IF NOT EXISTS note_active_publication
           ON note_publications(member_id) WHERE state IN ('queued','writing');
         CREATE TRIGGER IF NOT EXISTS publication_start AFTER INSERT ON note_publications BEGIN
           INSERT INTO note_clock VALUES(new.member_id,1)
           ON CONFLICT(member_id) DO UPDATE SET rev=rev+1;
         END;
         CREATE TRIGGER IF NOT EXISTS publication_change AFTER UPDATE ON note_publications
           WHEN new.state != 'writing' BEGIN
           UPDATE note_clock SET rev=rev+1 WHERE member_id=new.member_id;
         END;",
    )?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    draft_id: String,
    guard: String,
}

struct Queue {
    state: String,
    items: Vec<Item>,
    completed: usize,
    device: String,
}

fn batch_key(args: &Value) -> Result<&str> {
    let key = field(args, "batch_id")?;
    ensure!(
        (12..=80).contains(&key.len())
            && key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
        "发布任务编号无效。"
    );
    Ok(key)
}

impl CoreService {
    // No note or guard contents are included in a public tool response.
    pub(super) fn publication_status(&self, owner: &str, id: Option<&str>) -> Result<Value> {
        let db = self.db.conn.lock().unwrap();
        let row=db.query_row("SELECT id,state,completed,total,message,items FROM note_publications
            WHERE member_id=?1 AND ((?2 IS NULL AND dismissed=0) OR id=?2) ORDER BY rowid DESC LIMIT 1",
            params![owner,id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,usize>(2)?,
                r.get::<_,usize>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?))).optional()?;
        let Some((id, state, completed, total, message, items)) = row else {
            return Ok(Value::Null);
        };
        let pending: Vec<_> = serde_json::from_str::<Vec<Item>>(&items)?
            .into_iter()
            .skip(completed)
            .map(|i| i.draft_id)
            .collect();
        Ok(
            json!({"id":id,"state":state,"completed":completed,"total":total,"message":message,"pending":pending}),
        )
    }

    pub(super) fn start_publication(&self, actor: &MemberRecord, args: &Value) -> Result<Value> {
        let owner = &actor.id;
        let key = batch_key(args)?;
        let items: Vec<Item> = serde_json::from_value(args["items"].clone())?;
        ensure!(
            (1..=PENDING_LIMIT).contains(&items.len()),
            "请一次选择 1 到 50 篇笔记。"
        );
        let hash = content_sha256(&serde_json::to_string(&items)?);
        let existing: Option<String> = self
            .db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT hash FROM note_publications WHERE member_id=?1 AND id=?2",
                params![owner, key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev) = existing {
            ensure!(prev == hash, "这次确认的笔记已变化，请重新核对。");
            return self.publication_status(owner, Some(key));
        }
        let device: String = {
            let db = self.db.conn.lock().unwrap();
            ensure!(!db.query_row("SELECT EXISTS(SELECT 1 FROM note_publications WHERE member_id=?1 AND state IN ('queued','writing'))",
                [owner],|r|r.get::<_,bool>(0))?,"已有发布任务进行中，请先刷新进度。");
            db.query_row(
                "SELECT id FROM member_devices WHERE member_id=?1 AND digest=?2",
                params![owner, actor.token_hash],
                |r| r.get(0),
            )
            .optional()?
            .context("设备授权已变化，请重新打开看板。")?
        };
        let window = self
            .db
            .write_window(owner, self.config.member_hourly_limit)?;
        ensure!(
            items.len() <= window.remaining,
            "本小时还可发布 {} 篇，请减少选择或稍后重试。",
            window.remaining
        );
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut ordered = Vec::new();
        for item in items {
            ensure!(ids.insert(item.draft_id.clone()), "请勿重复选择笔记。");
            let checked = self.inspect_draft(actor, &item.draft_id, true, true)?;
            ensure!(
                checked["bulk_eligible"] == true && checked["guard"] == item.guard,
                conflict()
            );
            let impact = &checked["impact"];
            ensure!(
                paths.insert(field(impact, "raw_path")?.to_owned()),
                "选中的笔记有相同原稿路径，请分开核对。"
            );
            for page in impact["pages"].as_array().context("缺少 Wiki")? {
                ensure!(
                    paths.insert(field(page, "slug")?.to_owned()),
                    "多篇笔记涉及同一 Wiki，请逐篇核对。"
                );
            }
            ordered.push((field(impact, "note_date")?.to_owned(), item));
        }
        ordered.sort_by(|a, b| a.0.cmp(&b.0));
        let list: Vec<_> = ordered.into_iter().map(|(_, item)| item).collect();
        let encoded = serde_json::to_string(&list)?;
        {
            let mut db = self.db.conn.lock().unwrap();
            let tx = db.transaction()?;
            tx.execute("UPDATE note_publications SET dismissed=1 WHERE member_id=?1 AND dismissed=0 AND state IN ('done','stopped')",[owner])?;
            tx.execute("INSERT INTO note_publications(member_id,id,device,hash,items,total) VALUES(?1,?2,?3,?4,?5,?6)",
                params![owner,key,device,hash,encoded,list.len()])?;
            tx.commit()?;
        }
        // Launch inside the owned blocking operation, before returning the
        // receipt. A disconnected HTTP caller cannot cancel this hand-off.
        self.drive_publication(owner.clone(), key.to_owned());
        self.publication_status(owner, Some(key))
    }

    pub(super) fn control_publication(&self, owner: &str, args: &Value) -> Result<Value> {
        let key = batch_key(args)?;
        let sql = if args["action"] == "stop_batch" {
            "UPDATE note_publications SET state='stopped',message='已停止，未发布的笔记仍在待确认。',items='[]',device=''
                WHERE member_id=?1 AND id=?2 AND state='queued'"
        } else {
            "UPDATE note_publications SET dismissed=1 WHERE member_id=?1 AND id=?2 AND state IN ('done','stopped')"
        };
        self.db
            .conn
            .lock()
            .unwrap()
            .execute(sql, params![owner, key])?;
        self.publication_status(owner, Some(key))
    }

    pub(in crate::core::service) fn resume_publications(&self) -> Result<()> {
        let rows = {
            let db = self.db.conn.lock().unwrap();
            let mut query = db.prepare(
                "SELECT member_id,id FROM note_publications WHERE state IN ('queued','writing')",
            )?;
            let jobs =
                query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            jobs.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (owner, id) in rows {
            self.drive_publication(owner, id);
        }
        Ok(())
    }

    fn drive_publication(&self, owner: String, id: String) {
        let service = self.clone();
        tokio::spawn(async move {
            loop {
                let owner = owner.clone();
                let id = id.clone();
                match service
                    .write_task(move |s| s.publish_one(&owner, &id))
                    .await
                {
                    Ok(true) => tokio::task::yield_now().await,
                    Ok(false) => break,
                    Err(error) => {
                        tracing::error!(%error,"notebook publication interrupted, leaving durable state for recovery");
                        break;
                    }
                }
            }
        });
    }

    fn publish_one(&self, owner: &str, id: &str) -> Result<bool> {
        let row=self.db.conn.lock().unwrap().query_row(
            "SELECT state,items,completed,device FROM note_publications WHERE member_id=?1 AND id=?2 AND state IN ('queued','writing')",
            params![owner,id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,usize>(2)?,r.get::<_,String>(3)?))).optional()?;
        let Some((state, items, completed, device)) = row else {
            return Ok(false);
        };
        let job = Queue {
            state,
            items: serde_json::from_str(&items)?,
            completed,
            device,
        };
        let item = job
            .items
            .get(job.completed)
            .context("invalid publication position")?;
        let result = self.publish_item(owner, id, &job, item);
        let (count, message) = match result {
            Ok(value) if value["sync_pending"] == true => (
                completed + 1,
                "已保存当前笔记，Git 同步待重试。已停止后续发布。".to_owned(),
            ),
            Ok(_) => (completed + 1, String::new()),
            Err(e) => {
                let msg = if e.is::<SubmissionLimit>() {
                    "本小时可用次数不足，请稍后核对剩余笔记。"
                } else if job.state == "writing" {
                    "服务曾中断，未获得可靠回执。请核对已发布与待确认，未自动重发。"
                } else if e.to_string().contains("设备授权已失效") {
                    "设备授权已失效，未继续发布。"
                } else {
                    "笔记、授权或同步状态发生变化，已停止后续发布。请核对已发布与待确认。"
                };
                (completed, msg.to_owned())
            }
        };
        let next = if !message.is_empty() {
            "stopped"
        } else if count == job.items.len() {
            "done"
        } else {
            "queued"
        };
        self.db.conn.lock().unwrap().execute(
            "UPDATE note_publications SET completed=?3,state=?4,message=?5,
             items=CASE WHEN ?4='queued' THEN items ELSE '[]' END,
             device=CASE WHEN ?4='queued' THEN device ELSE '' END WHERE member_id=?1 AND id=?2",
            params![owner, id, count, next, message],
        )?;
        Ok(next == "queued")
    }

    fn publish_item(&self, owner: &str, id: &str, job: &Queue, item: &Item) -> Result<Value> {
        let d = self.load_draft(owner, &item.draft_id)?;
        ensure!(d.guard == item.guard, conflict());
        if d.summary["status"] == "confirmed" {
            return Ok(serde_json::from_str(&d.result)?);
        }
        ensure!(d.summary["status"] == "pending", conflict());
        // A crash inside Git or between commit and receipt is ambiguous. Only
        // consume a previously saved result here. Never blindly repeat it.
        if job.state == "writing" {
            let key: String = self
                .db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT request_id FROM note_imports WHERE member_id=?1 AND draft_id=?2",
                    params![owner, item.draft_id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_else(|| format!("notebook:{}", item.draft_id));
            let p: Proposal = serde_json::from_str(&d.payload)?;
            let mut req = p.request.context("missing proposal")?;
            req.log_summary = None;
            let hash = content_sha256(&serde_json::to_string(&req)?);
            let saved = self
                .db
                .receipt(owner, &key, Some(&hash))?
                .context("missing publication receipt")?;
            let result: CommitKnowledgeResult = serde_json::from_str(&saved)?;
            let response = json!({"id":item.draft_id,"status":"confirmed","operation":"publish","raw_path":result.raw_path,
                "wiki_pages":result.wiki_pages,"commit_hash":result.commit_hash,"sync_pending":result.sync_pending});
            finish(
                &self.db.conn.lock().unwrap(),
                &item.draft_id,
                owner,
                &response,
            )?;
            return Ok(response);
        }
        let actor=self.db.conn.lock().unwrap().query_row(
            "SELECT m.id,m.display_name,m.role,m.light_color,m.dark_color,d.digest,m.revoked,m.created_at
             FROM members m JOIN member_devices d ON d.member_id=m.id
             WHERE m.id=?1 AND m.revoked=0 AND d.id=?2",
            params![owner,job.device],crate::core::db::map_member).optional()?.context("设备授权已失效")?;
        let check = self.inspect_draft(&actor, &item.draft_id, true, true)?;
        ensure!(
            check["bulk_eligible"] == true && check["guard"] == item.guard,
            conflict()
        );
        let changed=self.db.conn.lock().unwrap().execute(
            "UPDATE note_publications SET state='writing' WHERE member_id=?1 AND id=?2 AND state='queued' AND completed=?3",
            params![owner,id,job.completed])?;
        ensure!(changed == 1, conflict());
        self.confirm_draft(
            &actor,
            &json!({"draft_id":item.draft_id,"guard":item.guard}),
        )
    }
}
