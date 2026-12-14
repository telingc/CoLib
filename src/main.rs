use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use colib::auth::create_or_rotate_member;
use colib::client_pack::export_client_pack;
use colib::config::AppConfig;
use colib::db::Db;
use colib::gemini::{AiBackend, GeminiClient, MockAiClient};
use colib::git;
use colib::librarian::{revert_commit_safe, run_lint, spawn_librarian_worker};
use colib::polaris::render_github_pages_html;
use colib::search::reindex_vault;
use colib::server::{build_router, AppState};
use colib::vault::{init_vault, rebuild_derived_files};
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "colib", version, about = "CoLib · Collaborative Librarian Knowledge Base")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Initialize vault directory structure and Git repository
    InitVault {
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Manage group members and Bearer tokens
    Member {
        #[command(subcommand)]
        action: MemberAction,
    },
    /// Start the HTTP + Remote MCP + Streaming Upload server
    Serve {
        #[arg(long)]
        port: Option<u16>,
        #[arg(long)]
        mock_ai: bool,
    },
    /// Rebuild SQLite FTS5 & vector index from vault Markdown files
    Reindex {
        #[arg(long)]
        full: bool,
        #[arg(long)]
        mock_ai: bool,
    },
    /// Run health patrol (broken links, orphans, optional semantic duplicate check)
    Lint {
        #[arg(long)]
        full: bool,
        #[arg(long)]
        mock_ai: bool,
    },
    /// Safely revert a Librarian commit or job_id and rebuild derived indexes
    Revert {
        target: String,
        #[arg(long, default_value = "admin")]
        actor: String,
        #[arg(long)]
        mock_ai: bool,
    },
    /// Generate sanitized Shopify Polaris static site for GitHub Pages
    BuildPages {
        #[arg(long, default_value = "./dist")]
        out: PathBuf,
    },
    /// Export zero-config onboarding pack (Antigravity, Codex, SKILL.md, drag-drop .cmd)
    ExportClient {
        #[arg(long)]
        member: String,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        token: Option<String>,
    },
}

#[derive(Subcommand)]
enum MemberAction {
    /// Create a member (or rotate token) and print the raw token once
    Add {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        color: Option<String>,
        #[arg(long)]
        admin: bool,
    },
    /// List registered members
    List,
    /// Revoke a member's token
    Revoke { id: String },
}

