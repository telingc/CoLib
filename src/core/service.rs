mod notebook;
use crate::core::auth::authenticate_bearer;
pub use crate::core::bounty::CommitBountyInput;
use crate::core::bounty::{find_bounty, BountyChange};
use crate::core::config::AppConfig;
use crate::core::db::{Db, MemberFocus, MemberRecord, WikiDirEntry, WikiGap, WikiSearchHit};
use crate::core::git;
use crate::core::live::Change;
use crate::core::pdf;
use crate::core::receipts::RawArchive;
use crate::core::search::{find_study_peers, StudyPeerTopic};
use crate::core::vault::{
    append_log_entry, build_pdf_view, content_sha256, derive_contributors, derive_wiki_links,
    extract_title, extract_wikilinks, inspect_note_on_demand, is_valid_iso_date,
    list_book_catalogs, member_from_raw_path, normalize_rel_path, normalize_wiki_slug,
    parse_frontmatter, parse_open_questions, read_raw_note_on_demand, read_raw_source_meta,
    rebuild_derived_files, refresh_activity_snapshot, refresh_book_snapshot, render_wiki_markdown,
    resolve_github_blob_url, resolve_wiki_file_path, safe_vault_path, slugify, validate_book_slug,
    validate_wiki_slug, write_book_catalog, BookSummary, BountyEntry, DashboardData,
    DocFrontmatter, InspectPayload, PdfViewPayload, RawNoteView, RawRevision,
};
use crate::prompts::PromptStore;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
pub(super) use notebook::migrate_notebook;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex as AsyncMutex;

