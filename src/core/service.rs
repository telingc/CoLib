use crate::core::auth::authenticate_bearer;
use crate::core::config::AppConfig;
use crate::core::db::{Db, MemberFocus, MemberRecord, WikiDirEntry, WikiGap, WikiSearchHit};
use crate::core::git;
use crate::core::pdf;
use crate::core::search::{find_study_peers, sync_wiki_index, StudyPeerTopic};
use crate::core::vault::{
    add_bounty, append_log_entry, build_pdf_view, content_sha256, derive_contributors,
    derive_wiki_links, extract_title, extract_wikilinks, inspect_note_on_demand, member_from_raw_path,
    normalize_rel_path, normalize_wiki_slug, parse_book_catalog, parse_frontmatter,
    parse_open_questions, read_raw_note_on_demand, read_raw_source_meta, rebuild_derived_files,
    render_raw_markdown, render_wiki_markdown, resolve_github_blob_url, resolve_wiki_file_path,
    safe_vault_path, scan_wiki_pages, slugify, solve_bounty, validate_wiki_slug,
    write_book_catalog, BookSummary, BountyEntry, DashboardData, DocFrontmatter, InspectPayload,
    PdfViewPayload, RawNoteView,
};
use crate::prompts::PromptStore;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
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

#[derive(Debug, Clone, Deserialize)]
pub struct CommitRawInput {
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Deserialize)]
pub struct CommitBountyInput {
    pub action: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub citation: Option<String>,
    #[serde(default)]
    pub bounty_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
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

#[derive(Debug, Clone, Serialize)]
pub struct CommittedWikiPage {
    pub slug: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub base_sha: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommitKnowledgeResult {
    pub commit_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_url: Option<String>,
    pub wiki_pages: Vec<CommittedWikiPage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounty_id: Option<String>,
    pub member_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveRawResult {
    pub raw_path: String,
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
}

impl CoreService {
    pub fn new(config: Arc<AppConfig>, db: Db, prompts: Arc<PromptStore>) -> Self {
        Self {
            config,
            db,
            prompts,
            write_lock: Arc::new(AsyncMutex::new(())),
        }
    }

    pub fn authenticate_bearer(&self, auth_header: Option<&str>) -> Result<Option<MemberRecord>> {
        authenticate_bearer(&self.db, auth_header)
    }

    pub fn check_rate_limit(&self, member_id: &str) -> Result<bool> {
        self.db
            .check_and_record_rate_limit(member_id, self.config.member_hourly_limit)
    }

    /// Run Git repository check, deterministic wiki graph reindex, and derived JSON/Markdown sync.
    pub fn spawn_background_sync(&self) {
        let bg_cfg = self.config.clone();
        let bg_db = self.db.clone();
        tokio::spawn(async move {
            if let Err(e) = git::ensure_repo(
                &bg_cfg.vault_dir,
                &bg_cfg.git_branch,
                bg_cfg.git_remote.as_deref(),
            ) {
                tracing::warn!(error = %e, "background git ensure_repo warning");
            }
            match sync_wiki_index(&bg_cfg.vault_dir, &bg_db) {
                Ok(indexed) => {
                    let _ = rebuild_derived_files(&bg_cfg.vault_dir, &bg_db);
                    tracing::info!(indexed, "background wiki graph sync complete");
                }
                Err(e) => {
                    tracing::warn!(error = %e, "background wiki graph sync warning");
                }
            }
        });
    }

    pub fn ensure_wiki_indexed(&self) -> Result<()> {
        if self.db.list_wiki_directory()?.is_empty() && !scan_wiki_pages(&self.config.vault_dir).is_empty()
        {
            sync_wiki_index(&self.config.vault_dir, &self.db)?;
        }
        Ok(())
    }

    pub fn locate_wiki(&self, queries: Option<&[String]>, limit: usize) -> Result<LocateWikiResult> {
        self.ensure_wiki_indexed()?;
        let all_gaps = self.db.find_wiki_gaps()?;

        let cleaned: Vec<String> = queries
            .unwrap_or(&[])
            .iter()
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty())
            .collect();

        if cleaned.is_empty() {
            let entries = self.db.list_wiki_directory()?;
            return Ok(LocateWikiResult {
                mode: "directory".to_string(),
                entries,
                hits: Vec::new(),
                gaps: all_gaps,
            });
        }

        let hits = self.db.search_wiki_terms(&cleaned, limit.clamp(1, 20))?;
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
                    || cleaned_lower.iter().any(|t| gl.contains(t) || t.contains(&gl))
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

            if norm.starts_with("raw/") {
                let full = safe_vault_path(&self.config.vault_dir, &norm)?;
                if !full.is_file() {
                    bail!("raw note '{norm}' not found");
                }
                let raw_text = fs::read_to_string(&full)?;
                let (fm, body) = parse_frontmatter(&raw_text);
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
                    markdown: body.trim().to_string(),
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
                let meta = read_raw_source_meta(
                    &self.config.vault_dir,
                    src_rel,
                    self.config.git_remote.as_deref(),
                    &self.config.git_branch,
                );
                let src_md = if with_sources {
                    safe_vault_path(&self.config.vault_dir, &meta.path)
                        .ok()
                        .filter(|p| p.is_file())
                        .and_then(|p| fs::read_to_string(p).ok())
                        .map(|txt| {
                            let (_, b) = parse_frontmatter(&txt);
                            b.trim().to_string()
                        })
                } else {
                    None
                };
                sources.push(ReadSourceRef {
                    path: meta.path,
                    member_id: meta.member_id,
                    title: meta.title,
                    url: meta.url,
                    markdown: src_md,
                });
            }

            if pin_candidate.is_none() {
                pin_candidate = Some(rel_path.clone());
            }

            items.push(ReadTargetItem {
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
        if req.raw.is_none() && req.wiki_updates.is_empty() && req.bounty.is_none() {
            bail!("commit requires at least one of: raw, wiki_updates, or bounty");
        }

        let _guard = self.write_lock.lock().await;
        if !self.check_rate_limit(&member.id)? {
            bail!("hourly submission limit reached for @{}", member.id);
        }

        let now = Utc::now();
        let year = now.format("%Y").to_string();
        let today = now.format("%Y-%m-%d").to_string();

        // 1. Pre-validate optional raw archive (strictly locked to raw/<member.id>/)
        let prepared_raw: Option<(String, PathBuf, String)> = if let Some(ref raw_in) = req.raw {
            let title = raw_in.title.trim();
            if title.is_empty() {
                bail!("raw.title is required");
            }
            if raw_in.content.trim().is_empty() {
                bail!("raw.content must not be empty");
            }
            if raw_in.content.len() > self.config.max_md_bytes {
                bail!(
                    "raw.content exceeds {} bytes limit",
                    self.config.max_md_bytes
                );
            }
            let kind = if raw_in.kind.trim().is_empty() {
                "note"
            } else {
                raw_in.kind.trim()
            };
            let base_slug = slugify(title);
            let mut candidate_rel = format!("raw/{}/{year}/{today}-{base_slug}.md", member.id);
            let mut candidate_full = safe_vault_path(&self.config.vault_dir, &candidate_rel)?;
            let mut suffix = 2usize;
            while candidate_full.exists() {
                candidate_rel =
                    format!("raw/{}/{year}/{today}-{base_slug}-{suffix}.md", member.id);
                candidate_full = safe_vault_path(&self.config.vault_dir, &candidate_rel)?;
                suffix += 1;
            }
            let rendered = render_raw_markdown(title, &member.id, kind, &today, &raw_in.content);
            Some((candidate_rel, candidate_full, rendered))
        } else {
            None
        };

        let staged_raw_rel = prepared_raw.as_ref().map(|(rel, _, _)| rel.clone());

        // 2. Pre-validate ALL wiki updates BEFORE touching disk (optimistic lock + schema + shrink guardrail)
        let mut prepared_wikis: Vec<PreparedWikiWrite> = Vec::with_capacity(req.wiki_updates.len());
        for upd in &req.wiki_updates {
            let slug = validate_wiki_slug(&upd.slug)?;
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

            if let Some((ref existing_rel, ref existing_full)) = existing_opt {
                let existing_raw = fs::read_to_string(existing_full)?;
                let current_sha = content_sha256(&existing_raw);
                let provided_sha = upd
                    .base_sha
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if provided_sha != Some(current_sha.as_str()) {
                    bail!(
                        "conflict: '{existing_rel}' was modified or base_sha is missing (current base_sha: {current_sha}); call read() and merge before retrying"
                    );
                }

                let (_, old_body) = parse_frontmatter(&existing_raw);
                let old_chars = old_body.trim().chars().count();
                let new_chars = upd.markdown_body.trim().chars().count();
                if old_chars > 300 && !upd.allow_shrink && (new_chars * 100) < (old_chars * 65) {
                    bail!(
                        "shrink guardrail rejected '{flat_rel}': new body ({new_chars} chars) shrank >35% below existing ({old_chars} chars); pass full merged content or allow_shrink=true if intentional"
                    );
                }
            }

            let trimmed_body = upd.markdown_body.trim();
            if !trimmed_body.lines().any(|l| l.trim_start().starts_with("# ")) {
                bail!("wiki_updates['{slug}'].markdown_body must contain a '# Title' H1 heading");
            }

            let tags: Vec<String> = upd
                .tags
                .iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            if tags.is_empty() {
                bail!("wiki_updates['{slug}'].tags must contain at least one keyword");
            }

            let mut sources: Vec<String> = upd
                .sources
                .iter()
                .map(|s| normalize_rel_path(Path::new(s.trim().trim_start_matches('/'))))
                .filter(|s| !s.is_empty())
                .collect();
            if let Some(ref raw_rel) = staged_raw_rel {
                if !sources.iter().any(|s| s == raw_rel) {
                    sources.push(raw_rel.clone());
                }
            }
            for src in &sources {
                if !src.starts_with("raw/") && !src.starts_with("library/") {
                    bail!("wiki_updates['{slug}'].sources entry '{src}' must start with raw/ or library/");
                }
                if staged_raw_rel.as_deref() != Some(src.as_str()) {
                    let src_full = safe_vault_path(&self.config.vault_dir, src)?;
                    if !src_full.is_file() {
                        bail!("wiki_updates['{slug}'].sources entry '{src}' does not exist in vault");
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
                updated: today.clone(),
                ..Default::default()
            };
            let rendered_text = render_wiki_markdown(&fm, trimmed_body)?;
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

        // 3. Pre-validate optional bounty operation
        if let Some(ref b) = req.bounty {
            match b.action.trim() {
                "open" => {
                    if b.title.as_deref().map(str::trim).unwrap_or("").is_empty() {
                        bail!("bounty.title is required when action='open'");
                    }
                }
                "solve" => {
                    if b.bounty_id.as_deref().map(str::trim).unwrap_or("").is_empty() {
                        bail!("bounty.bounty_id is required when action='solve'");
                    }
                }
                other => bail!("invalid bounty.action '{other}' (expected 'open' or 'solve')"),
            }
        }

        // 4. Write validated files atomically
        if let Some((_, ref raw_full, ref raw_rendered)) = prepared_raw {
            if let Some(parent) = raw_full.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(raw_full, raw_rendered)?;
        }

        let mut wiki_pages = Vec::with_capacity(prepared_wikis.len());
        for pw in &prepared_wikis {
            if let Some(parent) = pw.full_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&pw.full_path, &pw.rendered_text)?;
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

        let mut bounty_id: Option<String> = None;
        if let Some(ref b) = req.bounty {
            match b.action.trim() {
                "open" => {
                    let created = add_bounty(
                        &self.config.vault_dir,
                        &member.id,
                        b.title.as_deref().unwrap_or(""),
                        b.citation.as_deref().unwrap_or("待补充出处"),
                    )?;
                    bounty_id = Some(created.id);
                }
                "solve" => {
                    let bid = b.bounty_id.as_deref().unwrap_or("").trim();
                    if solve_bounty(&self.config.vault_dir, bid, &member.id)? {
                        bounty_id = Some(bid.to_string());
                    } else {
                        bail!("open bounty '{bid}' not found");
                    }
                }
                _ => {}
            }
        }

        let receipt_id = format!("commit-{}", now.format("%Y%m%d%H%M%S%3f"));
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
        append_log_entry(&self.config.vault_dir, &ts, &member.id, &receipt_id, &summary)?;

        sync_wiki_index(&self.config.vault_dir, &self.db)?;
        rebuild_derived_files(&self.config.vault_dir, &self.db)?;

        let commit_hash = git::commit_and_push(
            &self.config.vault_dir,
            &self.config.git_branch,
            self.config.git_remote.as_deref(),
            self.config.git_auto_push,
            &format!("colib(@{}): {summary}", member.id),
        )?;

        let _ = self.db.record_commit_receipt(
            &receipt_id,
            if wiki_pages.is_empty() { "raw_archive" } else { "commit" },
            &member.id,
            &summary,
            commit_hash.as_deref(),
        );

        if let Some(first_wiki) = wiki_pages.first() {
            let _ = self.db.set_member_focus(&member.id, "note", &first_wiki.path);
        }

        let raw_url = staged_raw_rel.as_deref().and_then(|r| {
            resolve_github_blob_url(
                self.config.git_remote.as_deref(),
                &self.config.git_branch,
                r,
            )
        });

        Ok(CommitKnowledgeResult {
            commit_hash,
            raw_path: staged_raw_rel,
            raw_url,
            wiki_pages,
            bounty_id,
            member_id: member.id.clone(),
        })
    }

    /// Direct raw `.md` upload endpoint (`POST /api/upload`), deterministic git archive without LLM.
    pub async fn archive_raw_markdown(
        &self,
        member: &MemberRecord,
        title: String,
        content: String,
        kind: String,
    ) -> Result<ArchiveRawResult> {
        let bytes = content.len();
        let res = self
            .commit_knowledge(
                member,
                CommitKnowledgeRequest {
                    raw: Some(CommitRawInput {
                        title,
                        content,
                        kind,
                    }),
                    wiki_updates: Vec::new(),
                    bounty: None,
                    log_summary: None,
                },
            )
            .await?;
        Ok(ArchiveRawResult {
            raw_path: res.raw_path.unwrap_or_default(),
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
        let books_dir = self.config.vault_dir.join("library").join("books");
        let mut books = Vec::new();
        if books_dir.exists() {
            for entry in fs::read_dir(&books_dir)? {
                let p = entry?.path();
                if p.is_dir() {
                    if let Some(mut b) = parse_book_catalog(&p.join("CATALOG.md"))? {
                        b.download_url = Some(self.book_download_url(&b.id));
                        books.push(b);
                    }
                }
            }
        }
        books.sort_by(|a, b| a.title.cmp(&b.title));
        Ok(books)
    }

    pub fn list_bounties(&self) -> Result<Vec<BountyEntry>> {
        parse_open_questions(&self.config.vault_dir)
    }

    pub fn find_study_peers(
        &self,
        topic: Option<&str>,
        days: i64,
    ) -> Result<Vec<StudyPeerTopic>> {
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
        let _guard = self.write_lock.lock().await;
        let now = Utc::now();
        let book_slug = slugify(&title);
        fs::create_dir_all(&self.config.pdf_dir)?;

        let pdf_file_name = format!("{book_slug}.pdf");
        let final_pdf = self.config.pdf_dir.join(&pdf_file_name);
        if fs::rename(tmp_file, &final_pdf).is_err() {
            fs::copy(tmp_file, &final_pdf)?;
            let _ = fs::remove_file(tmp_file);
        }

        // Invalidate any stale per-page preview cache when replacing an uploaded PDF
        let cache_dir = self
            .config
            .data_dir
            .join("tmp")
            .join("pdf-cache")
            .join(&book_slug);
        if cache_dir.exists() {
            let _ = fs::remove_dir_all(&cache_dir);
        }

        let inspection = match pdf::inspect_pdf(&final_pdf, &title) {
            Ok(info) => info,
            Err(e) => {
                let _ = fs::remove_file(&final_pdf);
                return Err(anyhow!("invalid PDF: {e}"));
            }
        };

        let display_title = if title_explicit {
            title
        } else {
            inspection.title.clone()
        };
        let book_kind = kind_opt.unwrap_or_else(|| "pdf".to_string());

        write_book_catalog(
            &self.config.vault_dir,
            &book_slug,
            &display_title,
            &member.id,
            inspection.page_count,
            &book_kind,
            &inspection.chapters,
        )?;

        sync_wiki_index(&self.config.vault_dir, &self.db)?;
        rebuild_derived_files(&self.config.vault_dir, &self.db)?;

        let commit_hash = match git::commit_and_push(
            &self.config.vault_dir,
            &self.config.git_branch,
            self.config.git_remote.as_deref(),
            self.config.git_auto_push,
            &format!(
                "colib(@{}): cataloged \"{}\" ({} pages)",
                member.id, display_title, inspection.page_count
            ),
        ) {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!(error = %e, "git sync failed after cataloging PDF");
                None
            }
        };

        let receipt_id = format!("pdf-{}", now.format("%Y%m%d%H%M%S%3f"));
        let _ = self.db.record_commit_receipt(
            &receipt_id,
            "catalog_pdf",
            &member.id,
            &format!("编目《{display_title}》({} 页)", inspection.page_count),
            commit_hash.as_deref(),
        );

        Ok(CatalogPdfResult {
            book_slug,
            title: display_title,
            page_count: inspection.page_count,
            chapters: inspection.chapters.len(),
            commit_hash,
            member_id: member.id.clone(),
        })
    }

    pub fn dashboard_overview(&self) -> Result<DashboardData> {
        let _ = self.ensure_wiki_indexed();
        let mut dash = crate::core::vault::load_or_build_dashboard(&self.config.vault_dir, &self.db)?;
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

        let payload = inspect_note_on_demand(
            &self.config.vault_dir,
            &self.db,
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
        let books = self.list_books()?;
        let resolved_slug = if let Some(slug) = book_slug.map(str::trim).filter(|s| !s.is_empty())
        {
            if books.iter().any(|b| b.id == slug) {
                slug.to_string()
            } else {
                let sl = slug.to_lowercase();
                books
                    .iter()
                    .find(|b| {
                        b.id.to_lowercase().contains(&sl) || b.title.to_lowercase().contains(&sl)
                    })
                    .map(|b| b.id.clone())
                    .unwrap_or_else(|| slug.to_string())
            }
        } else if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let ql = q.to_lowercase();
            books
                .iter()
                .find(|b| {
                    b.id.to_lowercase().contains(&ql) || b.title.to_lowercase().contains(&ql)
                })
                .map(|b| b.id.clone())
                .ok_or_else(|| anyhow!("no book matching '{q}' found in library"))?
        } else {
            books
                .first()
                .map(|b| b.id.clone())
                .ok_or_else(|| anyhow!("library has no books yet"))?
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

        let cache_dir = self
            .config
            .data_dir
            .join("tmp")
            .join("pdf-cache")
            .join(book_slug);
        let cache_path = cache_dir.join(format!("p{page}.pdf"));

        tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            let src_mtime = fs::metadata(&pdf_path)?.modified().ok();
            if cache_path.is_file() {
                let cache_mtime = fs::metadata(&cache_path)?.modified().ok();
                let is_fresh = match (src_mtime, cache_mtime) {
                    (Some(s), Some(c)) => c >= s,
                    _ => true,
                };
                if is_fresh {
                    if let Ok(cached) = fs::read(&cache_path) {
                        if cached.starts_with(b"%PDF-") {
                            return Ok(cached);
                        }
                    }
                }
            }

            let sliced = pdf::slice_pdf_pages(&pdf_path, page, page)?;
            if fs::create_dir_all(&cache_dir).is_ok() {
                let tmp_cache = cache_dir.join(format!("p{page}.tmp"));
                if fs::write(&tmp_cache, &sliced).is_ok() {
                    let _ = fs::rename(&tmp_cache, &cache_path);
                }
            }
            Ok(sliced)
        })
        .await
        .map_err(|e| anyhow!("PDF worker join error: {e}"))?
    }

    pub async fn read_pdf_bytes(&self, book_slug: &str) -> Result<Option<Vec<u8>>> {
        validate_book_slug(book_slug)?;
        let pdf_path = self.config.pdf_dir.join(format!("{book_slug}.pdf"));
        if !pdf_path.is_file() {
            return Ok(None);
        }
        let bytes = tokio::fs::read(&pdf_path).await?;
        Ok(Some(bytes))
    }

    pub async fn admin_revert(&self, member: &MemberRecord, target: &str) -> Result<RevertResult> {
        if member.role != "admin" {
            bail!("admin role required");
        }
        let _guard = self.write_lock.lock().await;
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
            let maybe_job = self.db.find_job_by_commit(target)?;
            (target.to_string(), maybe_job.map(|j| j.id))
        };

        let revert_hash = git::revert_commit(vault_dir, &resolved_hash)?;
        if let Some(jid) = matched_job_id {
            self.db.mark_job_reverted(&jid)?;
        }

        let ts = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
        let _ = append_log_entry(
            vault_dir,
            &ts,
            &member.id,
            &format!("revert-{resolved_hash}"),
            &format!("一键回滚提交 `{resolved_hash}` -> `{revert_hash}`"),
        );

        sync_wiki_index(vault_dir, &self.db)?;
        rebuild_derived_files(vault_dir, &self.db)?;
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
            bail!("admin role required");
        }
        let _guard = self.write_lock.lock().await;
        let vault_dir = &self.config.vault_dir;
        sync_wiki_index(vault_dir, &self.db)?;
        rebuild_derived_files(vault_dir, &self.db)?;

        let gaps = self.db.find_wiki_gaps()?;
        let nodes = self.db.list_wiki_nodes()?;

        let mut orphan_pages = Vec::new();
        let mut missing_tags = Vec::new();
        let mut broken_sources = Vec::new();

        for n in &nodes {
            let (_, backlinks) = self.db.get_wiki_neighbors(&n.slug).unwrap_or_default();
            if backlinks.is_empty() && n.links.is_empty() {
                orphan_pages.push(n.path.clone());
            }
            if n.tags.is_empty() {
                missing_tags.push(n.path.clone());
            }
            for src in &n.sources {
                let exists = safe_vault_path(vault_dir, src)
                    .map(|p| p.is_file())
                    .unwrap_or(false);
                if !exists {
                    broken_sources.push(format!("- `{}` 中的 `sources`: `{src}` 不存在", n.path));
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
            "_全部概念页均包含 YAML tags_".to_string()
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
             - 知识缺口（悬空 links）：{}\n- 孤立概念页（无入链且无出链）：{}\n- 缺失 YAML tags：{}\n- 损坏 sources 路径：{}\n\n\
             ## 知识缺口详情\n{gaps_md}\n\n\
             ## 孤立概念页\n{orphans_md}\n\n\
             ## 缺失 YAML tags\n{tags_md}\n\n\
             ## 损坏 sources 溯源\n{sources_md}\n",
            gaps.len(),
            orphan_pages.len(),
            missing_tags.len(),
            broken_sources.len()
        );
        fs::write(&report_full, report_md)?;

        if vault_dir.join(".git").exists() {
            let _ = git::commit_and_push(
                vault_dir,
                &self.config.git_branch,
                self.config.git_remote.as_deref(),
                self.config.git_auto_push,
                &format!("colib(lint): static health report {today}"),
            );
        }

        let summary = format!(
            "纯逻辑巡检完成：{} 个缺口节点、{} 个孤立页、{} 个缺 tags、{} 条失效 sources（详见 {report_rel}）",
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

fn validate_book_slug(book_slug: &str) -> Result<()> {
    if book_slug.is_empty()
        || book_slug.contains("..")
        || book_slug.contains('/')
        || book_slug.contains('\\')
    {
        bail!("invalid book_slug '{book_slug}'");
    }
    Ok(())
}
