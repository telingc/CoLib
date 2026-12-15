use crate::core::config::AppConfig;
use crate::core::db::{Db, JobRecord};
use crate::core::gemini::{AiBackend, CompileInput, CompilePlan, DuplicatePair};
use crate::core::git;
use crate::core::pdf;
use crate::core::search::{find_recent_duplicate_candidates, index_single_markdown, reindex_vault, search_library};
use crate::core::vault::{
    add_bounty, append_log_entry, load_graph, normalize_rel_path,
    parse_frontmatter, parse_open_questions, rebuild_derived_files, render_with_frontmatter,
    safe_vault_path, slugify, solve_bounty, update_catalog_chapter_status, DocFrontmatter,
};
use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Notify;
use tracing::{error, info, warn};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitMdPayload {
    pub raw_rel_path: String,
    pub title: String,
    pub kind: String,
    pub library_citation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestPdfPayload {
    pub pdf_file_name: String,
    pub book_slug: String,
    pub title: String,
    pub page_count: u32,
    pub high_quality: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestChapterPayload {
    pub book_slug: String,
    pub chapter_num: u32,
    pub high_quality: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintPayload {
    pub full_semantic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobResultSummary {
    pub summary: String,
    pub affected_pages: Vec<String>,
    pub commit_hash: Option<String>,
}

#[derive(Clone)]
pub struct LibrarianHandle {
    pub notify: Arc<Notify>,
}

impl LibrarianHandle {
    pub fn wake(&self) {
        self.notify.notify_one();
    }
}

pub fn spawn_librarian_worker(
    config: Arc<AppConfig>,
    db: Db,
    ai: Arc<dyn AiBackend>,
) -> LibrarianHandle {
    let notify = Arc::new(Notify::new());
    let worker_notify = notify.clone();

    tokio::spawn(async move {
        info!("Colib single-writer Librarian worker started");
        match db.recover_stale_processing_jobs() {
            Ok(recovered) if recovered > 0 => {
                warn!(recovered, "recovered interrupted processing jobs back to queued");
            }
            Ok(_) => {}
            Err(e) => {
                warn!(error = %e, "failed to recover stale processing jobs");
            }
        }
        loop {
            match db.claim_next_job() {
                Ok(Some(job)) => {
                    info!(job_id = %job.id, kind = %job.kind, member = %job.member_id, "processing job");
                    match process_job(&config, &db, ai.as_ref(), &job).await {
                        Ok(res) => {
                            let res_json = serde_json::to_string(&res).unwrap_or_default();
                            if let Err(e) = db.complete_job(&job.id, &res_json, res.commit_hash.as_deref()) {
                                error!(job_id = %job.id, error = %e, "failed to record completed job");
                            }
                        }
                        Err(e) => {
                            error!(job_id = %job.id, error = %e, "job failed");
                            let _ = db.fail_job(&job.id, &e.to_string());
                        }
                    }
                    continue;
                }
                Ok(None) => {}
                Err(e) => {
                    warn!(error = %e, "error polling job queue");
                }
            }

            tokio::select! {
                _ = worker_notify.notified() => {}
                _ = tokio::time::sleep(std::time::Duration::from_secs(3)) => {}
            }
        }
    });

    LibrarianHandle { notify }
}

pub async fn process_job(
    config: &AppConfig,
    db: &Db,
    ai: &dyn AiBackend,
    job: &JobRecord,
) -> Result<JobResultSummary> {
    let vault_dir = &config.vault_dir;
    if let Err(e) = git::ensure_repo(vault_dir, &config.git_branch, config.git_remote.as_deref()) {
        warn!(error = %e, "git ensure_repo warning");
    }

    match job.kind.as_str() {
        "ingest_md" => {
            let payload: SubmitMdPayload = serde_json::from_str(&job.payload_json)?;
            let raw_full = safe_vault_path(vault_dir, &payload.raw_rel_path)?;
            let raw_text = fs::read_to_string(&raw_full)
                .with_context(|| format!("missing raw file {}", payload.raw_rel_path))?;
            let (_, body) = parse_frontmatter(&raw_text);

            let affected = compile_and_apply(
                vault_dir,
                db,
                ai,
                &job.id,
                &job.member_id,
                &payload.raw_rel_path,
                &payload.title,
                &payload.kind,
                body,
                payload.library_citation.as_deref(),
            )
            .await?;

            // Reindex raw + updated wiki pages
            let _ = index_single_markdown(vault_dir, db, ai, &payload.raw_rel_path).await;
            for p in &affected {
                if p.ends_with(".md") {
                    let _ = index_single_markdown(vault_dir, db, ai, p).await;
                }
            }
            rebuild_derived_files(vault_dir, db)?;
            let _ = index_single_markdown(vault_dir, db, ai, "INDEX.md").await;

            let msg = format!(
                "librarian(ingest): integrate @{} \"{}\" [{}]",
                job.member_id, payload.title, job.id
            );
            let commit_hash = git::commit_and_push(
                vault_dir,
                &config.git_branch,
                config.git_remote.as_deref(),
                config.git_auto_push,
                &msg,
            )?;

            Ok(JobResultSummary {
                summary: format!("已归档《{}》并更新 {} 个页面", payload.title, affected.len()),
                affected_pages: affected,
                commit_hash,
            })
        }
        "ingest_pdf" => {
            let payload: IngestPdfPayload = serde_json::from_str(&job.payload_json)?;
            let pdf_path = config.pdf_dir.join(&payload.pdf_file_name);
            if !pdf_path.exists() {
                bail!("PDF binary not found at {}", pdf_path.display());
            }

            let transcribed = transcribe_page_range(
                ai,
                &pdf_path,
                &payload.title,
                1,
                payload.page_count,
                payload.high_quality,
            )
            .await?;

            let chapter_rel = format!("library/books/{}/chapters/full.md", payload.book_slug);
            let chapter_full = safe_vault_path(vault_dir, &chapter_rel)?;
            if let Some(parent) = chapter_full.parent() {
                fs::create_dir_all(parent)?;
            }
            let fm = DocFrontmatter {
                title: payload.title.clone(),
                doc_type: "library".to_string(),
                summary: format!("全本高保真转写 ({} 页)", payload.page_count),
                tags: vec!["library".to_string(), "pdf".to_string()],
                contributors: vec![job.member_id.clone()],
                updated: Utc::now().format("%Y-%m-%d").to_string(),
            };
            fs::write(&chapter_full, render_with_frontmatter(&fm, &transcribed)?)?;

            let catalog_rel = format!("library/books/{}/CATALOG.md", payload.book_slug);
            let catalog_full = safe_vault_path(vault_dir, &catalog_rel)?;
            let _ = update_catalog_chapter_status(
                &catalog_full,
                1,
                "integrated",
                1,
                Some(&job.member_id),
            )?;

            let mut affected = compile_and_apply(
                vault_dir,
                db,
                ai,
                &job.id,
                &job.member_id,
                &chapter_rel,
                &payload.title,
                "handout",
                &transcribed,
                Some(&format!("《{}》全本", payload.title)),
            )
            .await?;
            affected.push(chapter_rel.clone());
            affected.push(catalog_rel.clone());

            for p in &affected {
                if p.ends_with(".md") {
                    let _ = index_single_markdown(vault_dir, db, ai, p).await;
                }
            }
            rebuild_derived_files(vault_dir, db)?;
            let _ = index_single_markdown(vault_dir, db, ai, "library/SHELF.md").await;

            let msg = format!(
                "librarian(pdf): transcribe @{} \"{}\" [{}]",
                job.member_id, payload.title, job.id
            );
            let commit_hash = git::commit_and_push(
                vault_dir,
                &config.git_branch,
                config.git_remote.as_deref(),
                config.git_auto_push,
                &msg,
            )?;

            Ok(JobResultSummary {
                summary: format!("短 PDF《{}》({} 页) 已高保真转写入库", payload.title, payload.page_count),
                affected_pages: affected,
                commit_hash,
            })
        }
        "ingest_chapter" => {
            let payload: IngestChapterPayload = serde_json::from_str(&job.payload_json)?;
            let catalog_rel = format!("library/books/{}/CATALOG.md", payload.book_slug);
            let catalog_full = safe_vault_path(vault_dir, &catalog_rel)?;
            let summary = crate::core::vault::parse_book_catalog(&catalog_full)?
                .with_context(|| format!("missing catalog for book '{}'", payload.book_slug))?;

            let book_pdf = config.pdf_dir.join(format!("{}.pdf", payload.book_slug));
            if !book_pdf.exists() {
                bail!("PDF binary missing at {}", book_pdf.display());
            }

            // Locate requested chapter row by parsing CATALOG.md directly
            let chapters = parse_all_chapters(&catalog_full)?;
            let target_ch = chapters
                .into_iter()
                .find(|c| c.num == payload.chapter_num)
                .with_context(|| {
                    format!(
                        "chapter {} not found in book '{}'",
                        payload.chapter_num, payload.book_slug
                    )
                })?;

            let transcribed = transcribe_page_range(
                ai,
                &book_pdf,
                &format!("{} - Ch.{} {}", summary.title, target_ch.num, target_ch.title),
                target_ch.start_page,
                target_ch.end_page,
                payload.high_quality,
            )
            .await?;

            let ch_slug = slugify(&target_ch.title);
            let ch_rel = format!(
                "library/books/{}/chapters/ch{:02}-{}.md",
                payload.book_slug, target_ch.num, ch_slug
            );
            let ch_full = safe_vault_path(vault_dir, &ch_rel)?;
            if let Some(parent) = ch_full.parent() {
                fs::create_dir_all(parent)?;
            }
            let fm = DocFrontmatter {
                title: format!("{} · Ch.{} {}", summary.title, target_ch.num, target_ch.title),
                doc_type: "library".to_string(),
                summary: format!("pp. {}-{}", target_ch.start_page, target_ch.end_page),
                tags: vec!["library".to_string(), "chapter".to_string()],
                contributors: vec![job.member_id.clone()],
                updated: Utc::now().format("%Y-%m-%d").to_string(),
            };
            fs::write(&ch_full, render_with_frontmatter(&fm, &transcribed)?)?;

            let cite = format!(
                "《{}》Ch.{}, pp.{}-{}",
                summary.title, target_ch.num, target_ch.start_page, target_ch.end_page
            );
            let mut affected = compile_and_apply(
                vault_dir,
                db,
                ai,
                &job.id,
                &job.member_id,
                &ch_rel,
                &format!("{} ({})", target_ch.title, summary.title),
                "chapter",
                &transcribed,
                Some(&cite),
            )
            .await?;

            let _ = update_catalog_chapter_status(
                &catalog_full,
                target_ch.num,
                "integrated",
                affected.len().max(1) as u32,
                Some(&job.member_id),
            )?;
            affected.push(ch_rel.clone());
            affected.push(catalog_rel.clone());

            for p in &affected {
                if p.ends_with(".md") {
                    let _ = index_single_markdown(vault_dir, db, ai, p).await;
                }
            }
            rebuild_derived_files(vault_dir, db)?;
            let _ = index_single_markdown(vault_dir, db, ai, "library/SHELF.md").await;

            let msg = format!(
                "librarian(chapter): @{} ingested {} Ch.{} [{}]",
                job.member_id, payload.book_slug, target_ch.num, job.id
            );
            let commit_hash = git::commit_and_push(
                vault_dir,
                &config.git_branch,
                config.git_remote.as_deref(),
                config.git_auto_push,
                &msg,
            )?;

            Ok(JobResultSummary {
                summary: format!(
                    "已精读《{}》第 {} 章（pp.{}-{}）并整合入库",
                    summary.title, target_ch.num, target_ch.start_page, target_ch.end_page
                ),
                affected_pages: affected,
                commit_hash,
            })
        }
        "lint" => {
            let payload: LintPayload = serde_json::from_str(&job.payload_json)
                .unwrap_or(LintPayload { full_semantic: false });
            let (report_rel, summary) = run_lint(vault_dir, db, ai, payload.full_semantic).await?;
            let msg = format!("librarian(lint): health patrol [{}]", job.id);
            let commit_hash = git::commit_and_push(
                vault_dir,
                &config.git_branch,
                config.git_remote.as_deref(),
                config.git_auto_push,
                &msg,
            )?;
            Ok(JobResultSummary {
                summary,
                affected_pages: vec![report_rel],
                commit_hash,
            })
        }
        other => bail!("unknown job kind '{other}'"),
    }
}

async fn transcribe_page_range(
    ai: &dyn AiBackend,
    pdf_path: &Path,
    title: &str,
    start_page: u32,
    end_page: u32,
    high_quality: bool,
) -> Result<String> {
    let batch_size = 8u32;
    let mut parts = Vec::new();
    let mut cur = start_page;
    while cur <= end_page {
        let batch_end = (cur + batch_size - 1).min(end_page);
        let sliced = pdf::slice_pdf_pages(pdf_path, cur, batch_end)?;
        let md = ai
            .transcribe_pdf_batch(&sliced, title, cur, batch_end, high_quality)
            .await?;
        parts.push(md);
        cur = batch_end + 1;
    }
    Ok(parts.join("\n\n"))
}

#[allow(clippy::too_many_arguments)]
async fn compile_and_apply(
    vault_dir: &Path,
    db: &Db,
    ai: &dyn AiBackend,
    job_id: &str,
    member_id: &str,
    source_rel_path: &str,
    source_title: &str,
    source_kind: &str,
    source_text: &str,
    library_citation: Option<&str>,
) -> Result<Vec<String>> {
    let schema_md = fs::read_to_string(vault_dir.join("SCHEMA.md")).unwrap_or_default();
    let index_md = fs::read_to_string(vault_dir.join("INDEX.md")).unwrap_or_default();
    let open_questions_md =
        fs::read_to_string(vault_dir.join("wiki").join("OPEN_QUESTIONS.md")).unwrap_or_default();

    let hits = search_library(vault_dir, db, ai, source_title, "hybrid", "wiki", 8)
        .await
        .unwrap_or_default();
    let mut related_pages = Vec::new();
    for h in hits {
        if let Ok(p) = safe_vault_path(vault_dir, &h.path) {
            if let Ok(content) = fs::read_to_string(p) {
                related_pages.push((h.path, crate::core::search::truncate_chars(&content, 2400)));
            }
        }
    }

    let input = CompileInput {
        schema_md,
        index_md,
        open_questions_md,
        member_id: member_id.to_string(),
        source_rel_path: source_rel_path.to_string(),
        source_title: source_title.to_string(),
        source_kind: source_kind.to_string(),
        source_text: source_text.to_string(),
        library_citation: library_citation.map(str::to_string),
        related_pages,
    };

    let plan: CompilePlan = ai.compile_wiki(&input).await?;
    let mut affected = Vec::new();
    let today = Utc::now().format("%Y-%m-%d").to_string();

    // 1. Write 1:1 source guide under wiki/sources/
    let source_stem = Path::new(source_rel_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| slugify(source_title));
    let source_guide_rel = format!("wiki/sources/{source_stem}.md");
    let source_guide_full = safe_vault_path(vault_dir, &source_guide_rel)?;
    if let Some(parent) = source_guide_full.parent() {
        fs::create_dir_all(parent)?;
    }
    let source_fm = DocFrontmatter {
        title: format!("导读：{source_title}"),
        doc_type: "source".to_string(),
        summary: plan.source_summary.clone(),
        tags: plan.source_tags.clone(),
        contributors: vec![member_id.to_string()],
        updated: today.clone(),
    };
    let source_guide_body = format!(
        "# 导读：{source_title}\n\n- 原始资料：`{source_rel_path}`\n- 提交成员：@{member_id}\n- 摘要：{}\n",
        plan.source_summary
    );
    fs::write(
        &source_guide_full,
        render_with_frontmatter(&source_fm, &source_guide_body)?,
    )?;
    affected.push(source_guide_rel);

    // 2. Apply concept/topic updates with strict path & shrink guardrails
    for upd in &plan.concept_updates {
        let clean_rel = upd.path.trim().trim_start_matches('/');
        if !clean_rel.starts_with("wiki/concepts/") && !clean_rel.starts_with("wiki/topics/") {
            warn!(path = %clean_rel, "blocked out-of-scope wiki write");
            continue;
        }
        let target_full = safe_vault_path(vault_dir, clean_rel)?;
        if let Some(parent) = target_full.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut contributors = vec![member_id.to_string()];
        if target_full.exists() {
            let old_text = fs::read_to_string(&target_full).unwrap_or_default();
            let (old_fm, old_body) = parse_frontmatter(&old_text);
            for c in old_fm.contributors {
                if !contributors.contains(&c) {
                    contributors.push(c);
                }
            }
            // Shrink guardrail: reject destructive overwrite (>45% shrink on non-trivial pages)
            if old_body.chars().count() > 300
                && upd.markdown_body.chars().count() * 100 < old_body.chars().count() * 55
            {
                warn!(path = %clean_rel, "shrink guardrail prevented overwriting concept page");
                continue;
            }
        }

        let fm = DocFrontmatter {
            title: upd.title.clone(),
            doc_type: if clean_rel.starts_with("wiki/topics/") {
                "topic".to_string()
            } else {
                "concept".to_string()
            },
            summary: upd.summary.clone(),
            tags: upd.tags.clone(),
            contributors,
            updated: today.clone(),
        };
        fs::write(&target_full, render_with_frontmatter(&fm, &upd.markdown_body)?)?;
        affected.push(clean_rel.to_string());
    }

    // 3. Open or resolve bounties
    if let Some(ref b_title) = plan.new_bounty_title {
        let cite = plan
            .new_bounty_citation
            .as_deref()
            .unwrap_or("待补充出处");
        let created = add_bounty(vault_dir, member_id, b_title, cite)?;
        info!(bounty_id = %created.id, "added bounty to OPEN_QUESTIONS.md");
        affected.push("wiki/OPEN_QUESTIONS.md".to_string());
    }
    if let Some(ref solved_id) = plan.resolves_bounty_id {
        if solve_bounty(vault_dir, solved_id, member_id)? {
            info!(bounty_id = %solved_id, solver = %member_id, "marked bounty solved");
            if !affected.iter().any(|x| x == "wiki/OPEN_QUESTIONS.md") {
                affected.push("wiki/OPEN_QUESTIONS.md".to_string());
            }
        }
    }

    // 4. Append LOG.md
    let ts = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    append_log_entry(vault_dir, &ts, member_id, job_id, &plan.log_summary)?;

    Ok(affected)
}

pub async fn run_lint(
    vault_dir: &Path,
    db: &Db,
    ai: &dyn AiBackend,
    full_semantic: bool,
) -> Result<(String, String)> {
    rebuild_derived_files(vault_dir, db)?;
    let graph = load_graph(vault_dir)?;

    let mut known_targets: HashSet<String> = HashSet::new();
    for n in &graph.nodes {
        known_targets.insert(n.path.to_lowercase());
        known_targets.insert(n.slug.to_lowercase());
        known_targets.insert(n.title.to_lowercase());
    }
    known_targets.insert("index.md".to_string());
    known_targets.insert("log.md".to_string());
    known_targets.insert("schema.md".to_string());

    let mut broken_links = Vec::new();
    let mut orphan_pages = Vec::new();

    for n in &graph.nodes {
        if n.doc_type == "concept" && n.backlinks.is_empty() {
            orphan_pages.push(n.path.clone());
        }
        for l in &n.links {
            let key = l.to_lowercase();
            let tail = key.rsplit('/').next().unwrap_or(&key);
            if !known_targets.contains(&key) && !known_targets.contains(tail) && !key.starts_with("wiki/sources/") {
                broken_links.push(format!("- `{}` 中的 `[[{}]]`", n.path, l));
            }
        }
    }

    // Check raw files vs wiki/sources coverage
    let mut missing_frontmatter = Vec::new();
    for entry in WalkDir::new(vault_dir.join("wiki"))
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let p = entry.path();
        if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
            let rel = normalize_rel_path(p.strip_prefix(vault_dir).unwrap_or(p));
            if rel == "wiki/OPEN_QUESTIONS.md" || rel.starts_with("wiki/maintenance/") {
                continue;
            }
            let txt = fs::read_to_string(p).unwrap_or_default();
            let (fm, _) = parse_frontmatter(&txt);
            if fm.title.trim().is_empty() {
                missing_frontmatter.push(rel);
            }
        }
    }

    let semantic_notes = if full_semantic {
        let pairs: Vec<DuplicatePair> = find_recent_duplicate_candidates(db, 0.88)?
            .into_iter()
            .map(|(path_a, path_b, similarity)| DuplicatePair {
                path_a,
                path_b,
                similarity,
            })
            .collect();
        ai.semantic_lint(&pairs).await.unwrap_or_else(|e| format!("语义巡检跳过：{e}"))
    } else {
        "本次仅运行静态巡检（0 Token）。".to_string()
    };

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let report_rel = format!("wiki/maintenance/lint-{today}.md");
    let report_full = safe_vault_path(vault_dir, &report_rel)?;
    if let Some(parent) = report_full.parent() {
        fs::create_dir_all(parent)?;
    }

    let report_md = format!(
        "---\ntitle: \"巡检报告 {today}\"\ntype: maintenance\nupdated: \"{today}\"\n---\n\n# 知识库巡检报告 ({today})\n\n\
         - 断链数量：{}\n- 孤立概念页：{}\n- 缺 frontmatter 页面：{}\n\n\
         ## 断链详情\n{}\n\n\
         ## 孤立概念页\n{}\n\n\
         ## 语义巡检\n{}\n",
        broken_links.len(),
        orphan_pages.len(),
        missing_frontmatter.len(),
        if broken_links.is_empty() {
            "_无断链_".to_string()
        } else {
            broken_links.join("\n")
        },
        if orphan_pages.is_empty() {
            "_无孤立概念页_".to_string()
        } else {
            orphan_pages.iter().map(|p| format!("- `{p}`")).collect::<Vec<_>>().join("\n")
        },
        semantic_notes
    );
    fs::write(&report_full, report_md)?;
    let _ = index_single_markdown(vault_dir, db, ai, &report_rel).await;
    let _ = parse_open_questions(vault_dir);

    let summary = format!(
        "巡检完成：{} 条断链、{} 个孤立概念页（详见 {report_rel}）",
        broken_links.len(),
        orphan_pages.len()
    );
    Ok((report_rel, summary))
}

pub async fn revert_commit_safe(
    config: &AppConfig,
    db: &Db,
    ai: &dyn AiBackend,
    actor_id: &str,
    target: &str,
) -> Result<(String, String)> {
    let vault_dir = &config.vault_dir;
    git::ensure_repo(vault_dir, &config.git_branch, config.git_remote.as_deref())?;

    // Accept either a job_id (e.g. job-...) or a git commit hash
    let (resolved_hash, matched_job_id) = if let Some(job) = db.get_job(target)? {
        let hash = job
            .commit_hash
            .clone()
            .with_context(|| format!("job '{}' has no commit_hash to revert", target))?;
        (hash, Some(job.id))
    } else {
        let maybe_job = db.find_job_by_commit(target)?;
        (target.to_string(), maybe_job.map(|j| j.id))
    };

    let revert_hash = git::revert_commit(vault_dir, &resolved_hash)?;
    if let Some(jid) = matched_job_id {
        db.mark_job_reverted(&jid)?;
    }

    let ts = Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let _ = append_log_entry(
        vault_dir,
        &ts,
        actor_id,
        &format!("revert-{resolved_hash}"),
        &format!("一键回滚提交 `{resolved_hash}` -> `{revert_hash}`"),
    );

    rebuild_derived_files(vault_dir, db)?;
    let _ = reindex_vault(vault_dir, db, ai, true).await?;
    let _ = git::commit_and_push(
        vault_dir,
        &config.git_branch,
        config.git_remote.as_deref(),
        config.git_auto_push,
        &format!("librarian(revert): rebuild derived indexes after reverting {resolved_hash}"),
    )?;

    Ok((resolved_hash, revert_hash))
}

fn parse_all_chapters(catalog_path: &Path) -> Result<Vec<crate::core::vault::CatalogChapter>> {
    let text = fs::read_to_string(catalog_path)?;
    let row_re = regex::Regex::new(
        r"^\|\s*(\d+)\s*\|\s*([^|]+?)\s*\|\s*pp\.\s*(\d+)-(\d+)\s*\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|$",
    )
    .unwrap();
    let mut chapters = Vec::new();
    for line in text.lines() {
        if let Some(cap) = row_re.captures(line.trim()) {
            chapters.push(crate::core::vault::CatalogChapter {
                num: cap[1].parse().unwrap_or(1),
                title: cap[2].trim().to_string(),
                start_page: cap[3].parse().unwrap_or(1),
                end_page: cap[4].parse().unwrap_or(1),
                status: cap[5].trim().to_string(),
                concepts_count: cap[6].parse().unwrap_or(0),
            });
        }
    }
    Ok(chapters)
}
