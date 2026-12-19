//! Member-scoped notebook. A draft never enters the shared vault or its indexes.
//! Both the agent and the app can propose. Only a reviewed app draft can be
//! applied, under the same lock and checks as a normal knowledge submission.
mod publication;
mod shelf;
mod transfer;

use super::*;
use crate::core::{reject, revisions, vault};
use anyhow::ensure;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const PENDING_LIMIT: usize = 50;
const ORGANIZE_WIKI: &str =
    "为这篇笔记新建或补充中文 Wiki，保留个人观点、疑问和来源，按原文的详略整理。";

fn wiki_required() -> anyhow::Error {
    reject(
        "wiki_required",
        "这篇笔记还没有 Wiki。请在「我的笔记 → 待确认」中先交给 Agent 整理。",
    )
}

pub(in crate::core) fn migrate_notebook(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS note_drafts(
            id TEXT PRIMARY KEY, member_id TEXT NOT NULL, created TEXT NOT NULL,
            origin TEXT NOT NULL, operation TEXT NOT NULL, title TEXT NOT NULL,
            target TEXT NOT NULL, reason TEXT NOT NULL, status TEXT NOT NULL,
            guard TEXT NOT NULL, payload TEXT NOT NULL, result TEXT NOT NULL DEFAULT ''
         );
         CREATE INDEX IF NOT EXISTS note_pending ON note_drafts(member_id,status,created);
         CREATE TABLE IF NOT EXISTS note_imports(
            member_id TEXT NOT NULL, request_id TEXT NOT NULL, draft_id TEXT NOT NULL UNIQUE,
            fingerprint TEXT NOT NULL, PRIMARY KEY(member_id,request_id)
         );
         CREATE TABLE IF NOT EXISTS withdrawn_receipts(
            member_id TEXT NOT NULL, request_id TEXT NOT NULL, root TEXT NOT NULL, result TEXT NOT NULL,
            PRIMARY KEY(member_id,request_id)
         );
         CREATE TABLE IF NOT EXISTS note_clock(member_id TEXT PRIMARY KEY, rev INTEGER NOT NULL);
         CREATE TRIGGER IF NOT EXISTS new_proposal AFTER INSERT ON note_drafts BEGIN
             INSERT INTO note_clock VALUES(new.member_id,1)
             ON CONFLICT(member_id) DO UPDATE SET rev=rev+1;
         END;
         CREATE TRIGGER IF NOT EXISTS end_proposal AFTER UPDATE OF status ON note_drafts BEGIN
             UPDATE note_clock SET rev=rev+1 WHERE member_id=new.member_id;
         END;
         CREATE TABLE IF NOT EXISTS withdrawn_files(
            path TEXT NOT NULL, member_id TEXT NOT NULL, root TEXT NOT NULL,
            title TEXT NOT NULL, note_date TEXT NOT NULL, version INTEGER NOT NULL,
            body TEXT NOT NULL, withdrawn_at TEXT NOT NULL,
            PRIMARY KEY(member_id,root,path)
         );
         CREATE UNIQUE INDEX IF NOT EXISTS withdrawn_raw_path ON withdrawn_files(path) WHERE version>0;
         CREATE INDEX IF NOT EXISTS withdrawn_member ON withdrawn_files(member_id,root,version);
         CREATE TABLE IF NOT EXISTS note_journal(
            singleton INTEGER PRIMARY KEY CHECK(singleton=1),
            draft_id TEXT NOT NULL, member_id TEXT NOT NULL, root TEXT NOT NULL,
            operation TEXT NOT NULL, subject TEXT NOT NULL
         );",
    )?;
    publication::migrate(conn)
}

impl Db {
    pub(in crate::core) fn is_withdrawn(&self, path: &str) -> Result<bool> {
        Ok(self.conn.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM withdrawn_files WHERE path=?1 AND version>0)",
            [path],
            |r| r.get(0),
        )?)
    }

    pub fn notebook_clock(&self, member: &str) -> Result<Value> {
        Ok(self.conn.lock().unwrap().query_row(
            "SELECT COALESCE((SELECT rev FROM note_clock WHERE member_id=?1),0),
             (SELECT count(*) FROM note_drafts WHERE member_id=?1 AND status='pending')",
            [member],
            |r| {
                let count = r.get::<_,usize>(1)?;
                Ok(json!({"rev":r.get::<_,i64>(0)?, "pending":count, "available":PENDING_LIMIT.saturating_sub(count)}))
            },
        )?)
    }
}

