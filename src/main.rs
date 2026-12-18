use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use colib::adapters::client_pack::{export_client_pack_with_options, LocalStdioSpec};
use colib::adapters::http::build_router;
use colib::adapters::mcp_stdio::run_stdio;
use colib::adapters::ui::{render_github_pages_html, render_github_pages_template};
use colib::core::auth::{authenticate_bearer, create_member};
use colib::core::config::AppConfig;
use colib::core::db::{Db, MemberRecord};
use colib::core::git;
use colib::core::service::CoreService;
use colib::core::vault::{init_vault, migrate_flat_wiki, rebuild_derived_files, rebuild_vault};
use colib::prompts::PromptStore;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "colib",
    version,
    about = "CoLib · Zero-cloud-AI Markdown + Git Collaborative Knowledge Engine"
)]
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
    /// Migrate legacy wiki/concepts|topics|sources into flat 5-field YAML wiki/<slug>.md
    MigrateFlatWiki,
    /// Manage group members and Bearer tokens
    Member {
        #[command(subcommand)]
        action: MemberAction,
    },
    /// Start the HTTP + Remote MCP + Streaming Upload server
    Serve {
        #[arg(long)]
        port: Option<u16>,
    },
    /// Run CoLib as a local Stdio MCP server (for Antigravity Plugin lifecycle management)
    McpStdio {
        #[arg(long)]
        member: Option<String>,
        #[arg(long)]
        token: Option<String>,
        #[arg(long)]
        http_port: Option<u16>,
    },
    /// Rebuild SQLite pure-logic wiki graph & FTS5 index from vault/wiki/*.md
    Reindex {
        #[arg(long)]
        full: bool,
    },
    /// Run pure-logic health patrol (gaps, orphans, missing tags, broken sources)
    Lint,
    /// Safely revert a commit or receipt id and rebuild derived indexes
    Revert {
        target: String,
        #[arg(long, default_value = "admin")]
        actor: String,
    },
    /// Generate sanitized shadcn/ui static site for GitHub Pages
    BuildPages {
        #[arg(long, default_value = "./dist")]
        out: PathBuf,
        #[arg(long)]
        template_only: bool,
    },
    /// Export one token-free installer ZIP for all members, without opening the database
    ExportKit {
        #[arg(long)]
        url: Option<String>,
        #[arg(long, default_value = "out/CoLib.zip")]
        out: PathBuf,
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
    },
}