fn build_ai_backend(config: &AppConfig, db: Db, force_mock: bool) -> Result<Arc<dyn AiBackend>> {
    if force_mock || config.mock_ai || config.gemini_api_key.is_none() {
        if !force_mock && !config.mock_ai && config.gemini_api_key.is_none() {
            tracing::warn!("GEMINI_API_KEY not set; falling back to MockAiClient");
        }
        Ok(Arc::new(MockAiClient::new(config.embed_dim)))
    } else {
        Ok(Arc::new(GeminiClient::new(config, db)?))
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("colib=info")),
        )
        .init();

    let cli = Cli::parse();
    let mut config = AppConfig::from_env()?;

    match cli.command {
        Commands::InitVault { path } => {
            let target = path.unwrap_or_else(|| config.vault_dir.clone());
            init_vault(&target)?;
            git::ensure_repo(&target, &config.git_branch, config.git_remote.as_deref())?;
            let db = Db::open(&config.db_path)?;
            rebuild_derived_files(&target, &db)?;
            let _ = git::commit_all(&target, "chore: initialize colib-vault");
            println!("Initialized CoLib vault at {}", target.display());
        }
        Commands::Member { action } => {
            let db = Db::open(&config.db_path)?;
            match action {
                MemberAction::Add {
                    id,
                    name,
                    color,
                    admin,
                } => {
                    let display = name.unwrap_or_else(|| id.clone());
                    let (rec, token) =
                        create_or_rotate_member(&db, &id, &display, admin, color.as_deref())?;
                    if config.vault_dir.exists() {
                        let _ = rebuild_derived_files(&config.vault_dir, &db);
                    }
                    println!("Member saved:");
                    println!("  id           : {}", rec.id);
                    println!("  display_name : {}", rec.display_name);
                    println!("  role         : {}", rec.role);
                    println!("  colors       : light={} dark={}", rec.light_color, rec.dark_color);
                    println!("  bearer_token : {}  (shown ONCE — save it now)", token);
                }
                MemberAction::List => {
                    let members = db.list_members()?;
                    if members.is_empty() {
                        println!("No members registered yet.");
                    } else {
                        for m in members {
                            println!(
                                "{} | {} | role={} | color={} | revoked={}",
                                m.id, m.display_name, m.role, m.light_color, m.revoked
                            );
                        }
                    }
                }
                MemberAction::Revoke { id } => {
                    if db.revoke_member(&id)? {
                        if config.vault_dir.exists() {
                            let _ = rebuild_derived_files(&config.vault_dir, &db);
                        }
                        println!("Revoked token for member '{id}'.");
                    } else {
                        bail!("member '{id}' not found");
                    }
                }
            }
        }
        Commands::Serve { port, mock_ai } => {
            if let Some(p) = port {
                config.port = p;
            }
            if mock_ai {
                config.mock_ai = true;
            }
            init_vault(&config.vault_dir)?;
            fs::create_dir_all(&config.pdf_dir)?;

            let db = Db::open(&config.db_path)?;
            let ai = build_ai_backend(&config, db.clone(), mock_ai)?;
            let config = Arc::new(config);
            let librarian = spawn_librarian_worker(config.clone(), db.clone(), ai.clone());

            let app = build_router(AppState {
                config: config.clone(),
                db: db.clone(),
                ai: ai.clone(),
                librarian,
            });

            let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            tracing::info!("CoLib listening on http://{addr}");
            println!("CoLib server listening on http://{addr}");
            println!("  MCP endpoint    : http://{addr}/mcp");
            println!("  Upload endpoint : http://{addr}/api/upload");

            // Background startup sync so port is ready immediately (<50ms)
            let bg_cfg = config.clone();
            let bg_db = db.clone();
            let bg_ai = ai.clone();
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

            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Commands::Reindex { full, mock_ai } => {
            let db = Db::open(&config.db_path)?;
            let ai = build_ai_backend(&config, db.clone(), mock_ai)?;
            let count = reindex_vault(&config.vault_dir, &db, ai.as_ref(), full).await?;
            rebuild_derived_files(&config.vault_dir, &db)?;
            println!("Reindexed {count} Markdown documents.");
        }
        Commands::Lint { full, mock_ai } => {
            let db = Db::open(&config.db_path)?;
            let ai = build_ai_backend(&config, db.clone(), mock_ai)?;
            let (report_rel, summary) =
                run_lint(&config.vault_dir, &db, ai.as_ref(), full).await?;
            println!("{summary}");
            println!("Report: {report_rel}");
        }
        Commands::Revert {
            target,
            actor,
            mock_ai,
        } => {
            let db = Db::open(&config.db_path)?;
            let ai = build_ai_backend(&config, db.clone(), mock_ai)?;
            let (reverted, new_hash) =
                revert_commit_safe(&config, &db, ai.as_ref(), &actor, &target).await?;
            println!("Reverted {reverted} -> {new_hash}");
        }
        Commands::BuildPages { out } => {
            let db = Db::open(&config.db_path)?;
            let dash = rebuild_derived_files(&config.vault_dir, &db)?;
            let json_str = serde_json::to_string(&dash)?;
            let html = render_github_pages_html(&json_str);
            fs::create_dir_all(&out)?;
            fs::write(out.join("index.html"), html)?;
            fs::write(out.join("dashboard-data.json"), serde_json::to_string_pretty(&dash)?)?;
            println!("Built sanitized Shopify Polaris GitHub Pages site in {}", out.display());
        }
        Commands::ExportClient {
            member,
            url,
            out,
            token,
        } => {
            let db = Db::open(&config.db_path)?;
            if db.get_member(&member)?.is_none() {
                bail!("member '{member}' does not exist; run `colib member add {member}` first");
            }
            let target_url = url.unwrap_or_else(|| config.public_url.clone());
            let tok = token.unwrap_or_else(|| format!("<PASTE_{}_BEARER_TOKEN_HERE>", member.to_ascii_uppercase()));
            export_client_pack(&out, &target_url, &member, &tok)?;
            println!("Exported onboarding pack for @{member} to {}", out.display());
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