#[derive(Serialize, Deserialize)]
struct Proposal {
    request: Option<CommitKnowledgeRequest>,
    impact: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edit: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<Value>,
}

struct Draft {
    summary: Value,
    guard: String,
    payload: String,
    result: String,
}

fn summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id":r.get::<_,String>("id")?, "operation":r.get::<_,String>("operation")?,
        "title":r.get::<_,String>("title")?, "reason":r.get::<_,String>("reason")?,
        "target":r.get::<_,String>("target")?, "status":r.get::<_,String>("status")?,
        "created":r.get::<_,String>("created")?, "origin":r.get::<_,String>("origin")?,
    }))
}

fn field<'a>(args: &'a Value, name: &str) -> Result<&'a str> {
    args[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| reject("invalid_request", format!("缺少 {name}")))
}

fn conflict() -> anyhow::Error {
    reject(
        "draft_conflict",
        "笔记、关联页面或待确认内容已变化，请刷新后重新预览。",
    )
}

impl CoreService {
    pub(crate) async fn notebook(
        &self,
        member: &MemberRecord,
        args: Value,
        app: bool,
    ) -> Result<Value> {
        let actor = member.clone();
        let action = field(&args, "action")?.to_owned();
        if matches!(
            action.as_str(),
            "confirm"
                | "discard"
                | "request_edit"
                | "publish_batch"
                | "stop_batch"
                | "dismiss_batch"
        ) && !app
        {
            bail!(reject(
                "manual_confirmation_required",
                "请在「我的笔记」中查看并确认，Agent 不能代为确认或丢弃。"
            ));
        }
        if action == "confirm" {
            return self
                .write_task(move |s| s.confirm_draft(&actor, &args))
                .await;
        }
        // Reading private drafts should neither invalidate the shared snapshot
        // nor race a cross-device confirm or a Git publication.
        let guard = self.write_lock.clone().lock_owned().await;
        let s = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard=guard;
            let owner=&actor.id;
            match action.as_str() {
                "list"=>{
                    let mut out=s.shelf(owner)?;
                    if app {
                        out["publication"]=s.publication_status(owner,None)?;
                        // An opaque device namespace for local-only editor recovery.
                        // Never return the credential or use a shared account name alone.
                        let device: Option<String> = s.db.conn.lock().unwrap().query_row(
                            "SELECT id FROM member_devices WHERE member_id=?1 AND digest=?2",
                            params![owner,actor.token_hash],|r|r.get(0)).optional()?;
                        if let Some(device)=device {
                            out["storage_scope"]=json!(content_sha256(&format!("notebook:{owner}:{device}")));
                        }
                    }
                    Ok(out)
                }
                "publish_batch" => s.start_publication(&actor,&args),
                "stop_batch" | "dismiss_batch" => s.control_publication(owner,&args),
                "get" if args["draft_id"].is_string()=>s.inspect_draft(&actor, field(&args,"draft_id")?, app, false),
                "batch" if app=>{
                    let ids: Vec<String> = serde_json::from_value(args["draft_ids"].clone())?;
                    ensure!((1..=50).contains(&ids.len()), "一次可核对 1 到 50 篇笔记。");
                    let mut items = BTreeMap::new();
                    for id in ids {
                        ensure!(!items.contains_key(&id), "请勿重复选择笔记。");
                        let view = s.inspect_draft(&actor, &id, true, true)?;
                        items.insert(id, view);
                    }
                    let quota = s.db.write_window(owner, s.config.member_hourly_limit)?;
                    Ok(json!({"items":items,"quota":quota}))
                },
                "get"=>s.note_detail(owner,field(&args,"target")?),
                "prepare"=>s.prepare_draft(&actor,&args,app),
                "request_edit"=>s.request_edit(owner,&args),
                "status" if args["draft_id"].is_string()=>s.draft_status(owner,field(&args,"draft_id")?),
                "status"=>s.receipt_status(owner,&args),
                "discard"=>{
                    let (id,guard)=(field(&args,"draft_id")?,field(&args,"guard")?);
                    let n=s.db.conn.lock().unwrap().execute(
                        "UPDATE note_drafts SET status='discarded',payload='',reason='',title='',target=''
                         WHERE id=?1 AND member_id=?2 AND guard=?3 AND status='pending'
                         AND NOT EXISTS(SELECT 1 FROM note_journal WHERE draft_id=?1)",params![id,owner,guard])?;
                    ensure!(n==1,conflict());
                    Ok(json!({"status":"discarded","id":id}))
                }
                _=>bail!(reject("invalid_request","未知的笔记管理操作")),
            }
        }).await?
    }

    pub(super) fn ensure_unreserved(&self, owner: &str, key: &str) -> Result<()> {
        let used: bool = self.db.conn.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM note_imports WHERE member_id=?1 AND request_id=?2)",
            params![owner, key],
            |r| r.get(0),
        )?;
        ensure!(
            !used && !key.starts_with("notebook:"),
            reject(
                "manual_confirmation_required",
                "这是待确认区的投稿编号，请在「我的笔记」里查看进度。"
            )
        );
        Ok(())
    }

    fn receipt_status(&self, owner: &str, args: &Value) -> Result<Value> {
        let ids = args["request_ids"].as_array().context("需要 request_ids")?;
        ensure!((1..=100).contains(&ids.len()), "一次可核对 1 至 100 个回执");
        let conn = self.db.conn.lock().unwrap();
        let mut q = conn.prepare(
            "SELECT CASE WHEN result='' THEN 'withdrawn' ELSE 'saved' END,
             CASE WHEN json_valid(result) THEN json_extract(result,'$.raw_path') END
            FROM submission_receipts WHERE member_id=?1 AND request_id=?2",
        )?;
        let mut proposed = conn.prepare(
            "SELECT d.id,d.status FROM note_imports i JOIN note_drafts d ON d.id=i.draft_id
            WHERE i.member_id=?1 AND i.request_id=?2 AND d.member_id=?1",
        )?;
        let mut drafts = BTreeMap::new();
        let mut statuses = BTreeMap::new();
        let mut paths = BTreeMap::new();
        for k in ids {
            let id = k
                .as_str()
                .filter(|s| s.len() <= 128)
                .context("无效的回执编号")?;
            let state = q
                .query_row(params![owner, id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
                })
                .optional()?;
            if let Some((state, path)) = state {
                if let Some(path) = path {
                    paths.insert(id, path);
                }
                statuses.insert(id, state);
            } else if let Some((draft, status)) = proposed
                .query_row(params![owner, id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .optional()?
            {
                if status == "pending" {
                    drafts.insert(id, draft);
                }
                statuses.insert(id, status);
            } else {
                statuses.insert(id, "unknown".into());
            }
        }
        Ok(json!({"statuses":statuses,"drafts":drafts,"paths":paths}))
    }

    fn load_draft(&self, owner: &str, id: &str) -> Result<Draft> {
        self.db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT * FROM note_drafts WHERE id=?1 AND member_id=?2",
                params![id, owner],
                |r| {
                    Ok(Draft {
                        summary: summary(r)?,
                        guard: r.get("guard")?,
                        payload: r.get("payload")?,
                        result: r.get("result")?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| {
                reject(
                    "draft_missing",
                    "未找到这项待确认内容，可能已在其他设备处理。",
                )
            })
    }

    fn draft_status(&self, owner: &str, id: &str) -> Result<Value> {
        let draft = self.load_draft(owner, id)?;
        let mut result = draft.summary;
        if !draft.result.is_empty() {
            result["result"] = serde_json::from_str(&draft.result)?;
        }
        Ok(result)
    }

    // UI guards never reach the agent. Issue a separate single-use edit
    // capability scoped to this member, suggestion and feedback round.
    fn request_edit(&self, owner: &str, args: &Value) -> Result<Value> {
        let id = field(args, "draft_id")?;
        let guard = field(args, "guard")?;
        let text = field(args, "feedback")?.trim();
        ensure!(
            !text.is_empty() && text.chars().count() <= 800,
            "请填写 1 到 800 字的修改意见。"
        );
        let d = self.load_draft(owner, id)?;
        ensure!(
            d.guard == guard
                && d.summary["operation"] == "publish"
                && d.summary["status"] == "pending",
            conflict()
        );
        let mut p: Proposal = serde_json::from_str(&d.payload)?;
        let ticket = format!("edit-{:032x}", rand::random::<u128>());
        p.edit = Some(json!({"ticket":ticket,"feedback":text}));
        let n = self.db.conn.lock().unwrap().execute(
            "UPDATE note_drafts SET payload=?4, status='pending'
             WHERE id=?1 AND member_id=?2 AND guard=?3 AND status='pending'
             AND NOT EXISTS(SELECT 1 FROM note_journal WHERE draft_id=?1)",
            params![id, owner, guard, serde_json::to_string(&p)?],
        )?;
        ensure!(n == 1, conflict());
        Ok(json!({"ticket":ticket,"id":id}))
    }

    fn inspect_draft(
        &self,
        actor: &MemberRecord,
        id: &str,
        app: bool,
        compact: bool,
    ) -> Result<Value> {
        let d = self.load_draft(&actor.id, id)?;
        ensure!(d.summary["status"] == "pending", conflict());
        let p: Proposal = serde_json::from_str(&d.payload)?;
        let preview = self.preview(
            actor,
            field(&d.summary, "operation")?,
            d.summary["target"].as_str().unwrap_or(""),
            p.request.as_ref(),
        );
        let stale = preview.as_ref().is_ok_and(|v| v != &p.impact) || preview.is_err();
        // One bounded read covers the visible selection. No source text, Wiki
        // bodies or previous versions travel until a member expands one note.
        if compact {
            let eligible = !stale
                && p.edit.is_none()
                && d.summary["operation"] == "publish"
                && p.impact["raw_reused"] == false
                && p.request.as_ref().is_some_and(|req| {
                    req.raw
                        .as_ref()
                        .is_some_and(|r| r.revision_of.is_none() && r.kind != "handwritten")
                        && !req.wiki_updates.is_empty()
                        && req
                            .wiki_updates
                            .iter()
                            .all(|u| u.base_sha.as_deref().is_none_or(str::is_empty))
                });
            let pages: Vec<_> = p.impact["pages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| json!({"slug":v["slug"],"title":v["title"],"policy":v["policy"]}))
                .collect();
            return Ok(
                json!({"draft":d.summary,"stale":stale,"bulk_eligible":eligible,
                "guard":if eligible {Some(d.guard)} else {None},
                "impact":{"title":p.impact["title"],"raw_path":p.impact["raw_path"],
                          "note_date":p.impact["note_date"],"pages":pages}}),
            );
        }
        let mut view =
            json!({"draft":d.summary,"impact":p.impact,"request":p.request,"stale":stale});
        if let Some(edit) = p.edit {
            view["edit"] = edit;
        }
        if let Err(e) = preview {
            view["warning"] = json!(e.to_string());
        }
        if app {
            view["guard"] = json!(d.guard);
            if let Some(previous) = p.previous {
                view["previous"] = previous;
            }
            // Previous bodies are needed for a visual comparison only. They
            // never appear in the shelf, the Agent navigation or the event log.
            if let Some(req) = p.request.as_ref() {
                view["quota"] = json!(self
                    .db
                    .write_window(&actor.id, self.config.member_hourly_limit)?);
                let mut before = BTreeMap::new();
                let targets = req
                    .wiki_updates
                    .iter()
                    .filter(|u| u.base_sha.is_some())
                    .map(|u| u.slug.as_str())
                    .chain(req.raw.iter().filter_map(|r| r.revision_of.as_deref()));
                for t in targets {
                    if let Ok(items) = self.read_targets(actor, &[t.to_owned()], false, false) {
                        if let Some(i) = items.first() {
                            before.insert(t, i.markdown.clone());
                        }
                    }
                }
                view["before"] = json!(before);
            }
        }
        Ok(view)
    }

    fn prepare_draft(&self, actor: &MemberRecord, args: &Value, app: bool) -> Result<Value> {
        let owner = &actor.id;
        let op = args["operation"].as_str().unwrap_or("publish");
        let target = args["target"].as_str().unwrap_or("");
        let reason = args["reason"].as_str().unwrap_or("").trim();
        ensure!(reason.chars().count() <= 400, "说明请控制在 400 字以内");
        let mut request: Option<CommitKnowledgeRequest> =
            serde_json::from_value(args["request"].clone())?;
        if let Some(r) = &mut request {
            r.log_summary = None;
        }
        let mut edit_guard = None;
        let mut previous = None;
        if let Some(ticket) = args["edit_ticket"].as_str() {
            let d = self.load_draft(owner, field(args, "draft_id")?)?;
            ensure!(
                !app && op == "publish"
                    && d.summary["operation"] == "publish"
                    && d.summary["status"] == "pending",
                conflict()
            );
            let old: Proposal = serde_json::from_str(&d.payload)?;
            let edit = old.edit.context("请先在待确认页提出修改意见。")?;
            ensure!(edit["ticket"] == ticket, conflict());
            let prior = old.request.context("需要已有的待确认笔记。")?;
            let next = request.as_mut().context("需要完整的建议稿。")?;
            // A ticket can only supply Wiki changes. Reuse the exact private
            // original so the model need not echo it back (or risk altering it).
            if next.raw.is_none() {
                next.raw.clone_from(&prior.raw);
            }
            ensure!(
                serde_json::to_value(&prior.raw)? == serde_json::to_value(&next.raw)?,
                reject("original_changed", "修改润色建议时须完整保留原稿及日期。")
            );
            ensure!(!next.wiki_updates.is_empty(), wiki_required());
            if !prior.wiki_updates.is_empty() {
                previous =
                    Some(json!({"feedback":edit["feedback"],"wiki_updates":prior.wiki_updates}));
            }
            edit_guard = Some(d.guard);
        }
        let request_id = args["request_id"].as_str();
        let fingerprint = if let Some(key) = request_id {
            ensure!(
                op == "publish"
                    && !args["draft_id"].is_string()
                    && (1..=128).contains(&key.len())
                    && !key.starts_with("notebook:")
                    && key
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-:".contains(&c)),
                reject("invalid_request_id", "请为本次投稿使用独立的请求编号。")
            );
            let hash = content_sha256(&serde_json::to_string(&request)?);
            let old=self.db.conn.lock().unwrap().query_row(
                "SELECT draft_id,fingerprint FROM note_imports WHERE member_id=?1 AND request_id=?2",
                params![owner,key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
            if let Some((draft, prior)) = old {
                ensure!(
                    prior == hash,
                    reject("request_id_conflict", "此请求编号已用于其他投稿。")
                );
                let d = self.load_draft(owner, &draft)?;
                ensure!(
                    d.summary["status"] == "pending",
                    reject(
                        "request_completed",
                        "该请求已处理，请先查 notes 的 status。"
                    )
                );
                let p: Proposal = serde_json::from_str(&d.payload)?;
                let mut out = json!({"id":draft,"draft_id":draft,"status":"pending","title":d.summary["title"],
                    "operation":op,"impact":p.impact});
                if app {
                    out["edit"] = json!(p.edit);
                }
                return Ok(out);
            }
            ensure!(
                self.db.receipt(owner, key, None)?.is_none(),
                reject("request_id_conflict", "该编号已有回执，请先核对本次导入。")
            );
            Some(hash)
        } else {
            None
        };
        let impact = self.preview(actor, op, target, request.as_ref())?;
        // Persist the effective origin and day shown in the preview. Revisions
        // can inherit handwriting even if a client sends its default "note".
        // A new undated original must not silently move at UTC midnight.
        if let Some(raw) = request.as_mut().and_then(|r| r.raw.as_mut()) {
            if impact["kind"] == "handwritten" {
                raw.kind = "handwritten".into();
            }
            if raw.note_date.is_none() && impact["raw_reused"] == false {
                raw.note_date = Some(field(&impact, "note_date")?.to_owned());
            }
        }
        let title = field(&impact, "title")?;
        let canonical = impact["root"].as_str().unwrap_or("");
        let needs_wiki = request
            .as_ref()
            .is_some_and(|r| r.raw.is_some() && r.wiki_updates.is_empty());
        // The editor has one hand-off. Persist its ticket atomically with the
        // private note, so closing the tab or losing the reply is recoverable.
        let edit = (app && needs_wiki).then(|| {
            json!({
                "ticket":format!("edit-{:032x}",rand::random::<u128>()),
                "feedback":ORGANIZE_WIKI
            })
        });
        let data = serde_json::to_string(&Proposal {
            request,
            impact: impact.clone(),
            edit: edit.clone(),
            previous,
        })?;
        ensure!(
            data.len() <= self.config.max_md_bytes.saturating_mul(4),
            "一次预览过大，请分批准备"
        );
        let id = format!("d-{:032x}", rand::random::<u128>());
        let guard = format!("{:032x}", rand::random::<u128>());
        let origin = if app { "manual" } else { "agent" };
        let created = Utc::now().to_rfc3339();
        {
            let mut conn = self.db.conn.lock().unwrap();
            let tx = conn.transaction()?;
            if let Some(replaced) = args["draft_id"].as_str() {
                ensure!(
                    app || edit_guard.is_some(),
                    reject(
                        "manual_confirmation_required",
                        "Agent 可另存新建议，不能覆盖他人已核对的笔记。"
                    )
                );
                let token = match &edit_guard {
                    Some(value) => value.as_str(),
                    None => field(args, "guard")?,
                };
                let n=tx.execute(
                    "UPDATE note_drafts SET status='replaced',payload='',reason='',title='',target='',result=?4
                     WHERE id=?1 AND member_id=?2 AND guard=?3 AND status='pending' AND operation='publish'
                     AND NOT EXISTS(SELECT 1 FROM note_journal WHERE draft_id=?1)",params![replaced,owner,token,json!({"replacement":id}).to_string()])?;
                ensure!(n == 1 && op == "publish", conflict());
                tx.execute(
                    "UPDATE note_imports SET draft_id=?3 WHERE member_id=?1 AND draft_id=?2",
                    params![owner, replaced, id],
                )?;
            }
            let (count, bytes): (usize, usize) = tx.query_row(
                "SELECT count(*),COALESCE(sum(length(CAST(payload AS BLOB))),0)
                 FROM note_drafts WHERE member_id=?1 AND status='pending'",
                [owner],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            ensure!(
                count < PENDING_LIMIT && bytes + data.len() <= 64 * 1024 * 1024,
                reject("too_many_drafts", "待确认区已满，请先处理待确认的笔记。")
            );
            tx.execute("INSERT INTO note_drafts(id,member_id,created,origin,operation,title,target,reason,status,guard,payload)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'pending',?9,?10)",
                params![id,owner,created,origin,op,title,canonical,reason,guard,data])?;
            if let Some(key) = request_id {
                tx.execute("INSERT INTO note_imports(member_id,request_id,draft_id,fingerprint) VALUES(?1,?2,?3,?4)",
                    params![owner,key,id,fingerprint])?;
            }
            tx.commit()?;
        }
        let next = if needs_wiki {
            "已保存个人笔记。请在「我的笔记 → 待确认」中整理 Wiki，核对后才能发布。"
        } else {
            "在 CoLib 标签页打开 notebook，使用 draft_id 展示待确认详情。由本人核对后确认。"
        };
        let mut reply = json!({"id":id,"draft_id":id,"status":"pending","title":title,"operation":op,
            "impact":impact,"next":next});
        if let Some(edit) = edit {
            reply["edit"] = edit;
        }
        Ok(reply)
    }

    fn preview(
        &self,
        actor: &MemberRecord,
        op: &str,
        target: &str,
        req: Option<&CommitKnowledgeRequest>,
    ) -> Result<Value> {
        if matches!(op, "withdraw" | "restore") {
            ensure!(req.is_none(), "撤回或恢复时不能夹带投稿");
            return self.transfer_preview(&actor.id, target, op == "restore");
        }
        ensure!(op == "publish", reject("invalid_request", "未知的笔记操作"));
        let req = req.context("请提供要预览的原稿或完整 Wiki")?;
        ensure!(
            req.bounty.is_none() && (req.raw.is_some() || !req.wiki_updates.is_empty()),
            "笔记只能包含原稿和 Wiki，悬赏请单独操作。"
        );
        ensure!(req.wiki_updates.len() <= 16, "一次最多预览 16 页 Wiki");
        let now = Utc::now().date_naive();
        let today = now.to_string();
        let raw = req
            .raw
            .as_ref()
            .map(|r| self.plan_raw(&actor.id, r, now))
            .transpose()?;
        let revision = raw.as_ref().and_then(|r| r.revision.as_ref());
        let day = revision
            .map(|r| r.revised_on.as_str())
            .or_else(|| req.raw.as_ref().and_then(|r| r.note_date.as_deref()))
            .unwrap_or(&today);
        let wiki = self.validate_wiki_writes(actor, req, raw.as_ref(), day, &today)?;
        let mut pages = Vec::new();
        for (page, upd) in wiki.iter().zip(&req.wiki_updates) {
            let (fm, body) = parse_frontmatter(&page.rendered_text);
            pages.push(json!({
                "slug":page.slug,"title":extract_title(&fm,body,&page.rel_path),"path":page.rel_path,
                "policy":if upd.base_sha.as_deref().is_some_and(|x|!x.is_empty()){"update"}else{"create"},
                "hash":page.new_sha,"sources":fm.sources,"contributors":derive_contributors(&fm.sources,&[]),
                "links":fm.links,"updated":fm.updated
            }));
        }
        let mut impact = json!({"pages":pages});
        if let Some(r) = raw.as_ref() {
            let (fm, body) = vault::parse_raw_markdown(&r.text);
            let root = revision.map_or(r.path.as_str(), |v| v.root.as_str());
            impact["title"] = json!(extract_title(&fm, body, &r.path));
            impact["root"] = json!(root);
            impact["raw_path"] = json!(r.path);
            impact["raw_hash"] = json!(content_sha256(&r.text));
            impact["raw_reused"] = json!(r.reused);
            impact["note_date"] = json!(r.day);
            impact["kind"] = json!(fm.tags.first());
            impact["version"] = json!(revision.map_or(1, |v| v.number));
            if let Some(previous) = req
                .raw
                .as_ref()
                .and_then(|input| input.revision_of.as_ref())
            {
                let bytes = fs::read_to_string(safe_vault_path(&self.config.vault_dir, previous)?)?;
                impact["parent_hash"] = json!(content_sha256(&bytes));
            }
        } else {
            impact["title"] = pages[0]["title"].clone();
        }
        Ok(impact)
    }

    fn confirm_draft(&self, actor: &MemberRecord, args: &Value) -> Result<Value> {
        let id = field(args, "draft_id")?;
        let d = self.load_draft(&actor.id, id)?;
        ensure!(field(args, "guard")? == d.guard, conflict());
        if d.summary["status"] == "confirmed" {
            return Ok(serde_json::from_str(&d.result)?);
        }
        ensure!(d.summary["status"] == "pending", conflict());
        let p: Proposal = serde_json::from_str(&d.payload)?;
        let op = field(&d.summary, "operation")?;
        let current = self
            .preview(
                actor,
                op,
                d.summary["target"].as_str().unwrap_or(""),
                p.request.as_ref(),
            )
            .map_err(|_| conflict())?;
        ensure!(current == p.impact, conflict());
        if let Some(mut req) = p.request {
            // Apply to cached v0.7.2 drafts and every confirmation path,
            // including batch review. Wiki-only proposals remain supported.
            ensure!(!req.wiki_updates.is_empty(), wiki_required());
            // Never let the private reason or arbitrary text land in LOG.md.
            req.log_summary = None;
            let key = self
                .db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT request_id FROM note_imports WHERE member_id=?1 AND draft_id=?2",
                    params![actor.id, id],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_else(|| format!("notebook:{id}"));
            let result = self.commit_once_locked(actor, req, Some(key), true)?;
            let response = json!({"id":id,"status":"confirmed","operation":op,"raw_path":result.raw_path,
                "wiki_pages":result.wiki_pages,"commit_hash":result.commit_hash,"sync_pending":result.sync_pending});
            finish(&self.db.conn.lock().unwrap(), id, &actor.id, &response)?;
            return Ok(response);
        }
        self.apply_transfer(&actor.id, id, op, &current)
    }
}

fn finish(conn: &Connection, id: &str, owner: &str, response: &Value) -> Result<()> {
    let n = conn.execute(
        "UPDATE note_drafts SET status='confirmed',payload='',reason='',result=?3
        WHERE id=?1 AND member_id=?2 AND status='pending'",
        params![id, owner, serde_json::to_string(response)?],
    )?;
    ensure!(n == 1, conflict());
    Ok(())
}