#[derive(Subcommand)]
enum MemberAction {
    /// Print a private 24-hour link for a new ordinary member. Reissuing invalidates the old link.
    Invite {
        id: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Reconnect an ordinary member. The current credential survives until activation.
    Reinvite {
        id: String,
        #[arg(long)]
        restore: bool,
    },
    /// Explicitly replace an existing credential, reactivating a revoked account
    Rotate { id: String },
    /// Create a new member and print the raw token once (manual setup)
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

fn cli_admin_actor(id: &str) -> MemberRecord {
    MemberRecord {
        id: id.to_string(),
        display_name: id.to_string(),
        role: "admin".to_string(),
        light_color: "#16a34a".to_string(),
        dark_color: "#4ade80".to_string(),
        token_hash: String::new(),
        revoked: false,
        created_at: String::new(),
        client_version: None,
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
            git::commit_all(&target, "chore: initialize colib-vault")
                .context("资料目录已创建，但 Git 初始提交没有完成。修复 Git 后可重新运行 init-vault，无需重新创建成员")?;
            println!("Initialized CoLib vault at {}", target.display());
        }
        Commands::MigrateFlatWiki => {
            let db = Db::open(&config.db_path)?;
            let report = migrate_flat_wiki(&config.vault_dir)?;
            let (_, indexed) = rebuild_vault(&config.vault_dir, &db)?;
            db.invalidate_dashboard()?;
            println!(
                "Migrated {} pages (removed {} legacy files, {} source wrappers). Indexed {} wiki nodes.",
                report.migrated_pages.len(),
                report.removed_legacy_files,
                report.removed_source_wrappers,
                indexed
            );
        }
        Commands::Member { action } => {
            let db = Db::open(&config.db_path)?;
            match action {
                MemberAction::Invite { id, name } => {
                    let link = colib::core::auth::invite_member(
                        &db,
                        &config.public_url,
                        &id,
                        name.as_deref(),
                    )?;
                    println!(
                        "请将下方链接私发给 @{id}，24 小时内可激活一次。重新生成会使旧链接失效。"
                    );
                    println!("{link}");
                }
                MemberAction::Reinvite { id, restore } => {
                    let link =
                        colib::core::auth::reinvite_member(&db, &config.public_url, &id, restore)?;
                    println!("请仅私发给 @{id}。链接 24 小时内有效，成功激活时才切换凭据。");
                    println!("{link}");
                }
                MemberAction::Rotate { id } => {
                    let token = colib::core::auth::generate_token(&id);
                    db.rotate_token(&id, &colib::core::auth::hash_token(&token))?;
                    println!("Member @{id} reactivated. Prior token invalidated.");
                    println!("  bearer_token : {token}  (shown ONCE — save it now)");
                }
                MemberAction::Add {
                    id,
                    name,
                    color,
                    admin,
                } => {
                    let display = name.unwrap_or_else(|| id.clone());
                    let (rec, token) = create_member(&db, &id, &display, admin, color.as_deref())?;
                    if config.vault_dir.exists() {
                        if let Err(error) = rebuild_derived_files(&config.vault_dir, &db) {
                            tracing::warn!(%error, "成员变更已保存，看板索引重建失败。修复后运行 colib reindex");
                        }
                    }
                    println!("Member saved:");
                    println!("  id           : {}", rec.id);
                    println!("  display_name : {}", rec.display_name);
                    println!("  role         : {}", rec.role);
                    println!(
                        "  colors       : light={} dark={}",
                        rec.light_color, rec.dark_color
                    );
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
                            if let Err(error) = rebuild_derived_files(&config.vault_dir, &db) {
                                tracing::warn!(%error, "成员变更已保存，看板索引重建失败。修复后运行 colib reindex");
                            }
                        }
                        println!("Revoked invitation or token for '{id}'.");
                    } else {
                        bail!("member '{id}' not found");
                    }
                }
            }
        }
        Commands::Serve { port } => {
            if let Some(p) = port {
                config.port = p;
                if std::env::var("COLIB_PUBLIC_URL")
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
                {
                    config.public_url = format!("http://{}:{p}", config.host);
                }
            }
            init_vault(&config.vault_dir)?;
            fs::create_dir_all(&config.pdf_dir)?;

            let db = Db::open(&config.db_path)?;
            let config = Arc::new(config);
            let service = CoreService::new(config.clone(), db, prompts);

            service.recover_notebook()?;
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
            http_port,
        } => {
            if let Some(port) = http_port {
                if std::env::var("COLIB_PUBLIC_URL").map_or(true, |v| v.trim().is_empty()) {
                    config.public_url = format!("http://127.0.0.1:{port}");
                }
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
                    Some(m) if !m.revoked => db
                        .local_device(&member_id)?
                        .ok_or_else(|| anyhow::anyhow!("no active device for '{member_id}'"))?,
                    Some(_) => bail!("member '{member_id}' is revoked"),
                    None => {
                        bail!("member '{member_id}' not found; run `colib member add {member_id}` first")
                    }
                }
            } else {
                bail!("--member <id> or --token <bearer> is required for mcp-stdio");
            };

            let config = Arc::new(config);
            let service = CoreService::new(config, db, prompts);
            service.recover_notebook()?;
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
        Commands::Reindex { full: _ } => {
            let db = Db::open(&config.db_path)?;
            let (_, count) = rebuild_vault(&config.vault_dir, &db)?;
            db.invalidate_dashboard()?;
            println!("Reindexed {count} wiki documents.");
        }
        Commands::Lint => {
            let db = Db::open(&config.db_path)?;
            let service = CoreService::new(Arc::new(config), db, prompts);
            let res = service.admin_lint(&cli_admin_actor("admin")).await?;
            println!("{}", res.summary);
            println!("Report: {}", res.report_path);
        }
        Commands::Revert { target, actor } => {
            let db = Db::open(&config.db_path)?;
            let service = CoreService::new(Arc::new(config), db, prompts);
            let res = service
                .admin_revert(&cli_admin_actor(&actor), &target)
                .await?;
            println!("Reverted {} -> {}", res.reverted_commit, res.revert_commit);
        }
        Commands::BuildPages { out, template_only } => {
            fs::create_dir_all(&out)?;
            if template_only {
                fs::write(
                    out.join("pages-template.html"),
                    render_github_pages_template(),
                )?;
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
        Commands::ExportKit { url, out } => {
            let base = url.as_deref().unwrap_or(&config.public_url);
            colib::adapters::client_kit::export_kit(&out, base, &prompts)?;
            println!(
                "Exported shared installer for Codex and Antigravity to {}",
                out.display()
            );
        }
        Commands::ExportClient {
            member,
            url,
            out,
            token,
            local_stdio,
            http_port,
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
            println!(
                "Exported private onboarding pack for Codex and Antigravity for @{member} to {}",
                out.display()
            );
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    // systemd normally sends SIGTERM. Let axum drain active confirmations
    // and uploads before the service exits, just as for a local Ctrl+C.
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => (),
                _ = terminate.recv() => (),
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
