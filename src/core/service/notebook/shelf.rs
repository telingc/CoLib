use super::*;
use walkdir::WalkDir;

#[derive(Serialize, Clone)]
pub(super) struct Edition {
    pub path: String,
    pub root: String,
    pub version: u32,
    pub title: String,
    pub note_date: String,
    pub revised_on: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

fn describe(owner: &str, path: &str, source: &str, full: bool) -> Result<Edition> {
    let day = revisions::study_day(path, owner)?;
    let (fm, body) = vault::parse_raw_markdown(source);
    ensure!(
        fm.contributors.as_slice() == [owner] && fm.updated == day,
        reject(
            "invalid_revision",
            "笔记署名或原始日期与路径不符，请核对版本。"
        )
    );
    let (root, version, revised_on) = if let Some(r) = &fm.colib_revision {
        r.check(path, owner, day)?;
        (r.root.clone(), r.number, r.revised_on.clone())
    } else {
        (path.to_owned(), 1, day.to_owned())
    };
    Ok(Edition {
        path: path.to_owned(),
        root,
        version,
        revised_on,
        title: extract_title(&fm, body, path),
        note_date: day.to_owned(),
        kind: fm.tags.first().cloned().unwrap_or_else(|| "note".into()),
        hash: full.then(|| content_sha256(source)),
    })
}

impl CoreService {
    pub(super) fn shelf(&self, owner: &str) -> Result<Value> {
        let vault = &self.config.vault_dir;
        let dir = safe_vault_path(vault, &format!("raw/{owner}"))?;
        let mut notes = BTreeMap::new();
        if dir.is_dir() {
            for entry in WalkDir::new(dir).min_depth(2).max_depth(2) {
                let e = entry?;
                if !e.file_type().is_file() || e.path().extension().is_none_or(|x| x != "md") {
                    continue;
                }
                let path = normalize_rel_path(e.path().strip_prefix(vault)?);
                if revisions::study_day(&path, owner).is_err() {
                    continue;
                }
                let header = vault::source_header(e.path())?;
                let Ok(item) = describe(owner, &path, &header, false) else {
                    continue;
                };
                let prior = notes
                    .entry(item.root.clone())
                    .or_insert_with(|| item.clone());
                if prior.version < item.version {
                    *prior = item;
                }
            }
        }
        let mut published: Vec<_> = notes.into_values().collect();
        published.sort_by(|a, b| {
            b.revised_on
                .cmp(&a.revised_on)
                .then_with(|| a.title.cmp(&b.title))
        });
        let clock = self.db.notebook_clock(owner)?;
        let db = self.db.conn.lock().unwrap();
        let mut q = db.prepare(
            "SELECT id,operation,origin,created,title,reason,target,status FROM note_drafts
            WHERE member_id=?1 AND status='pending' ORDER BY created DESC",
        )?;
        let drafts = q
            .query_map([owner], summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut q = db.prepare(
            "SELECT path,root,title,note_date,version,withdrawn_at FROM withdrawn_files f
            WHERE member_id=?1 AND version>0 AND version=(SELECT max(version) FROM withdrawn_files
            WHERE member_id=f.member_id AND root=f.root) ORDER BY withdrawn_at DESC",
        )?;
        let withdrawn=q.query_map([owner],|r|Ok(json!({
            "path":r.get::<_,String>(0)?,"root":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,
            "note_date":r.get::<_,String>(3)?,"version":r.get::<_,u32>(4)?,"withdrawn_at":r.get::<_,String>(5)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(
            json!({"member_id":owner,"published":published,"pending":drafts,"withdrawn":withdrawn,
            "clock":clock,"max_bytes":self.config.max_md_bytes,"today":Utc::now().date_naive().to_string()}),
        )
    }

    pub(super) fn editions(
        &self,
        owner: &str,
        target: &str,
        archived: bool,
        full: bool,
    ) -> Result<Vec<Edition>> {
        revisions::study_day(target, owner)?;
        let vault = &self.config.vault_dir;
        if archived {
            let db = self.db.conn.lock().unwrap();
            let mut q = db.prepare(
                "SELECT path,body FROM withdrawn_files
                WHERE member_id=?1 AND version>0 AND root=(
                  SELECT root FROM withdrawn_files WHERE member_id=?1 AND path=?2 AND version>0
                ) ORDER BY version",
            )?;
            let mut rows = q.query(params![owner, target])?;
            let mut editions = Vec::new();
            while let Some(r) = rows.next()? {
                let item = describe(
                    owner,
                    &r.get::<_, String>(0)?,
                    &r.get::<_, String>(1)?,
                    full,
                )?;
                ensure!(item.version as usize == editions.len() + 1, conflict());
                editions.push(item);
            }
            ensure!(
                !editions.is_empty(),
                reject("note_missing", "未找到这份已撤回的笔记。")
            );
            return Ok(editions);
        }
        let load = |p: &Path| {
            if full {
                fs::read_to_string(p)
            } else {
                vault::source_header(p)
            }
        };
        let source = safe_vault_path(vault, target)?;
        ensure!(
            source.is_file(),
            reject("note_missing", "未找到这份已发布笔记，请刷新后重试。")
        );
        let selected = describe(owner, target, &load(&source)?, full)?;
        let mut editions = Vec::new();
        let root = &selected.root;
        for n in 1..=u32::MAX {
            let path = revisions::numbered(root, n);
            let p = safe_vault_path(vault, &path)?;
            if !p.try_exists()? {
                break;
            }
            let item = describe(owner, &path, &load(&p)?, full)?;
            ensure!(item.root == *root && item.version == n, conflict());
            editions.push(item);
        }
        ensure!(editions.iter().any(|v| v.path == target), conflict());
        Ok(editions)
    }

    pub(super) fn note_detail(&self, owner: &str, target: &str) -> Result<Value> {
        revisions::study_day(target, owner)?;
        let archived = self.db.is_withdrawn(target)?;
        let editions = self.editions(owner, target, archived, false)?;
        let active = editions
            .iter()
            .find(|e| e.path == target)
            .context("未找到这个版本")?;
        let latest = editions.last().context("未找到当前版本")?;
        let text = if archived {
            self.db.conn.lock().unwrap().query_row(
                "SELECT body FROM withdrawn_files WHERE member_id=?1 AND path=?2 AND version>0",
                params![owner, target],
                |r| r.get::<_, String>(0),
            )?
        } else {
            fs::read_to_string(safe_vault_path(&self.config.vault_dir, target)?)?
        };
        let mut slugs = BTreeSet::new();
        for v in &editions {
            slugs.extend(self.db.find_wiki_slugs_for_raw(&v.path)?);
        }
        let mut pages = Vec::new();
        for slug in slugs {
            if let Some(page) = self.db.get_wiki_node(&slug)? {
                pages
                    .push(json!({"slug":slug,"title":page.title,"contributors":page.contributors}));
            }
        }
        Ok(
            json!({"active":active,"latest":latest,"editions":editions,"withdrawn":archived,
            "pages":pages,"content":vault::parse_raw_markdown(&text).1}),
        )
    }
}
