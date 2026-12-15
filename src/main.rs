use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use colib::adapters::client_pack::{export_client_pack_with_options, LocalStdioSpec};
use colib::adapters::http::build_router;
use colib::adapters::mcp_stdio::run_stdio;
use colib::adapters::ui::{render_github_pages_html, render_github_pages_template};
use colib::core::auth::{authenticate_bearer, create_or_rotate_member};
use colib::core::config::AppConfig;
use colib::core::db::Db;
use colib::core::gemini::{AiBackend, GeminiClient, MockAiClient};
use colib::core::git;
use colib::core::librarian::{revert_commit_safe, run_lint, spawn_librarian_worker};
use colib::core::search::reindex_vault;
use colib::core::service::CoreService;
use colib::core::vault::{init_vault, rebuild_derived_files};
use colib::prompts::PromptStore;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "colib", version, about = "CoLib · Collaborative Librarian Knowledge Base")]
struct Cli {
    /// Override COLIB_DATA_DIR (updates vault, pdfs, db, and prompts paths together)
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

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
    /// Run CoLib as a local Stdio MCP server (for Antigravity Plugin lifecycle management)
    McpStdio {
        #[arg(long)]
        member: Option<String>,
        #[arg(long)]
        token: Option<String>,
        #[arg(long)]
        mock_ai: bool,
        #[arg(long)]
        http_port: Option<u16>,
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
    /// Generate sanitized shadcn/ui static site for GitHub Pages
    BuildPages {
        #[arg(long, default_value = "./dist")]
        out: PathBuf,
        #[arg(long)]
        template_only: bool,
    },
    /// Export zero-config onboarding pack (Antigravity Plugin, Codex, SKILL.md, drag-drop .cmd)
    ExportClient {
        #[arg(long)]
        member: String,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        token: Option<String>,
        #[arg(long)]
        local_stdio: bool,
        #[arg(long)]
        http_port: Option<u16>,
        #[arg(long)]
        mock_ai: bool,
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

fn build_ai_backend(
    config: &AppConfig,
    db: Db,
    prompts: Arc<PromptStore>,
    force_mock: bool,
) -> Result<Arc<dyn AiBackend>> {
    if force_mock || config.mock_ai || config.gemini_api_key.is_none() {
        if !force_mock && !config.mock_ai && config.gemini_api_key.is_none() {
            tracing::warn!("GEMINI_API_KEY not set; falling back to MockAiClient");
        }
        Ok(Arc::new(MockAiClient::new(config.embed_dim)))
    } else {
        Ok(Arc::new(GeminiClient::new(config, db, prompts)?))
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // Diagnostics strictly target stderr so `mcp-stdio` keeps stdout pure JSON-RPC.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("colib=info")),
        )
        .init();

    let cli = Cli::parse();
    let mut config = AppConfig::from_env()?;
    if let Some(d) = cli.data_dir {
        config.with_data_dir(d);
    }
    let prompts = Arc::new(PromptStore::new(Some(config.prompts_dir.clone())));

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
            let ai = build_ai_backend(&config, db.clone(), prompts.clone(), mock_ai)?;
            let config = Arc::new(config);
            let librarian = spawn_librarian_worker(config.clone(), db.clone(), ai.clone());
            let service = CoreService::new(config.clone(), db, ai, librarian, prompts);

            let app = build_router(service.clone());

            let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
            let listener = tokio::net::TcpListener::bind(addr).await?;
            tracing::info!("CoLib listening on http://{addr}");
            println!("CoLib server listening on http://{addr}");
            println!("  MCP endpoint    : http://{addr}/mcp");
            println!("  Upload endpoint : http://{addr}/api/upload");

            service.spawn_background_sync();

            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Commands::McpStdio {
            member,
            token,
            mock_ai,
            http_port,
        } => {
            if mock_ai {
                config.mock_ai = true;
            }
            init_vault(&config.vault_dir)?;
            fs::create_dir_all(&config.pdf_dir)?;

            let db = Db::open(&config.db_path)?;
            let member_rec = if let Some(tok) = token {
                let header = format!("Bearer {tok}");
                match authenticate_bearer(&db, Some(&header))? {
                    Some(m) => m,
                    None => bail!("invalid or revoked CoLib bearer token"),
                }
            } else if let Some(member_id) = member {
                match db.get_member(&member_id)? {
                    Some(m) if !m.revoked => m,
                    Some(_) => bail!("member '{member_id}' is revoked"),
                    None => bail!("member '{member_id}' not found; run `colib member add {member_id}` first"),
                }
            } else {
                bail!("--member <id> or --token <bearer> is required for mcp-stdio");
            };

            let ai = build_ai_backend(&config, db.clone(), prompts.clone(), mock_ai)?;
            let config = Arc::new(config);
            let librarian = spawn_librarian_worker(config.clone(), db.clone(), ai.clone());
            let service = CoreService::new(config, db, ai, librarian, prompts);

            service.spawn_background_sync();

            if let Some(port) = http_port {
                let bind_addr: SocketAddr = format!("127.0.0.1:{port}").parse()?;
                match tokio::net::TcpListener::bind(bind_addr).await {
                    Ok(listener) => {
                        let http_router = build_router(service.clone());
                        tracing::info!(%bind_addr, "CoLib stdio also serving local HTTP upload/MCP");
                        tokio::spawn(async move {
                            if let Err(e) = axum::serve(listener, http_router).await {
                                tracing::warn!(error = %e, "optional local HTTP listener stopped");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!(%bind_addr, error = %e, "optional local HTTP port busy; continuing in stdio-only mode");
                    }
                }
            }

            run_stdio(service, member_rec).await?;
        }
        Commands::Reindex { full, mock_ai } => {
            let db = Db::open(&config.db_path)?;
            let ai = build_ai_backend(&config, db.clone(), prompts, mock_ai)?;
            let count = reindex_vault(&config.vault_dir, &db, ai.as_ref(), full).await?;
            rebuild_derived_files(&config.vault_dir, &db)?;
            println!("Reindexed {count} Markdown documents.");
        }
        Commands::Lint { full, mock_ai } => {
            let db = Db::open(&config.db_path)?;
            let ai = build_ai_backend(&config, db.clone(), prompts, mock_ai)?;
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
            let ai = build_ai_backend(&config, db.clone(), prompts, mock_ai)?;
            let (reverted, new_hash) =
                revert_commit_safe(&config, &db, ai.as_ref(), &actor, &target).await?;
            println!("Reverted {reverted} -> {new_hash}");
        }
        Commands::BuildPages { out, template_only } => {
            fs::create_dir_all(&out)?;
            if template_only {
                fs::write(out.join("pages-template.html"), render_github_pages_template())?;
                println!(
                    "Wrote pages-template.html for GitHub Pages workflow in {}",
                    out.display()
                );
            } else {
                let db = Db::open(&config.db_path)?;
                let dash = rebuild_derived_files(&config.vault_dir, &db)?;
                let json_str = serde_json::to_string(&dash)?;
                let html = render_github_pages_html(&json_str);
                fs::write(out.join("index.html"), html)?;
                fs::write(
                    out.join("dashboard-data.json"),
                    serde_json::to_string_pretty(&dash)?,
                )?;
                println!(
                    "Built sanitized shadcn/ui GitHub Pages site in {}",
                    out.display()
                );
            }
        }
        Commands::ExportClient {
            member,
            url,
            out,
            token,
            local_stdio,
            http_port,
            mock_ai,
        } => {
            let db = Db::open(&config.db_path)?;
            if db.get_member(&member)?.is_none() {
                bail!("member '{member}' does not exist; run `colib member add {member}` first");
            }
            let target_url = url.unwrap_or_else(|| config.public_url.clone());
            let tok = token.unwrap_or_else(|| {
                format!("<PASTE_{}_BEARER_TOKEN_HERE>", member.to_ascii_uppercase())
            });
            let local_spec = if local_stdio {
                Some(LocalStdioSpec {
                    binary_path: std::env::current_exe()?,
                    data_dir: config.data_dir.clone(),
                    mock_ai: mock_ai || config.mock_ai || config.gemini_api_key.is_none(),
                    http_port,
                })
            } else {
                None
            };
            export_client_pack_with_options(
                &out,
                &target_url,
                &member,
                &tok,
                &prompts,
                local_spec.as_ref(),
            )?;
            println!("Exported onboarding pack & Antigravity plugin for @{member} to {}", out.display());
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
