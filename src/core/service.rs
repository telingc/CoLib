use crate::core::auth::authenticate_bearer;
use crate::core::config::AppConfig;
use crate::core::db::{Db, JobRecord, MemberRecord};
use crate::core::gemini::AiBackend;
use crate::core::git;
use crate::core::librarian::{
    revert_commit_safe, run_lint, IngestChapterPayload, IngestPdfPayload, LibrarianHandle,
    SubmitMdPayload,
};
use crate::core::pdf;
use crate::core::search::{find_study_peers, index_single_markdown, reindex_vault, search_library, SearchHit, StudyPeerTopic};
use crate::core::vault::{
    build_pdf_view, extract_wikilinks, inspect_note_pair, load_graph, load_or_build_dashboard,
    normalize_rel_path, parse_book_catalog, parse_frontmatter, parse_open_questions,
    rebuild_derived_files, render_with_frontmatter, safe_vault_path, slugify, write_book_catalog,
    BookSummary, BountyEntry, DashboardData, DocFrontmatter, GraphData, InspectPayload,
    PdfViewPayload,
};
use crate::prompts::PromptStore;
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize)]
pub struct PageListItem {
    pub path: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadPageResult {
    pub path: String,
    pub links: Vec<String>,
    pub backlinks: Vec<String>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PulseResult {
    pub topics: Vec<StudyPeerTopic>,
    pub jobs: Vec<JobRecord>,
}

#[derive(Debug, Clone)]
pub struct SubmitMarkdownRequest {
    pub title: String,
    pub content: String,
    pub kind: String,
    pub library_citation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubmitMarkdownResult {
    pub job_id: String,
    pub raw_path: String,
    pub member_id: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub enum UploadPdfResult {
    ShortAutoIngest {
        job_id: String,
        book_slug: String,
        title: String,
        page_count: u32,
        chapters: usize,
        member_id: String,
    },
    LongOnDemand {
        book_slug: String,
        title: String,
        page_count: u32,
        chapters: usize,
        commit_hash: Option<String>,
        member_id: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct IngestChapterResult {
    pub job_id: String,
    pub book_slug: String,
    pub chapter_num: u32,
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

/// Domain knowledge engine facade (CoLib本体), independent of transport adapters.
#[derive(Clone)]
pub struct CoreService {
    pub config: Arc<AppConfig>,
    pub db: Db,
    pub ai: Arc<dyn AiBackend>,
    pub librarian: LibrarianHandle,
    pub prompts: Arc<PromptStore>,
}

impl CoreService {
    pub fn new(
        config: Arc<AppConfig>,
        db: Db,
        ai: Arc<dyn AiBackend>,
        librarian: LibrarianHandle,
        prompts: Arc<PromptStore>,
    ) -> Self {
        Self {
            config,
            db,
            ai,
            librarian,
            prompts,
        }
    }

    pub fn authenticate_bearer(&self, auth_header: Option<&str>) -> Result<Option<MemberRecord>> {
        authenticate_bearer(&self.db, auth_header)
    }

    pub fn check_rate_limit(&self, member_id: &str) -> Result<bool> {
        self.db
            .check_and_record_rate_limit(member_id, self.config.member_hourly_limit)
    }

    /// Run Git repository check, incremental vault reindex, and derived file sync in the background.
    pub fn spawn_background_sync(&self) {
        let bg_cfg = self.config.clone();
        let bg_db = self.db.clone();
        let bg_ai = self.ai.clone();
        tokio::spawn(async move {
            if let Err(e) = git::ensure_repo(
                &bg_cfg.vault_dir,
                &bg_cfg.git_branch,
                bg_cfg.git_remote.as_deref(),
            ) {
                tracing::warn!(error = %e, "background git ensure_repo warning");
            }
            match reindex_vault(&bg_cfg.vault_dir, &bg_db, bg_ai.as_ref(), false).await {
                Ok(indexed) => {
                    let _ = rebuild_derived_files(&bg_cfg.vault_dir, &bg_db);
                    tracing::info!(indexed, "background vault sync complete");
                }
                Err(e) => {
                    tracing::warn!(error = %e, "background vault sync warning");
                }
            }
        });
    }

    pub fn browse_overview(&self) -> Result<String> {
        let vault_dir = &self.config.vault_dir;
        let index_md = fs::read_to_string(vault_dir.join("INDEX.md")).unwrap_or_default();
        let shelf_md =
            fs::read_to_string(vault_dir.join("library").join("SHELF.md")).unwrap_or_default();
        let oq_md =
            fs::read_to_string(vault_dir.join("wiki").join("OPEN_QUESTIONS.md")).unwrap_or_default();
        Ok(format!("{index_md}\n---\n{shelf_md}\n---\n{oq_md}"))
    }

    pub fn browse_pages(
        &self,
        prefix: &str,
        contributor: Option<&str>,
    ) -> Result<Vec<PageListItem>> {
        let vault_dir = &self.config.vault_dir;
        let contributor_flt = contributor.map(str::trim).filter(|s| !s.is_empty());
        let mut items = Vec::new();
        let base = safe_vault_path(vault_dir, prefix)?;
        if base.exists() {
            for entry in WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
                    let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
                    let txt = fs::read_to_string(p).unwrap_or_default();
                    let (fm, _) = parse_frontmatter(&txt);
                    if let Some(cf) = contributor_flt {
                        if !fm.contributors.iter().any(|c| c == cf)
                            && !rel.starts_with(&format!("raw/{cf}/"))
                        {
                            continue;
                        }
                    }
                    items.push(PageListItem {
                        title: if fm.title.is_empty() {
                            rel.clone()
                        } else {
                            fm.title
                        },
                        path: rel,
                    });
                }
            }
        }
        items.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(items)
    }

    pub fn list_books(&self) -> Result<Vec<BookSummary>> {
        let books_dir = self.config.vault_dir.join("library").join("books");
        let mut books = Vec::new();
        if books_dir.exists() {
            for entry in fs::read_dir(&books_dir)? {
                let p = entry?.path();
                if p.is_dir() {
                    if let Some(b) = parse_book_catalog(&p.join("CATALOG.md"))? {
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

    pub async fn search(
        &self,
        query: &str,
        mode: &str,
        scope: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        search_library(
            &self.config.vault_dir,
            &self.db,
            self.ai.as_ref(),
            query,
            mode,
            scope,
            limit.clamp(1, 25),
        )
        .await
    }

    pub fn read_page(&self, rel_path: &str) -> Result<ReadPageResult> {
        let vault_dir = &self.config.vault_dir;
        let full = safe_vault_path(vault_dir, rel_path)?;
        if !full.is_file() {
            return Err(anyhow!("page '{rel_path}' not found"));
        }
        let content = fs::read_to_string(&full)?;
        let links = extract_wikilinks(&content);
        let graph = load_graph(vault_dir).unwrap_or(GraphData {
            generated_at: String::new(),
            nodes: Vec::new(),
        });
        let norm = normalize_rel_path(Path::new(rel_path));
        let backlinks = graph
            .nodes
            .into_iter()
            .find(|n| n.path == norm)
            .map(|n| n.backlinks)
            .unwrap_or_default();
        Ok(ReadPageResult {
            path: norm,
            links,
            backlinks,
            content,
        })
    }

    pub fn get_job(&self, job_id: &str) -> Result<JobRecord> {
        self.db
            .get_job(job_id)?
            .ok_or_else(|| anyhow!("job '{job_id}' not found"))
    }

    pub fn pulse(&self, topic: Option<&str>, days: i64, limit: usize) -> Result<PulseResult> {
        let topics = find_study_peers(&self.config.vault_dir, &self.db, topic, days)?;
        let jobs = self.db.list_recent_jobs(limit.clamp(1, 30))?;
        Ok(PulseResult { topics, jobs })
    }

    pub fn submit_markdown(
        &self,
        member: &MemberRecord,
        req: SubmitMarkdownRequest,
        enforce_rate_limit: bool,
    ) -> Result<SubmitMarkdownResult> {
        if enforce_rate_limit && !self.check_rate_limit(&member.id)? {
            bail!("hourly submission limit reached for @{}", member.id);
        }
        let title = req.title.trim();
        if title.is_empty() {
            bail!("title is required");
        }
        let bytes = req.content.len();
        if bytes > self.config.max_md_bytes {
            bail!(
                "markdown content exceeds {} bytes limit",
                self.config.max_md_bytes
            );
        }

        let kind = if req.kind.trim().is_empty() {
            "note".to_string()
        } else {
            req.kind.trim().to_string()
        };

        let now = Utc::now();
        let year = now.format("%Y").to_string();
        let date_str = now.format("%Y-%m-%d").to_string();
        let slug = slugify(title);
        let raw_rel = format!("raw/{}/{year}/{date_str}-{slug}.md", member.id);
        let raw_full = safe_vault_path(&self.config.vault_dir, &raw_rel)?;
        if let Some(parent) = raw_full.parent() {
            fs::create_dir_all(parent)?;
        }

        let fm = DocFrontmatter {
            title: title.to_string(),
            doc_type: format!("raw_{kind}"),
            summary: String::new(),
            tags: vec![kind.clone()],
            contributors: vec![member.id.clone()],
            updated: date_str,
        };
        let full_md = render_with_frontmatter(&fm, &req.content)?;
        fs::write(&raw_full, full_md)?;

        let job_id = format!("job-{}", now.format("%Y%m%d%H%M%S%3f"));
        let payload = SubmitMdPayload {
            raw_rel_path: raw_rel.clone(),
            title: title.to_string(),
            kind,
            library_citation: req.library_citation,
        };
        self.db.enqueue_job(
            &job_id,
            "ingest_md",
            &member.id,
            &serde_json::to_string(&payload)?,
        )?;
        self.librarian.wake();

        Ok(SubmitMarkdownResult {
            job_id,
            raw_path: raw_rel,
            member_id: member.id.clone(),
            bytes,
        })
    }

    pub async fn ingest_uploaded_pdf(
        &self,
        member: &MemberRecord,
        tmp_file: &Path,
        title: String,
        title_explicit: bool,
        kind_opt: Option<String>,
        high_quality: bool,
    ) -> Result<UploadPdfResult> {
        let now = Utc::now();
        let book_slug = slugify(&title);
        fs::create_dir_all(&self.config.pdf_dir)?;

        let pdf_file_name = format!("{book_slug}.pdf");
        let final_pdf = self.config.pdf_dir.join(&pdf_file_name);
        if fs::rename(tmp_file, &final_pdf).is_err() {
            fs::copy(tmp_file, &final_pdf)?;
            let _ = fs::remove_file(tmp_file);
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
        let is_short = inspection.page_count <= self.config.short_pdf_max_pages;
        let book_kind = if is_short {
            kind_opt.unwrap_or_else(|| "handout".to_string())
        } else {
            kind_opt.unwrap_or_else(|| "textbook".to_string())
        };

        write_book_catalog(
            &self.config.vault_dir,
            &book_slug,
            &display_title,
            &member.id,
            inspection.page_count,
            &book_kind,
            &inspection.chapters,
        )?;

        if is_short {
            let job_id = format!("job-{}", now.format("%Y%m%d%H%M%S%3f"));
            let payload = IngestPdfPayload {
                pdf_file_name,
                book_slug: book_slug.clone(),
                title: display_title.clone(),
                page_count: inspection.page_count,
                high_quality,
            };
            self.db.enqueue_job(
                &job_id,
                "ingest_pdf",
                &member.id,
                &serde_json::to_string(&payload)?,
            )?;
            self.librarian.wake();

            Ok(UploadPdfResult::ShortAutoIngest {
                job_id,
                book_slug,
                title: display_title,
                page_count: inspection.page_count,
                chapters: inspection.chapters.len(),
                member_id: member.id.clone(),
            })
        } else {
            let _ = git::ensure_repo(
                &self.config.vault_dir,
                &self.config.git_branch,
                self.config.git_remote.as_deref(),
            );
            let _ = rebuild_derived_files(&self.config.vault_dir, &self.db);
            let _ = index_single_markdown(
                &self.config.vault_dir,
                &self.db,
                self.ai.as_ref(),
                &format!("library/books/{book_slug}/CATALOG.md"),
            )
            .await;
            let commit_hash = git::commit_all(
                &self.config.vault_dir,
                &format!(
                    "librarian(catalog): @{} cataloged \"{}\" ({} pages)",
                    member.id, display_title, inspection.page_count
                ),
            )
            .ok()
            .flatten();
            let _ = git::push(
                &self.config.vault_dir,
                &self.config.git_branch,
                self.config.git_auto_push,
            );

            Ok(UploadPdfResult::LongOnDemand {
                book_slug,
                title: display_title,
                page_count: inspection.page_count,
                chapters: inspection.chapters.len(),
                commit_hash,
                member_id: member.id.clone(),
            })
        }
    }

    pub fn ingest_chapter(
        &self,
        member: &MemberRecord,
        book_slug: &str,
        chapter_num: u32,
        high_quality: bool,
    ) -> Result<IngestChapterResult> {
        let catalog_rel = format!("library/books/{book_slug}/CATALOG.md");
        let catalog_full = safe_vault_path(&self.config.vault_dir, &catalog_rel)?;
        if !catalog_full.exists() {
            bail!("book '{book_slug}' not found in library");
        }

        let job_id = format!("job-{}", Utc::now().format("%Y%m%d%H%M%S%3f"));
        let payload = IngestChapterPayload {
            book_slug: book_slug.to_string(),
            chapter_num,
            high_quality,
        };
        self.db.enqueue_job(
            &job_id,
            "ingest_chapter",
            &member.id,
            &serde_json::to_string(&payload)?,
        )?;
        self.librarian.wake();

        Ok(IngestChapterResult {
            job_id,
            book_slug: book_slug.to_string(),
            chapter_num,
        })
    }

    pub fn dashboard_overview(&self) -> Result<DashboardData> {
        load_or_build_dashboard(&self.config.vault_dir, &self.db)
    }

    pub async fn inspect_note(
        &self,
        path: Option<&str>,
        query: Option<&str>,
    ) -> Result<InspectPayload> {
        let path_opt = path.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let target_path = if let Some(p) = path_opt {
            p
        } else if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let mut hits = self.search(q, "hybrid", "wiki", 3).await?;
            if hits.is_empty() {
                hits = self.search(q, "hybrid", "all", 3).await?;
            }
            hits.into_iter()
                .next()
                .map(|h| h.path)
                .ok_or_else(|| anyhow!("no matching page found for query '{q}'"))?
        } else {
            bail!("'path' or 'query' is required for view='note'");
        };

        inspect_note_pair(&self.config.vault_dir, &self.db, &target_path)
    }

    pub fn pdf_view(
        &self,
        book_slug: Option<&str>,
        query: Option<&str>,
        page: Option<u32>,
        chapter_num: Option<u32>,
    ) -> Result<PdfViewPayload> {
        let books = self.list_books()?;
        let resolved_slug = if let Some(slug) = book_slug.map(str::trim).filter(|s| !s.is_empty()) {
            if books.iter().any(|b| b.id == slug) {
                slug.to_string()
            } else {
                let sl = slug.to_lowercase();
                books
                    .iter()
                    .find(|b| b.id.to_lowercase().contains(&sl) || b.title.to_lowercase().contains(&sl))
                    .map(|b| b.id.clone())
                    .unwrap_or_else(|| slug.to_string())
            }
        } else if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let ql = q.to_lowercase();
            books
                .iter()
                .find(|b| b.id.to_lowercase().contains(&ql) || b.title.to_lowercase().contains(&ql))
                .map(|b| b.id.clone())
                .ok_or_else(|| anyhow!("no book matching '{q}' found in library"))?
        } else {
            books
                .first()
                .map(|b| b.id.clone())
                .ok_or_else(|| anyhow!("library has no books yet"))?
        };

        build_pdf_view(&self.config.vault_dir, &self.db, &resolved_slug, page, chapter_num)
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
        tokio::task::spawn_blocking(move || pdf::slice_pdf_pages(&pdf_path, page, page))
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
        let (reverted_commit, revert_commit) =
            revert_commit_safe(&self.config, &self.db, self.ai.as_ref(), &member.id, target)
                .await?;
        Ok(RevertResult {
            reverted_commit,
            revert_commit,
        })
    }

    pub async fn admin_lint(&self, member: &MemberRecord, full_semantic: bool) -> Result<LintResult> {
        if member.role != "admin" {
            bail!("admin role required");
        }
        let (report_path, summary) = run_lint(
            &self.config.vault_dir,
            &self.db,
            self.ai.as_ref(),
            full_semantic,
        )
        .await?;
        Ok(LintResult {
            report_path,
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