#[derive(Debug, Clone, Serialize)]
pub struct LocateWikiResult {
    pub mode: String,
    pub entries: Vec<WikiDirEntry>,
    pub hits: Vec<WikiSearchHit>,
    pub gaps: Vec<WikiGap>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadSourceRef {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub withdrawn: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<RawRevision>,
    pub path: String,
    pub member_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadTargetItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_revision: Option<RawRevision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_raw: Option<String>,
    pub kind: String,
    pub slug: String,
    pub path: String,
    pub title: String,
    pub base_sha: String,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub backlinks: Vec<String>,
    pub citations: Vec<String>,
    pub contributors: Vec<String>,
    pub updated: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub markdown: String,
    pub sources: Vec<ReadSourceRef>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CommitRawInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcription_confirmed: Option<bool>,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub kind: String,
    // Omitted fields must keep the request hash used by older clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CommitWikiUpdateInput {
    pub slug: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub citations: Vec<String>,
    pub markdown_body: String,
    #[serde(default)]
    pub base_sha: Option<String>,
    #[serde(default)]
    pub allow_shrink: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CommitKnowledgeRequest {
    #[serde(default)]
    pub raw: Option<CommitRawInput>,
    #[serde(default)]
    pub wiki_updates: Vec<CommitWikiUpdateInput>,
    #[serde(default)]
    pub bounty: Option<CommitBountyInput>,
    #[serde(default)]
    pub log_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommittedWikiPage {
    pub slug: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub base_sha: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitKnowledgeResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_revision: Option<RawRevision>,
    #[serde(default)]
    pub raw_reused: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sync_pending: bool,
    pub commit_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_url: Option<String>,
    pub wiki_pages: Vec<CommittedWikiPage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounty_id: Option<String>,
    #[serde(skip)]
    pub changed_bounty: Option<BountyEntry>,
    pub member_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveRawResult {
    pub raw_revision: Option<RawRevision>,
    pub raw_reused: bool,
    pub raw_path: String,
    pub note_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_url: Option<String>,
    pub commit_hash: Option<String>,
    pub member_id: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogPdfResult {
    pub book_slug: String,
    pub title: String,
    pub page_count: u32,
    pub chapters: usize,
    pub commit_hash: Option<String>,
    pub member_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RevertResult {
    pub reverted_commit: String,
    pub revert_commit: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LintResult {
    pub report_path: String,
    pub summary: String,
}

struct PreparedWikiWrite {
    slug: String,
    rel_path: String,
    full_path: PathBuf,
    legacy_to_remove: Option<PathBuf>,
    rendered_text: String,
    new_sha: String,
}

/// Pure-logic domain knowledge engine facade (CoLib本体), independent of transport adapters.
#[derive(Clone)]
pub struct CoreService {
    pub config: Arc<AppConfig>,
    pub db: Db,
    pub prompts: Arc<PromptStore>,
    write_lock: Arc<AsyncMutex<()>>,
    book_jobs: Arc<pdf::BookJobs>,
    page_cache: Arc<pdf::PageCache>,
    snapshots: Arc<super::snapshot::Cache>,
}

#[derive(Debug)]
pub struct SubmissionLimit {
    pub retry_after_seconds: i64,
}

impl std::fmt::Display for SubmissionLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "hourly submission limit reached, retry in {} seconds",
            self.retry_after_seconds
        )
    }
}

impl std::error::Error for SubmissionLimit {}

impl CoreService {
    pub fn new(config: Arc<AppConfig>, db: Db, prompts: Arc<PromptStore>) -> Self {
        let cache = config.data_dir.join("tmp").join("pdf-cache");
        let overlap = config.pdf_dir.starts_with(&cache)
            || matches!(
                (config.pdf_dir.canonicalize(), cache.canonicalize()),
                (Ok(pdf), Ok(root)) if pdf.starts_with(&root)
            );
        let budget = if overlap { 0 } else { config.pdf_cache_bytes };
        Self {
            page_cache: Arc::new(pdf::PageCache::new(cache, budget)),
            config,
            db,
            prompts,
            write_lock: Arc::new(AsyncMutex::new(())),
            book_jobs: Arc::default(),
            snapshots: Arc::default(),
        }
    }

    pub fn authenticate_bearer(&self, auth_header: Option<&str>) -> Result<Option<MemberRecord>> {
        authenticate_bearer(&self.db, auth_header)
    }

    fn reserve_submission(&self, member_id: &str) -> Result<()> {
        if let Some(retry_after_seconds) = self
            .db
            .reserve_write(member_id, self.config.member_hourly_limit)?
        {
            return Err(SubmissionLimit {
                retry_after_seconds,
            }
            .into());
        }
        Ok(())
    }

    /// Run Git repository check, deterministic wiki graph reindex, and derived JSON/Markdown sync.
    pub fn spawn_background_sync(&self) {
        let service = self.clone();
        tokio::spawn(async move {
            let result = service
                .write_task(|service| {
                    let cfg = &service.config;
                    if let Err(e) =
                        git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, cfg.git_remote.as_deref())
                    {
                        tracing::warn!(error = %e, "background git ensure_repo warning");
                    }
                    let (_, count) =
                        crate::core::vault::rebuild_vault(&cfg.vault_dir, &service.db)?;
                    service.db.changed(Change::All)?;
                    Ok(count)
                })
                .await;
            match result {
                Ok(indexed) => tracing::info!(indexed, "background wiki graph sync complete"),
                Err(e) => tracing::warn!(error = %e, "background wiki graph sync warning"),
            }
            if let Err(e) = service.resume_publications() {
                tracing::error!(error = %e, "could not recover notebook publication queue");
            }
        });
    }

    pub fn ensure_wiki_indexed(&self) -> Result<()> {
        self.db
            .ensure_wiki_index(|| super::vault::scan_wiki_pages(&self.config.vault_dir))
    }

    pub fn locate_wiki(
        &self,
        queries: Option<&[String]>,
        limit: usize,
    ) -> Result<LocateWikiResult> {
        self.locate_filtered(queries, limit, Default::default())
    }

    pub fn locate_filtered(
        &self,
        queries: Option<&[String]>,
        limit: usize,
        filter: super::lookup::Filter<'_>,
    ) -> Result<LocateWikiResult> {
        self.ensure_wiki_indexed()?;
        let mut all_gaps = self.db.find_wiki_gaps()?;
        let allowed = filter.allowed(&self.db.conn.lock().unwrap())?;
        if let Some(allowed) = &allowed {
            all_gaps.retain_mut(|gap| {
                gap.referenced_by.retain(|slug| allowed.contains(slug));
                !gap.referenced_by.is_empty()
            });
        }

        let cleaned: Vec<String> = queries
            .unwrap_or(&[])
            .iter()
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty())
            .collect();

        if cleaned.is_empty() {
            let mut entries = self.db.list_wiki_directory()?;
            if let Some(allowed) = &allowed {
                entries.retain(|d| allowed.contains(&d.slug));
            }
            return Ok(LocateWikiResult {
                mode: "directory".to_string(),
                entries,
                hits: Vec::new(),
                gaps: all_gaps,
            });
        }

        let hits = self
            .db
            .search_allowed(&cleaned, limit.clamp(1, 20), allowed.as_ref())?;
        let mut hit_link_targets: BTreeSet<String> = BTreeSet::new();
        for h in &hits {
            for l in &h.links {
                hit_link_targets.insert(l.to_lowercase());
            }
        }
        let cleaned_lower: Vec<String> = cleaned.iter().map(|q| q.to_lowercase()).collect();
        let relevant_gaps: Vec<WikiGap> = all_gaps
            .into_iter()
            .filter(|g| {
                let gl = g.slug.to_lowercase();
                hit_link_targets.contains(&gl)
                    || cleaned_lower
                        .iter()
                        .any(|t| gl.contains(t) || t.contains(&gl))
            })
            .collect();

        Ok(LocateWikiResult {
            mode: "search".to_string(),
            entries: Vec::new(),
            hits,
            gaps: relevant_gaps,
        })
    }

    pub fn read_targets(
        &self,
        member: &MemberRecord,
        targets: &[String],
        with_sources: bool,
        pin_to_panel: bool,
    ) -> Result<Vec<ReadTargetItem>> {
        self.ensure_wiki_indexed()?;
        if targets.is_empty() {
            bail!("at least one target slug or path is required");
        }

        let mut items = Vec::with_capacity(targets.len());
        let mut pin_candidate: Option<String> = None;

        for raw_target in targets {
            let target = raw_target.trim();
            if target.is_empty() {
                continue;
            }
            let norm = normalize_rel_path(Path::new(target.trim_start_matches('/')));

            let is_meta_file = matches!(
                norm.as_str(),
                "SCHEMA.md" | "INDEX.md" | "LOG.md" | "wiki/OPEN_QUESTIONS.md" | "library/SHELF.md"
            ) || (norm.starts_with("library/") && norm.ends_with(".md"));

            if is_meta_file {
                let full = safe_vault_path(&self.config.vault_dir, &norm)?;
                if !full.is_file() {
                    bail!("page '{norm}' not found");
                }
                let raw_text = fs::read_to_string(&full)?;
                let (fm, body) = parse_frontmatter(&raw_text);
                let title = extract_title(&fm, body, &norm);
                items.push(ReadTargetItem {
                    raw_revision: None,
                    latest_raw: None,
                    kind: "meta".to_string(),
                    slug: Path::new(&norm)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| norm.clone()),
                    base_sha: content_sha256(&raw_text),
                    url: resolve_github_blob_url(
                        self.config.git_remote.as_deref(),
                        &self.config.git_branch,
                        &norm,
                    ),
                    path: norm,
                    title,
                    tags: fm.tags,
                    links: extract_wikilinks(body),
                    backlinks: Vec::new(),
                    citations: fm.citations,
                    contributors: fm.contributors,
                    updated: fm.updated,
                    markdown: body.trim().to_string(),
                    sources: Vec::new(),
                });
                continue;
            }

            if norm.starts_with("raw/") && norm.ends_with(".md") {
                let full = safe_vault_path(&self.config.vault_dir, &norm)?;
                if !full.is_file() {
                    bail!("raw note '{norm}' not found");
                }
                let raw_text = fs::read_to_string(&full)?;
                let (fm, body) = crate::core::vault::parse_raw_markdown(&raw_text);
                let title = extract_title(&fm, body, &norm);
                let contributor = member_from_raw_path(&norm, &fm.contributors);
                if pin_candidate.is_none() {
                    if let Ok(slugs) = self.db.find_wiki_slugs_for_raw(&norm) {
                        if let Some(first) = slugs.first() {
                            pin_candidate = Some(format!("wiki/{first}.md"));
                        }
                    }
                    if pin_candidate.is_none() {
                        pin_candidate = Some(norm.clone());
                    }
                }
                items.push(ReadTargetItem {
                    latest_raw: super::revisions::latest_path(
                        &self.config.vault_dir,
                        &norm,
                        fm.colib_revision.as_ref(),
                    ),
                    raw_revision: fm.colib_revision,
                    kind: "raw".to_string(),
                    slug: Path::new(&norm)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| norm.clone()),
                    base_sha: content_sha256(&raw_text),
                    url: resolve_github_blob_url(
                        self.config.git_remote.as_deref(),
                        &self.config.git_branch,
                        &norm,
                    ),
                    path: norm,
                    title,
                    tags: fm.tags,
                    links: extract_wikilinks(body),
                    backlinks: Vec::new(),
                    citations: fm.citations,
                    contributors: vec![contributor],
                    updated: fm.updated,
                    markdown: body.to_string(),
                    sources: Vec::new(),
                });
                continue;
            }

            // Wiki target (bare slug or wiki/<slug>.md or legacy wiki/concepts/<slug>.md)
            let (rel_path, full_path) = resolve_wiki_file_path(&self.config.vault_dir, target)
                .ok_or_else(|| anyhow!("wiki page '{target}' not found"))?;
            let raw_text = fs::read_to_string(&full_path)?;
            let base_sha = content_sha256(&raw_text);
            let (fm, body) = parse_frontmatter(&raw_text);
            let slug = normalize_wiki_slug(&rel_path);
            let title = extract_title(&fm, body, &rel_path);
            let links = derive_wiki_links(&fm.links, body, &slug);
            let (_, backlinks) = self.db.get_wiki_neighbors(&slug).unwrap_or_default();
            let contributors = derive_contributors(&fm.sources, &fm.contributors);

            let mut sources = Vec::with_capacity(fm.sources.len());
            for src_rel in &fm.sources {
                if with_sources {
                    if let Ok(note) = self.read_raw_note_on_demand(src_rel) {
                        sources.push(ReadSourceRef {
                            withdrawn: false,
                            revision: note.revision,
                            path: note.path,
                            member_id: note.member_id,
                            title: note.title,
                            url: note.url,
                            markdown: Some(note.markdown),
                        });
                        continue;
                    }
                }
                let meta = read_raw_source_meta(
                    &self.config.vault_dir,
                    src_rel,
                    self.config.git_remote.as_deref(),
                    &self.config.git_branch,
                );
                let withdrawn = meta.updated.is_empty() && self.db.is_withdrawn(src_rel)?;
                sources.push(ReadSourceRef {
                    withdrawn,
                    revision: meta.revision,
                    path: meta.path,
                    member_id: meta.member_id,
                    title: if withdrawn {
                        "原稿已撤回".into()
                    } else {
                        meta.title
                    },
                    url: if withdrawn { None } else { meta.url },
                    markdown: None,
                });
            }

            if pin_candidate.is_none() {
                pin_candidate = Some(rel_path.clone());
            }

            items.push(ReadTargetItem {
                raw_revision: None,
                latest_raw: None,
                kind: "wiki".to_string(),
                slug,
                base_sha,
                url: resolve_github_blob_url(
                    self.config.git_remote.as_deref(),
                    &self.config.git_branch,
                    &rel_path,
                ),
                path: rel_path,
                title,
                tags: fm.tags,
                links,
                backlinks,
                citations: fm.citations,
                contributors,
                updated: fm.updated,
                markdown: body.trim().to_string(),
                sources,
            });
        }

        if items.is_empty() {
            bail!("no valid targets resolved");
        }

        if pin_to_panel {
            if let Some(target_path) = pin_candidate {
                let _ = self.db.set_member_focus(&member.id, "note", &target_path);
            }
        }

        Ok(items)
    }

