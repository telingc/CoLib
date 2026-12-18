//! Reversible, owner-only unpublishing. Back up the complete family first.
//! A shared page stays byte-for-byte intact, including its citation history.
use super::*;
use std::io::Write;

struct Transfer {
    id: String,
    owner: String,
    root: String,
    operation: String,
    subject: String,
}

impl Transfer {
    fn restoring(&self) -> bool {
        self.operation == "restore"
    }
}

fn is_solution(b: &BountyEntry, slug: &str) -> bool {
    b.solution_slug.as_deref() == Some(slug)
        || b.assessment
            .as_ref()
            .and_then(|a| a.solution_slug.as_deref())
            == Some(slug)
        || b.answers.as_ref().is_some_and(|a| {
            a.threads
                .iter()
                .any(|t| t.solution_slug.as_deref() == Some(slug))
        })
        || b.discussion
            .iter()
            .any(|r| r.solution_slug.as_deref() == Some(slug))
}

impl CoreService {
    pub(super) fn transfer_preview(
        &self,
        owner: &str,
        target: &str,
        restoring: bool,
    ) -> Result<Value> {
        let vault = &self.config.vault_dir;
        let editions = self.editions(owner, target, restoring, true)?;
        let latest = editions.last().context("缺少笔记版本")?;
        let root = &latest.root;
        let family: BTreeSet<_> = editions.iter().map(|v| v.path.as_str()).collect();
        let mut pages = Vec::new();
        if restoring {
            for (path, body) in self.backup_bodies(owner, root)? {
                ensure!(
                    !safe_vault_path(vault, &path)?.try_exists()?,
                    reject(
                        "restore_conflict",
                        format!("已有同名文件 {path}，不会覆盖。请先核对同名内容。")
                    )
                );
                if path.starts_with("wiki/") {
                    let slug = validate_wiki_slug(&path)?;
                    ensure!(resolve_wiki_file_path(vault, &slug).is_none(), conflict());
                    let (fm, text) = parse_frontmatter(&body);
                    pages.push(json!({"policy":"restore","slug":slug,"path":path,
                        "title":extract_title(&fm,text,&path),"hash":content_sha256(&body)}));
                }
            }
        }
        let bounties = parse_open_questions(vault)?;
        for page in vault::scan_wiki_pages(vault) {
            if !page.sources.iter().any(|s| family.contains(s.as_str())) {
                continue;
            }
            let reason = if restoring {
                Some("恢复来源，保留页面当前内容")
            } else if page.sources.iter().any(|s| !family.contains(s.as_str())) {
                Some("还引用了其他资料")
            } else if bounties.iter().any(|b| is_solution(b, &page.slug)) {
                Some("已用作悬赏方案")
            } else if !git::only_member_edited(vault, &page.path, owner) {
                Some("有其他编辑者或无法确认全部编辑历史")
            } else {
                None
            };
            pages.push(json!({
                "policy":if reason.is_some(){"keep"}else{"hide"},
                "title":page.title,"path":page.path,"slug":page.slug,"reason":reason,
                "hash":page.content_hash,"contributors":page.contributors,
                "backlinks":self.db.get_wiki_neighbors(&page.slug)?.1
            }));
        }
        pages.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        Ok(
            json!({"root":root,"title":latest.title,"note_date":latest.note_date,
            "version":latest.version,"raw_path":latest.path,"editions":editions,"pages":pages}),
        )
    }