    pub async fn commit_knowledge(
        &self,
        member: &MemberRecord,
        req: CommitKnowledgeRequest,
    ) -> Result<CommitKnowledgeResult> {
        self.commit_identified(member, req, None).await
    }

    pub async fn commit_identified(
        &self,
        member: &MemberRecord,
        req: CommitKnowledgeRequest,
        request_id: Option<String>,
    ) -> Result<CommitKnowledgeResult> {
        if let Some(b) = &req.bounty {
            match b.action.trim() {
                "solve" | "archive" => bail!(super::reject(
                    "manual_archive_required",
                    "请先提交方案。采纳和归档须由发榜人在悬赏详情中确认"
                )),
                "accept" | "request_changes" => bail!(super::reject(
                    "manual_decision_required",
                    "请由发榜人在悬赏详情中回复或采纳方案"
                )),
                "submit" if req.raw.is_some() || !req.wiki_updates.is_empty() => {
                    bail!(super::reject(
                        "submit_separate",
                        "请先保存笔记，重读已保存的版本后单独提交方案"
                    ))
                }
                "review" if req.raw.is_some() || !req.wiki_updates.is_empty() => {
                    bail!(super::reject(
                        "review_separate",
                        "请先提交解答，重读已保存的版本后单独评阅"
                    ))
                }
                _ => {}
            }
        }
        if req.raw.is_none() && req.wiki_updates.is_empty() && req.bounty.is_none() {
            bail!("commit requires at least one of: raw, wiki_updates, or bounty");
        }
        if let Some(key) = &request_id {
            anyhow::ensure!(
                (1..=128).contains(&key.len())
                    && key
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-:".contains(&c)),
                super::reject("invalid_request_id", "invalid request_id")
            );
        }
        let actor = member.clone();
        self.write_task(move |service| {
            if let Some(key) = request_id.as_deref() {
                service.ensure_unreserved(&actor.id, key)?;
            }
            service.commit_once_locked(&actor, req, request_id, false)
        })
        .await
    }

    fn commit_once_locked(
        &self,
        actor: &MemberRecord,
        req: CommitKnowledgeRequest,
        request_id: Option<String>,
        reviewed: bool,
    ) -> Result<CommitKnowledgeResult> {
        let fingerprint = if let Some(key) = &request_id {
            let hash = content_sha256(&serde_json::to_string(&req)?);
            if let Some(saved) = self.db.receipt(&actor.id, key, Some(&hash))? {
                return Ok(serde_json::from_str(&saved)?);
            }
            Some(hash)
        } else {
            None
        };
        let result = self.commit_locked(actor, req, reviewed)?;
        if let (Some(key), Some(fingerprint)) = (request_id, fingerprint) {
            self.db.save_receipt(
                &actor.id,
                &key,
                &fingerprint,
                &serde_json::to_string(&result)?,
                result.commit_hash.as_deref(),
            )?;
        }
        Ok(result)
    }

    /// Kept separate from the model-facing commit path, including combined writes.
    pub(crate) async fn decide_bounty(
        &self,
        member: &MemberRecord,
        input: CommitBountyInput,
    ) -> Result<CommitKnowledgeResult> {
        anyhow::ensure!(
            matches!(
                input.action.as_str(),
                "accept" | "request_changes" | "archive"
            ),
            "无效的发榜人操作"
        );
        let actor = member.clone();
        let req = CommitKnowledgeRequest {
            raw: None,
            wiki_updates: Vec::new(),
            bounty: Some(input),
            log_summary: None,
        };
        self.write_task(move |service| service.commit_locked(&actor, req, false))
            .await
    }

    pub async fn archive_bounty(
        &self,
        member: &MemberRecord,
        bid: &str,
        answers_sha: &str,
    ) -> Result<CommitKnowledgeResult> {
        self.decide_bounty(
            member,
            CommitBountyInput {
                action: "archive".into(),
                bounty_id: Some(bid.into()),
                answers_sha: Some(answers_sha.into()),
                ..Default::default()
            },
        )
        .await
    }

    // Run filesystem / Git work on Tokio's blocking pool. The owned lock
    // travels with the operation even if the requesting client disconnects.
    async fn write_task<T: Send + 'static>(
        &self,
        task: impl FnOnce(Self) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let guard = self.write_lock.clone().lock_owned().await;
        let service = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let cache = service.snapshots.clone();
            service.recover_notebook()?;
            let result = task(service);
            cache.clear();
            result
        })
        .await?
    }

    /// One validation path for the private preview and the final shared write.
    fn validate_wiki_writes(
        &self,
        member: &MemberRecord,
        req: &CommitKnowledgeRequest,
        prepared_raw: Option<&RawArchive>,
        wiki_day: &str,
        today: &str,
    ) -> Result<Vec<PreparedWikiWrite>> {
        let staged_raw_rel = prepared_raw.map(|raw| raw.path.clone());
        let revision = prepared_raw.and_then(|raw| raw.revision.as_ref());
        // 2. Pre-validate ALL wiki updates BEFORE touching disk (optimistic lock + schema + shrink guardrail)
        let mut target_slugs = BTreeSet::new();
        let mut prepared_wikis: Vec<PreparedWikiWrite> = Vec::with_capacity(req.wiki_updates.len());
        for upd in &req.wiki_updates {
            let slug = validate_wiki_slug(&upd.slug)?;
            if !target_slugs.insert(slug.to_lowercase()) {
                bail!(super::reject(
                    "duplicate_target",
                    format!("duplicate wiki target '{slug}' in one commit")
                ));
            }
            // The final raw filename is known only after collision resolution.
            // Expand the reserved citation in Wiki text only, never in the raw archive.
            const RAW_CITATION: &str = "{{colib:raw-citation}}";
            let expanded;
            let trimmed_body = if upd.markdown_body.contains(RAW_CITATION) {
                let raw = staged_raw_rel.as_deref().ok_or_else(|| {
                    super::reject(
                        "missing_raw",
                        "raw citation requires raw in the same commit",
                    )
                })?;
                let date = &prepared_raw.as_ref().context("missing raw")?.day;
                expanded = upd
                    .markdown_body
                    .replace(RAW_CITATION, &format!("[@{}, {date} · {raw}]", member.id));
                expanded.trim()
            } else {
                upd.markdown_body.trim()
            };
            if trimmed_body.len() > self.config.max_md_bytes {
                bail!(super::reject(
                    "content_too_large",
                    format!("wiki_updates['{slug}'] exceeds the Markdown size limit")
                ));
            }
            let flat_rel = format!("wiki/{slug}.md");
            let flat_full = safe_vault_path(&self.config.vault_dir, &flat_rel)?;

            // Check existing page (flat wiki/<slug>.md first, or legacy path)
            let existing_opt = resolve_wiki_file_path(&self.config.vault_dir, &slug);
            let legacy_to_remove = if let Some((ref old_rel, ref old_full)) = existing_opt {
                if old_rel != &flat_rel {
                    Some(old_full.clone())
                } else {
                    None
                }
            } else {
                None
            };

            let mut updated = wiki_day.to_owned();
            let mut prior_sources = Vec::new();
            if let Some((ref existing_rel, ref existing_full)) = existing_opt {
                let existing_raw = fs::read_to_string(existing_full)?;
                let current_sha = content_sha256(&existing_raw);
                let provided_sha = upd
                    .base_sha
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if provided_sha != Some(current_sha.as_str()) {
                    bail!(super::reject("conflict",format!("conflict: '{existing_rel}' was modified or base_sha is missing (current base_sha: {current_sha}); call read() and merge before retrying")));
                }

                let (old_fm, old_body) = parse_frontmatter(&existing_raw);
                prior_sources = old_fm.sources;
                // Backfilling an earlier derivation must not send a newer
                // concept (or any gap linked by it) backwards on the map.
                let previous = old_fm.updated.trim();
                if previous > wiki_day && previous <= today && is_valid_iso_date(previous) {
                    updated = previous.to_owned();
                }
                let old_chars = old_body.trim().chars().count();
                let new_chars = trimmed_body.chars().count();
                if old_chars > 300 && !upd.allow_shrink && (new_chars * 100) < (old_chars * 65) {
                    bail!(super::reject("shrink_guard",format!("shrink guardrail rejected '{flat_rel}': new body ({new_chars} chars) shrank >35% below existing ({old_chars} chars); pass full merged content or allow_shrink=true if intentional")));
                }
            }

            if existing_opt.is_none()
                && upd
                    .base_sha
                    .as_deref()
                    .is_some_and(|sha| !sha.trim().is_empty())
            {
                bail!(super::reject(
                    "conflict",
                    format!(
                        "conflict: '{flat_rel}' is missing; verify the target before recreating it"
                    )
                ));
            }
            if !trimmed_body
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("# "))
                .is_some_and(|s| !s.trim().is_empty())
            {
                bail!(super::reject("missing_heading",format!("wiki_updates['{slug}'].markdown_body must start with a non-empty '# Title' H1 heading")));
            }

            let mut seen_tags = BTreeSet::new();
            let tags: Vec<_> = upd
                .tags
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && seen_tags.insert(s.to_lowercase()))
                .map(str::to_owned)
                .collect();
            if tags.len() < 4 {
                bail!(super::reject(
                    "insufficient_tags",
                    format!(
                        "wiki_updates['{slug}'].tags must contain at least 4 distinct keywords"
                    )
                ));
            }
            let mut sources = Vec::new();
            for path in upd.sources.iter().chain(&prior_sources) {
                let path = path.trim().replace('\\', "/");
                if path.is_empty() {
                    continue;
                }
                if path.starts_with('/')
                    || path.split('/').any(|part| matches!(part, "." | ".." | ""))
                {
                    bail!(super::reject(
                        "invalid_source",
                        format!("wiki_updates['{slug}'].sources must use vault-relative paths")
                    ));
                }
                if !sources.contains(&path) {
                    sources.push(path)
                }
            }
            if let Some(ref raw_rel) = staged_raw_rel {
                if let Some(version) = revision {
                    // Keep earlier citations and other members' sources. Put
                    // this version first within its family for the reader.
                    for source in [&version.root, &version.previous] {
                        if !sources.contains(source) {
                            sources.push(source.clone());
                        }
                    }
                    sources.retain(|path| path != raw_rel);
                    let first = sources
                        .iter()
                        .position(|path| path == &version.root || path == &version.previous)
                        .unwrap_or(sources.len());
                    sources.insert(first, raw_rel.clone());
                } else if !sources.iter().any(|s| s == raw_rel) {
                    sources.push(raw_rel.clone());
                }
            }
            if sources.is_empty() {
                bail!(super::reject("missing_source",format!("wiki_updates['{slug}'].sources requires a raw or library file, or raw in the same commit")));
            }
            for src in &sources {
                if !src.starts_with("raw/") && !src.starts_with("library/") {
                    bail!(super::reject("invalid_source",format!("wiki_updates['{slug}'].sources entry '{src}' must start with raw/ or library/")));
                }
                if staged_raw_rel.as_deref() != Some(src.as_str()) {
                    let src_full = safe_vault_path(&self.config.vault_dir, src)?;
                    if !src_full.is_file()
                        && !(prior_sources.contains(src) && self.db.is_withdrawn(src)?)
                    {
                        bail!(super::reject("invalid_source",format!("wiki_updates['{slug}'].sources entry '{src}' does not exist in vault")));
                    }
                }
            }

            let links = derive_wiki_links(&upd.links, trimmed_body, &slug);
            let citations: Vec<String> = upd
                .citations
                .iter()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .collect();

            let fm = DocFrontmatter {
                tags,
                links,
                sources,
                citations,
                updated,
                ..Default::default()
            };
            let rendered_text = render_wiki_markdown(&fm, trimmed_body)?;
            if rendered_text.len() > self.config.max_md_bytes {
                bail!(super::reject("content_too_large",format!("wiki_updates['{slug}'] including its metadata exceeds the Markdown size limit")));
            }
            let new_sha = content_sha256(&rendered_text);

            prepared_wikis.push(PreparedWikiWrite {
                slug,
                rel_path: flat_rel,
                full_path: flat_full,
                legacy_to_remove,
                rendered_text,
                new_sha,
            });
        }

        Ok(prepared_wikis)
    }

    fn commit_locked(
        &self,
        member: &MemberRecord,
        req: CommitKnowledgeRequest,
        reviewed: bool,
    ) -> Result<CommitKnowledgeResult> {
        let start = std::time::Instant::now();
        let now = Utc::now();
        let today = now.format("%Y-%m-%d").to_string();
        // Only an exact request-id replay bypasses the submission quota.
        self.reserve_submission(&member.id)?;
        let prepared_raw: Option<RawArchive> = req
            .raw
            .as_ref()
            .map(|raw| self.plan_raw(&member.id, raw, now.date_naive()))
            .transpose()?;
        let staged_raw_rel = prepared_raw.as_ref().map(|raw| raw.path.clone());
        let note_date = prepared_raw.as_ref().map(|raw| raw.day.clone());
        // A historical import dates the knowledge, not the actual write.
        // Ordinary edits (including Wiki-only edits) still count as today.
        let revision = prepared_raw.as_ref().and_then(|r| r.revision.as_ref());
        let wiki_day = revision
            .map(|v| v.revised_on.as_str())
            .or_else(|| req.raw.as_ref().and_then(|raw| raw.note_date.as_deref()))
            .unwrap_or(&today);
        let raw_reused = prepared_raw.as_ref().is_some_and(|raw| raw.reused);
        if req.wiki_updates.is_empty() && req.bounty.is_none() {
            if let Some(raw) = prepared_raw.as_ref().filter(|raw| raw.reused) {
                return Ok(CommitKnowledgeResult {
                    raw_revision: revision.cloned(),
                    raw_reused: true,
                    sync_pending: false,
                    commit_hash: raw.previous.clone(),
                    raw_path: staged_raw_rel,
                    note_date,
                    raw_url: resolve_github_blob_url(
                        self.config.git_remote.as_deref(),
                        &self.config.git_branch,
                        &raw.path,
                    ),
                    wiki_pages: vec![],
                    bounty_id: None,
                    changed_bounty: None,
                    member_id: member.id.clone(),
                });
            }
        }
        let prepared_wikis =
            self.validate_wiki_writes(member, &req, prepared_raw.as_ref(), wiki_day, &today)?;

        // 3. Check the actor and optional Wiki link inside the same write lock.
        let bounty = req
            .bounty
            .as_ref()
            .map(|input| BountyChange::prepare(&self.config.vault_dir, input, &member.id, now))
            .transpose()?;

        // 4. Write the validated files before rebuilding the index and committing.
        if reviewed {
            let cfg = &self.config;
            git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, cfg.git_remote.as_deref())?;
            anyhow::ensure!(
                !cfg.vault_dir.join(".git/index.lock").try_exists()?,
                super::reject(
                    "git_busy",
                    "Git 正在处理其他操作。笔记仍在待确认区，请稍后重试。"
                )
            );
        }
        let checked = std::time::Instant::now();
        if let Some(raw) = prepared_raw.as_ref().filter(|raw| !raw.reused) {
            let raw_full = &raw.full;
            let raw_rendered = &raw.text;
            if let Some(parent) = raw_full.parent() {
                fs::create_dir_all(parent)?;
            }
            // Never overwrite a raw file created after preflight by another process.
            use std::io::Write;
            let mut file = fs::File::create_new(raw_full)?;
            if let Err(e) = file.write_all(raw_rendered.as_bytes()) {
                drop(file);
                let _ = fs::remove_file(raw_full);
                return Err(e.into());
            }
        }

        let mut wiki_pages = Vec::with_capacity(prepared_wikis.len());
        for pw in &prepared_wikis {
            if let Some(parent) = pw.full_path.parent() {
                fs::create_dir_all(parent)?;
            }
            super::vault::replace_file(&pw.full_path, &pw.rendered_text)?;
            if let Some(ref legacy_path) = pw.legacy_to_remove {
                let _ = fs::remove_file(legacy_path);
            }
            wiki_pages.push(CommittedWikiPage {
                slug: pw.slug.clone(),
                path: pw.rel_path.clone(),
                url: resolve_github_blob_url(
                    self.config.git_remote.as_deref(),
                    &self.config.git_branch,
                    &pw.rel_path,
                ),
                base_sha: pw.new_sha.clone(),
            });
        }

        let changed_bounty = if let Some(change) = bounty {
            change.write(&self.config.vault_dir)?;
            Some(change.entry)
        } else {
            None
        };
        let bounty_id = changed_bounty.as_ref().map(|b| b.id.clone());

        let receipt_id = format!(
            "commit-{}-{:08x}",
            now.format("%Y%m%d%H%M%S%3f"),
            rand::random::<u32>()
        );
        let summary = req
            .log_summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if !wiki_pages.is_empty() {
                    format!(
                        "更新 Wiki: {}",
                        wiki_pages
                            .iter()
                            .map(|w| w.slug.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                } else if let Some(ref raw_rel) = staged_raw_rel {
                    format!("归档原始笔记 {raw_rel}")
                } else if let Some(ref bid) = bounty_id {
                    format!("悬赏更新 {bid}")
                } else {
                    "知识库更新".to_string()
                }
            });

        let ts = now.format("%Y-%m-%d %H:%M UTC").to_string();
        append_log_entry(
            &self.config.vault_dir,
            &ts,
            &member.id,
            &receipt_id,
            &summary,
        )?;

        let written = std::time::Instant::now();
        if wiki_pages.is_empty() {
            refresh_activity_snapshot(
                &self.config.vault_dir,
                &self.db,
                staged_raw_rel.as_deref().filter(|_| !raw_reused),
                changed_bounty.as_ref(),
            )?;
        } else {
            rebuild_derived_files(&self.config.vault_dir, &self.db)?;
        }

        let indexed = std::time::Instant::now();
        let (commit_hash, delivery) = git::commit_with_delivery(
            &self.config.vault_dir,
            &self.config.git_branch,
            self.config.git_remote.as_deref(),
            self.config.git_auto_push,
            &format!("colib(@{}): {summary}", member.id),
        )?;
        let sync_pending = reviewed && commit_hash.is_some() && delivery.is_err();
        if sync_pending {
            tracing::warn!("approved note saved locally, pending Git sync");
        } else {
            delivery?;
        }
        let committed = std::time::Instant::now();

        self.db.record_commit_receipt(
            &receipt_id,
            if !wiki_pages.is_empty() && prepared_raw.is_some() {
                "raw_commit"
            } else if !wiki_pages.is_empty() {
                "commit"
            } else if prepared_raw.is_some() {
                "raw_archive"
            } else {
                "bounty"
            },
            &member.id,
            &summary,
            commit_hash.as_deref(),
        )?;
        if let Some(raw) = prepared_raw.as_ref().filter(|raw| !raw.reused) {
            self.db.remember_raw(
                &member.id,
                &raw.fingerprint,
                &raw.path,
                &raw.day,
                commit_hash.as_deref(),
            )?;
        }
        let event = commit_hash.as_deref().unwrap_or(&receipt_id);
        if let (Some(b), Some(command)) = (&changed_bounty, &req.bounty) {
            let action = command.action.trim();
            match action {
                "claim" | "submit" => {
                    self.db
                        .notify(&b.author_id, &member.id, action, &b.id, &b.title, event)?;
                }
                "accept" | "request_changes" => {
                    if let Some(thread) = b.answers.as_ref().and_then(|a| {
                        a.threads
                            .iter()
                            .find(|t| Some(&t.submission_id) == command.submission_id.as_ref())
                    }) {
                        self.db.notify(
                            &thread.member_id,
                            &member.id,
                            action,
                            &b.id,
                            &b.title,
                            event,
                        )?;
                    }
                }
                "edit" => {
                    for recipient in &b.claimants {
                        self.db
                            .notify(recipient, &member.id, action, &b.id, &b.title, event)?;
                    }
                }
                _ => {}
            }
        }
        for page in &wiki_pages {
            if let Some(node) = self.db.get_wiki_node(&page.slug)? {
                for recipient in &node.contributors {
                    self.db.notify(
                        recipient,
                        &member.id,
                        "wiki",
                        &node.slug,
                        &node.title,
                        event,
                    )?;
                }
            }
        }

        self.db.changed(if !wiki_pages.is_empty() {
            Change::Wiki
        } else if changed_bounty.is_some() {
            Change::Bounties
        } else {
            Change::Board
        })?;
        let raw_url = staged_raw_rel.as_deref().and_then(|r| {
            resolve_github_blob_url(
                self.config.git_remote.as_deref(),
                &self.config.git_branch,
                r,
            )
        });

        // Counts and phase times only. No titles, paths or member identifiers.
        tracing::debug!(target:"colib::timings", pages=wiki_pages.len(),
            validate_us=(checked-start).as_micros() as u64,
            write_us=(written-checked).as_micros() as u64,
            index_us=(indexed-written).as_micros() as u64,
            git_us=(committed-indexed).as_micros() as u64,
            receipt_us=committed.elapsed().as_micros() as u64,
            "commit_done");
        Ok(CommitKnowledgeResult {
            raw_revision: revision.cloned(),
            raw_reused,
            sync_pending,
            commit_hash,
            raw_path: staged_raw_rel,
            note_date,
            raw_url,
            wiki_pages,
            bounty_id,
            changed_bounty,
            member_id: member.id.clone(),
        })
    }

    /// Low-level archive for legacy data. Public Markdown uploads always
    /// go through notebook preparation and member review with a Wiki.
    pub async fn archive_raw_markdown(
        &self,
        member: &MemberRecord,
        title: String,
        content: String,
        kind: String,
    ) -> Result<ArchiveRawResult> {
        self.archive_raw(
            member,
            CommitRawInput {
                title,
                content,
                kind,
                ..Default::default()
            },
        )
        .await
    }

    pub async fn archive_raw(
        &self,
        member: &MemberRecord,
        raw: CommitRawInput,
    ) -> Result<ArchiveRawResult> {
        let bytes = raw.content.len();
        let res = self
            .commit_knowledge(
                member,
                CommitKnowledgeRequest {
                    raw: Some(raw),
                    wiki_updates: Vec::new(),
                    bounty: None,
                    log_summary: None,
                },
            )
            .await?;
        Ok(ArchiveRawResult {
            raw_revision: res.raw_revision,
            raw_reused: res.raw_reused,
            raw_path: res.raw_path.unwrap_or_default(),
            note_date: res.note_date.context("missing archive date")?,
            raw_url: res.raw_url,
            commit_hash: res.commit_hash,
            member_id: res.member_id,
            bytes,
        })
    }

    pub fn book_download_url(&self, book_slug: &str) -> String {
        format!(
            "{}/api/books/{book_slug}/pdf",
            self.config.public_url.trim_end_matches('/')
        )
    }

    pub fn list_books(&self) -> Result<Vec<BookSummary>> {
        let mut books = if self.config.vault_dir.join("dashboard-data.json").is_file() {
            self.snapshots
                .read(&self.config.vault_dir, &self.db)?
                .data
                .books
                .clone()
        } else {
            list_book_catalogs(&self.config.vault_dir)?
        };
        for book in &mut books {
            book.download_url = Some(self.book_download_url(&book.id));
        }
        Ok(books)
    }

    pub async fn bounty_status(&self, id: &str) -> Result<BountyEntry> {
        let _guard = self.write_lock.lock().await;
        find_bounty(&self.config.vault_dir, id)
    }

    pub async fn bounty_detail(&self, id: &str) -> Result<BountyEntry> {
        let _guard = self.write_lock.lock().await;
        find_bounty(&self.config.vault_dir, id)?.with_details(&self.config.vault_dir)
    }

    pub fn list_bounties(&self) -> Result<Vec<BountyEntry>> {
        parse_open_questions(&self.config.vault_dir)
    }

    pub fn find_study_peers(&self, topic: Option<&str>, days: i64) -> Result<Vec<StudyPeerTopic>> {
        self.ensure_wiki_indexed()?;
        find_study_peers(&self.config.vault_dir, &self.db, topic, days)
    }

    pub async fn ingest_uploaded_pdf(
        &self,
        member: &MemberRecord,
        tmp_file: &Path,
        title: String,
        title_explicit: bool,
        kind_opt: Option<String>,
    ) -> Result<CatalogPdfResult> {
        self.ingest_pdf(member, tmp_file, title, title_explicit, kind_opt, true)
            .await
    }

    pub(crate) async fn ingest_pdf(
        &self,
        member: &MemberRecord,
        tmp_file: &Path,
        title: String,
        title_explicit: bool,
        kind_opt: Option<String>,
        replace: bool,
    ) -> Result<CatalogPdfResult> {
        self.reserve_submission(&member.id)?;
        // Validate the staged upload before replacing a good copy, invalidating
        // its page cache, or blocking other writers on a large PDF.
        let title = pdf::sanitize_catalog_text(&title);
        let staged = tmp_file.to_owned();
        let fallback = title.clone();
        let inspection = tokio::task::spawn_blocking(move || pdf::inspect_pdf(&staged, &fallback))
            .await
            .map_err(|e| anyhow!("PDF worker join error: {e}"))
            .and_then(|result| result.map_err(|e| anyhow!("invalid PDF: {e}")))
            .inspect_err(|_| {
                let _ = fs::remove_file(tmp_file);
            })?;
        let book_slug = slugify(&title);
        let volume = self.book_jobs.lock(&book_slug).await;
        let staged = tmp_file.to_owned();
        let member_id = member.id.clone();
        self.write_task(move |service| {
            let tmp_file = staged.as_path();
            let now = Utc::now();
            fs::create_dir_all(&service.config.pdf_dir)?;

            let pdf_file_name = format!("{book_slug}.pdf");
            let final_pdf = service.config.pdf_dir.join(&pdf_file_name);
            if !replace
                && (final_pdf.exists()
                    || service
                        .config
                        .vault_dir
                        .join("library/books")
                        .join(&book_slug)
                        .exists())
            {
                bail!("duplicate_book: 已有同名馆藏，请补充版次或讲次后重新提交");
            }
            if fs::rename(tmp_file, &final_pdf).is_err() {
                // Cross-volume fallback must not truncate a working PDF on copy failure.
                let stage = service
                    .config
                    .pdf_dir
                    .join(format!(".upload-{:016x}.tmp", rand::random::<u64>()));
                let copied =
                    fs::copy(tmp_file, &stage).and_then(|_| fs::rename(&stage, &final_pdf));
                if copied.is_err() {
                    let _ = fs::remove_file(&stage);
                }
                let _ = fs::remove_file(tmp_file);
                copied?;
            }

            // Only generated slices belong to the cache, never arbitrary files.
            service.page_cache.invalidate(&book_slug);

            let display_title = if title_explicit {
                title
            } else {
                inspection.title.clone()
            };
            let book_kind = kind_opt
                .as_deref()
                .map(pdf::sanitize_catalog_text)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "pdf".to_string());

            let catalog = write_book_catalog(
                &service.config.vault_dir,
                &book_slug,
                &display_title,
                &member_id,
                inspection.page_count,
                &book_kind,
                &inspection.chapters,
            )?;

            drop(volume);
            refresh_book_snapshot(&service.config.vault_dir, &service.db, &catalog)?;

            let commit_hash = match git::commit_and_push(
                &service.config.vault_dir,
                &service.config.git_branch,
                service.config.git_remote.as_deref(),
                service.config.git_auto_push,
                &format!(
                    "colib(@{}): cataloged \"{}\" ({} pages)",
                    member_id, display_title, inspection.page_count
                ),
            ) {
                Ok(h) => h,
                Err(e) => {
                    tracing::warn!(error = %e, "git sync failed after cataloging PDF");
                    None
                }
            };

            let receipt_id = format!(
                "pdf-{}-{:08x}",
                now.format("%Y%m%d%H%M%S%3f"),
                rand::random::<u32>()
            );
            let _ = service.db.record_commit_receipt(
                &receipt_id,
                "catalog_pdf",
                &member_id,
                &format!("编目《{display_title}》({} 页)", inspection.page_count),
                commit_hash.as_deref(),
            );

            service.db.changed(Change::Books)?;
            Ok(CatalogPdfResult {
                book_slug,
                title: display_title,
                page_count: inspection.page_count,
                chapters: inspection.chapters.len(),
                commit_hash,
                member_id,
            })
        })
        .await
    }

    pub fn dashboard_overview(&self) -> Result<DashboardData> {
        self.dashboard_update(true)
    }

    pub fn dashboard_update(&self, graph: bool) -> Result<DashboardData> {
        self.ensure_wiki_indexed()?;
        let cached = self.snapshots.read(&self.config.vault_dir, &self.db)?;
        let d = &cached.data;
        let mut dash = if graph {
            d.clone()
        } else {
            DashboardData {
                graph: Default::default(),
                schema_version: d.schema_version,
                today: d.today.clone(),
                members: vec![],
                activities: d.activities.clone(),
                heatmap: d.heatmap.clone(),
                earlier_days: d.earlier_days.clone(),
                bounties: d.bounties.clone(),
                books: d.books.clone(),
                latest_receipt: None,
            }
        };
        crate::core::vault::refresh_dashboard_activity(&mut dash, &self.db)?;
        for bk in &mut dash.books {
            if bk.download_url.is_none() {
                bk.download_url = Some(self.book_download_url(&bk.id));
            }
        }
        Ok(dash)
    }

    pub fn inspect_note_on_demand(
        &self,
        member: &MemberRecord,
        target_or_path: Option<&str>,
        query: Option<&str>,
        pin_focus: bool,
    ) -> Result<InspectPayload> {
        self.ensure_wiki_indexed()?;
        let explicit = target_or_path
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let target_path = if let Some(t) = explicit {
            t
        } else if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let hits = self.db.search_wiki_terms(&[q.to_string()], 3)?;
            hits.into_iter()
                .next()
                .map(|h| h.path)
                .ok_or_else(|| anyhow!("no matching wiki page found for query '{q}'"))?
        } else {
            bail!("'target', 'path', or 'query' is required for view='note'");
        };

        let snapshot = self.snapshots.read(&self.config.vault_dir, &self.db)?;
        let payload = inspect_note_on_demand(
            &self.config.vault_dir,
            &self.db,
            &snapshot,
            self.config.git_remote.as_deref(),
            &self.config.git_branch,
            &target_path,
        )?;

        if pin_focus {
            if let Some(ref pol) = payload.polished {
                let _ = self.db.set_member_focus(&member.id, "note", &pol.path);
            } else {
                let _ = self.db.set_member_focus(&member.id, "note", &target_path);
            }
        }

        Ok(payload)
    }

    pub fn read_raw_note_on_demand(&self, rel_path: &str) -> Result<RawNoteView> {
        read_raw_note_on_demand(
            &self.config.vault_dir,
            rel_path,
            self.config.git_remote.as_deref(),
            &self.config.git_branch,
        )
    }

    pub fn get_member_focus(&self, member_id: &str) -> Result<Option<MemberFocus>> {
        self.db.get_member_focus(member_id)
    }

    pub fn pdf_view(
        &self,
        book_slug: Option<&str>,
        query: Option<&str>,
        page: Option<u32>,
        chapter_num: Option<u32>,
    ) -> Result<PdfViewPayload> {
        let id = book_slug.map(str::trim).filter(|s| !s.is_empty());
        // From a book card or citation we already know the exact ID. Keep
        // partial-title lookup for conversational queries and legacy callers.
        let exact = id.filter(|slug| {
            validate_book_slug(slug).is_ok()
                && self
                    .config
                    .vault_dir
                    .join("library/books")
                    .join(slug)
                    .join("CATALOG.md")
                    .is_file()
        });
        let resolved_slug = if let Some(slug) = exact {
            slug.to_owned()
        } else {
            let needle = id.or(query).unwrap_or("").trim().to_lowercase();
            self.list_books()?
                .into_iter()
                .find(|book| {
                    book.id.to_lowercase().contains(&needle)
                        || book.title.to_lowercase().contains(&needle)
                })
                .map(|book| book.id)
                .ok_or_else(|| {
                    if needle.is_empty() {
                        anyhow!("library has no books yet")
                    } else {
                        anyhow!("no book matching '{needle}' found in library")
                    }
                })?
        };

        let download_url = Some(self.book_download_url(&resolved_slug));
        build_pdf_view(
            &self.config.vault_dir,
            &self.db,
            &resolved_slug,
            page,
            chapter_num,
            download_url,
        )
    }

    pub async fn slice_pdf_page(&self, book_slug: &str, page: u32) -> Result<Vec<u8>> {
        validate_book_slug(book_slug)?;
        if page == 0 {
            bail!("page must be >= 1");
        }
        let pdf_path = self.config.pdf_dir.join(format!("{book_slug}.pdf"));
        if !pdf_path.is_file() {
            bail!("PDF binary not found for '{book_slug}'");
        }

        let cache = self.page_cache.clone();
        let slug = book_slug.to_owned();
        let volume = self.book_jobs.lock(book_slug).await;
        tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            // Keep ownership in the worker if an MCP request is cancelled.
            let _working = volume;
            let src_mtime = fs::metadata(&pdf_path)?.modified().ok();
            if let Some(cached) = cache.load(&slug, page, src_mtime) {
                return Ok(cached);
            }
            let sliced = pdf::slice_pdf_pages(&pdf_path, page, page)?;
            let _ = cache.store(&slug, page, &sliced);
            Ok(sliced)
        })
        .await
        .map_err(|e| anyhow!("PDF worker join error: {e}"))?
    }

    pub async fn open_pdf(&self, book_slug: &str) -> Result<Option<tokio::fs::File>> {
        validate_book_slug(book_slug)?;
        let path = self.config.pdf_dir.join(format!("{book_slug}.pdf"));
        match tokio::fs::File::open(path).await {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn read_pdf_bytes(&self, book_slug: &str) -> Result<Option<Vec<u8>>> {
        use tokio::io::AsyncReadExt;
        let Some(mut file) = self.open_pdf(book_slug).await? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).await?;
        Ok(Some(bytes))
    }

    pub async fn admin_revert(&self, member: &MemberRecord, target: &str) -> Result<RevertResult> {
        if member.role != "admin" {
            bail!(super::reject("permission_denied", "admin role required"));
        }
        let member_id = member.id.clone();
        let target = target.to_owned();
        self.write_task(move |s| s.revert_locked(&member_id, &target))
            .await
    }

    fn revert_locked(&self, member_id: &str, target: &str) -> Result<RevertResult> {
        let vault_dir = &self.config.vault_dir;
        git::ensure_repo(
            vault_dir,
            &self.config.git_branch,
            self.config.git_remote.as_deref(),
        )?;

        let (resolved_hash, matched_job_id) = if let Some(job) = self.db.get_job(target)? {
            let hash = job
                .commit_hash
                .clone()
                .with_context(|| format!("job '{}' has no commit_hash to revert", target))?;
            (hash, Some(job.id))
        } else {
            (target.to_string(), None)
        };

        let revert_hash = git::revert_commit(vault_dir, &resolved_hash)?;
        // Receipts use Git's abbreviated object id. A successful full-hash
        // revert must retire the same receipt and its notifications too.
        let matched = self.db.find_job_by_commit(&resolved_hash)?;
        let event_hash = matched
            .as_ref()
            .and_then(|j| j.commit_hash.as_deref())
            .unwrap_or(&resolved_hash)
            .to_owned();
        if let Some(jid) = matched_job_id.or_else(|| matched.map(|j| j.id)) {
            self.db.mark_job_reverted(&jid)?;
        }

        let ts = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
        let _ = append_log_entry(
            vault_dir,
            &ts,
            member_id,
            &format!("revert-{resolved_hash}"),
            &format!("一键回滚提交 `{resolved_hash}` -> `{revert_hash}`"),
        );

        rebuild_derived_files(vault_dir, &self.db)?;
        self.db.forget_event(&event_hash)?;
        self.db.changed(Change::All)?;
        let _ = git::commit_and_push(
            vault_dir,
            &self.config.git_branch,
            self.config.git_remote.as_deref(),
            self.config.git_auto_push,
            &format!("colib(revert): rebuild indexes after reverting {resolved_hash}"),
        )?;

        Ok(RevertResult {
            reverted_commit: resolved_hash,
            revert_commit: revert_hash,
        })
    }

    pub async fn admin_lint(&self, member: &MemberRecord) -> Result<LintResult> {
        if member.role != "admin" {
            bail!(super::reject("permission_denied", "admin role required"));
        }
        self.write_task(|s| s.lint_locked()).await
    }

    fn lint_locked(&self) -> Result<LintResult> {
        use crate::core::vault::{rebuild_scanned, scan_wiki_pages};
        let vault_dir = &self.config.vault_dir;
        let nodes = scan_wiki_pages(vault_dir);
        rebuild_scanned(vault_dir, &self.db, &nodes)?;
        self.db.changed(Change::All)?;
        let gaps = self.db.find_wiki_gaps()?;
        let linked: BTreeSet<_> = nodes.iter().flat_map(|n| n.links.iter()).collect();
        let mut orphan_pages = Vec::new();
        let mut missing_tags = Vec::new();
        let mut broken_sources = Vec::new();

        for n in &nodes {
            if n.links.is_empty() && !linked.contains(&n.slug) {
                orphan_pages.push(n.path.clone());
            }
            if n.tags
                .iter()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect::<BTreeSet<_>>()
                .len()
                < 4
            {
                missing_tags.push(n.path.clone());
            }
            if n.sources.is_empty() {
                broken_sources.push(format!("- `{}` 缺少 `sources`", n.path));
            }
            for src in &n.sources {
                let exists = (src.starts_with("raw/") || src.starts_with("library/"))
                    && safe_vault_path(vault_dir, src).is_ok_and(|p| p.is_file());
                if !exists && !self.db.is_withdrawn(src)? {
                    broken_sources.push(format!("- `{}` 中的来源 `{src}` 无效", n.path));
                }
            }
        }

        let today = Utc::now().format("%Y-%m-%d").to_string();
        let report_rel = format!("wiki/maintenance/lint-{today}.md");
        let report_full = safe_vault_path(vault_dir, &report_rel)?;
        if let Some(parent) = report_full.parent() {
            fs::create_dir_all(parent)?;
        }

        let gaps_md = if gaps.is_empty() {
            "_无未建页概念缺口_".to_string()
        } else {
            gaps.iter()
                .map(|g| format!("- `{}` (被引用自: {})", g.slug, g.referenced_by.join(", ")))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let orphans_md = if orphan_pages.is_empty() {
            "_无孤立概念页_".to_string()
        } else {
            orphan_pages
                .iter()
                .map(|p| format!("- `{p}`"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let tags_md = if missing_tags.is_empty() {
            "_所有概念页均有至少 4 个不同的标签_".to_string()
        } else {
            missing_tags
                .iter()
                .map(|p| format!("- `{p}`"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let sources_md = if broken_sources.is_empty() {
            "_全部 sources 溯源路径有效_".to_string()
        } else {
            broken_sources.join("\n")
        };

        let report_md = format!(
            "---\ntags: [lint, maintenance]\nupdated: \"{today}\"\n---\n\n# 知识库静态巡检报告 ({today})\n\n\
             - 知识缺口（悬空 links）：{}\n- 孤立概念页（无入链且无出链）：{}\n- 标签不足 4 个：{}\n- 损坏 sources 路径：{}\n\n\
             ## 知识缺口详情\n{gaps_md}\n\n\
             ## 孤立概念页\n{orphans_md}\n\n\
             ## 标签不足 4 个\n{tags_md}\n\n\
             ## 损坏 sources 溯源\n{sources_md}\n",
            gaps.len(),
            orphan_pages.len(),
            missing_tags.len(),
            broken_sources.len()
        );
        crate::core::vault::replace_file(&report_full, report_md)?;

        if vault_dir.join(".git").exists() {
            git::commit_and_push(
                vault_dir,
                &self.config.git_branch,
                self.config.git_remote.as_deref(),
                self.config.git_auto_push,
                &format!("colib(lint): static health report {today}"),
            )?;
        }

        let summary = format!(
            "纯逻辑巡检完成：{} 个缺口节点、{} 个孤立页、{} 个标签不足的页面、{} 条失效 sources（详见 {report_rel}）",
            gaps.len(),
            orphan_pages.len(),
            missing_tags.len(),
            broken_sources.len()
        );
        Ok(LintResult {
            report_path: report_rel,
            summary,
        })
    }
}