    fn backup_bodies(&self, owner: &str, root: &str) -> Result<Vec<(String, String)>> {
        let conn = self.db.conn.lock().unwrap();
        let mut q = conn.prepare(
            "SELECT path,body FROM withdrawn_files WHERE member_id=?1 AND root=?2 ORDER BY path",
        )?;
        let items = q
            .query_map(params![owner, root], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        ensure!(!items.is_empty(), conflict());
        for (path, _) in &items {
            if path.starts_with("wiki/") {
                validate_wiki_slug(path)?;
                ensure!(!vault::is_ignored_wiki_target(path), conflict());
            } else {
                revisions::study_day(path, owner)?;
            }
        }
        Ok(items)
    }

    fn start_transfer(&self, t: &Transfer, impact: &Value) -> Result<()> {
        let mut conn = self.db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO note_journal VALUES(1,?1,?2,?3,?4,?5)",
            params![t.id, t.owner, t.root, t.operation, t.subject],
        )?;
        if !t.restoring() {
            let now = Utc::now().to_rfc3339();
            let files = impact["editions"]
                .as_array()
                .context("缺少版本")?
                .iter()
                .chain(
                    impact["pages"]
                        .as_array()
                        .context("缺少页面")?
                        .iter()
                        .filter(|p| p["policy"] == "hide"),
                );
            for item in files {
                let path = field(item, "path")?;
                let body = fs::read_to_string(safe_vault_path(&self.config.vault_dir, path)?)?;
                ensure!(content_sha256(&body) == field(item, "hash")?, conflict());
                tx.execute(
                    "INSERT INTO withdrawn_files(path,member_id,root,title,note_date,version,body,withdrawn_at)
                    VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![path,t.owner,t.root,field(item,"title")?,field(impact,"note_date")?,
                        item["version"].as_u64().unwrap_or(0),body,now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    // Crash recovery can repeat this routine. Never overwrite divergent files,
    // and never remove anything other than the exact bytes we backed up.
    fn materialize(&self, t: &Transfer, present: bool, recovering: bool) -> Result<()> {
        let root = &self.config.vault_dir;
        for (path, text) in self.backup_bodies(&t.owner, &t.root)? {
            let full = safe_vault_path(root, &path)?;
            if present {
                if recovering && full.try_exists()? {
                    ensure!(fs::read_to_string(&full)? == text, conflict());
                    continue;
                }
                fs::create_dir_all(full.parent().context("缺少上级目录")?)?;
                let mut f = fs::File::create_new(&full)?;
                if let Err(e) = f.write_all(text.as_bytes()).and_then(|_| f.sync_all()) {
                    drop(f);
                    let _ = fs::remove_file(&full);
                    return Err(e.into());
                }
            } else {
                if recovering && !full.try_exists()? {
                    continue;
                }
                ensure!(fs::read_to_string(&full)? == text, conflict());
                fs::remove_file(full)?;
            }
        }
        rebuild_derived_files(root, &self.db)?;
        self.db.changed(Change::All)?;
        Ok(())
    }

    fn end_transfer(&self, t: &Transfer, response: Option<&Value>) -> Result<()> {
        let mut conn = self.db.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if let Some(out) = response {
            finish(&tx, &t.id, &t.owner, out)?;
            if t.restoring() {
                tx.execute("UPDATE submission_receipts AS s SET result=w.result FROM withdrawn_receipts AS w
                     WHERE w.member_id=?1 AND w.root=?2 AND s.member_id=w.member_id
                       AND s.request_id=w.request_id AND s.result=''", params![t.owner,t.root])?;
                tx.execute(
                    "DELETE FROM withdrawn_receipts WHERE member_id=?1 AND root=?2",
                    params![t.owner, t.root],
                )?;
            } else {
                // Receipt bodies must not replay a no-longer-visible result.
                // Keep the raw fingerprints to prevent accidental re-import.
                tx.execute(
                    "INSERT INTO withdrawn_receipts(member_id,request_id,root,result)
                     SELECT member_id,request_id,?2,result FROM submission_receipts
                     WHERE member_id=?1 AND result<>'' AND json_valid(result)
                     AND json_extract(result,'$.raw_path') IN
                      (SELECT path FROM withdrawn_files WHERE member_id=?1 AND root=?2)",
                    params![t.owner, t.root],
                )?;
                tx.execute(
                    "UPDATE submission_receipts SET result=''
                    WHERE member_id=?1 AND result<>'' AND json_valid(result)
                    AND json_extract(result,'$.raw_path') IN
                      (SELECT path FROM withdrawn_files WHERE member_id=?1 AND root=?2)",
                    params![t.owner, t.root],
                )?;
                tx.execute(
                    "UPDATE jobs SET status='reverted' WHERE member_id=?1 AND commit_hash IN
                    (SELECT commit_hash FROM raw_receipts WHERE member_id=?1 AND path IN
                      (SELECT path FROM withdrawn_files WHERE member_id=?1 AND root=?2))",
                    params![t.owner, t.root],
                )?;
                tx.execute(
                    "DELETE FROM member_focus WHERE target IN
                    (SELECT path FROM withdrawn_files WHERE member_id=?1 AND root=?2)",
                    params![t.owner, t.root],
                )?;
                tx.execute(
                    "DELETE FROM inbox WHERE kind='wiki' AND ('wiki/' || target || '.md') IN
                    (SELECT path FROM withdrawn_files WHERE member_id=?1 AND root=?2)",
                    params![t.owner, t.root],
                )?;
            }
        }
        if t.restoring() == response.is_some() {
            tx.execute(
                "DELETE FROM withdrawn_files WHERE member_id=?1 AND root=?2",
                params![t.owner, t.root],
            )?;
        }
        tx.execute("DELETE FROM note_journal WHERE draft_id=?1", [&t.id])?;
        tx.commit()?;
        Ok(())
    }

    fn transfer_result(&self, t: &Transfer, hash: Option<String>) -> Value {
        let push = self.config.git_auto_push && self.config.git_remote.is_some();
        let pending = git::push(&self.config.vault_dir, &self.config.git_branch, push).is_err();
        if pending {
            tracing::warn!("notebook change committed locally, pending Git sync");
        }
        json!({"status":"confirmed","operation":t.operation,"id":t.id,"root":t.root,
               "commit_hash":hash,"sync_pending":pending})
    }

    /// Called before opening the listener, and before any subsequent vault write.
    /// The random draft id in the Git subject distinguishes a crash immediately
    /// before commit from one after the commit but before SQLite finalization.
    pub fn recover_notebook(&self) -> Result<()> {
        let t=self.db.conn.lock().unwrap().query_row(
            "SELECT draft_id,member_id,root,operation,subject FROM note_journal WHERE singleton=1",[],
            |r|Ok(Transfer{id:r.get(0)?,owner:r.get(1)?,root:r.get(2)?,operation:r.get(3)?,subject:r.get(4)?})
        ).optional()?;
        let Some(t) = t else { return Ok(()) };
        let committed = git::head_subject(&self.config.vault_dir)? == t.subject;
        self.materialize(&t, committed == t.restoring(), true)?;
        let out = committed.then(|| self.transfer_result(&t, None));
        self.end_transfer(&t, out.as_ref())
    }

    pub(super) fn apply_transfer(
        &self,
        owner: &str,
        id: &str,
        op: &str,
        impact: &Value,
    ) -> Result<Value> {
        let root = field(impact, "root")?;
        let t = Transfer {
            id: id.into(),
            owner: owner.into(),
            root: root.into(),
            operation: op.into(),
            subject: format!("colib(@{owner}): [colib-notebook {id}] {op}"),
        };
        self.reserve_submission(owner)?;
        let cfg = &self.config;
        git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, cfg.git_remote.as_deref())?;
        self.start_transfer(&t, impact)?;
        let work = self
            .materialize(&t, t.restoring(), false)
            .and_then(|()| git::commit_all(&cfg.vault_dir, &t.subject));
        let hash = match work {
            Ok(Some(hash)) => hash,
            failed => {
                self.recover_notebook()
                    .context("操作未完成，已保留安全副本。请联系管理员核对。")?;
                return Err(failed.err().unwrap_or_else(conflict));
            }
        };
        let response = self.transfer_result(&t, Some(hash));
        self.end_transfer(&t, Some(&response))?;
        Ok(response)
    }
}
