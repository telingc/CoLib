use crate::prompts::PromptStore;
use anyhow::Result;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LocalStdioSpec {
    pub binary_path: PathBuf,
    pub data_dir: PathBuf,
    pub http_port: Option<u16>,
}

pub(super) const LIGHT_ICON: &str = include_str!("../../web/src/colib.svg");
pub(super) const DARK_ICON: &str = include_str!("../../web/src/colib-dark.svg");

pub(super) fn tool_art() -> &'static serde_json::Value {
    static ICONS: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    ICONS.get_or_init(|| {
        serde_json::from_str(include_str!("../../web/dist/tool-icons.json"))
            .expect("bundled Lucide SVGs")
    })
}

// Hosts with a single logo slot can still follow the browser's color scheme.
pub(super) fn adaptive_logo() -> String {
    LIGHT_ICON.replace(
        "</svg>",
        "<style>@media (prefers-color-scheme: dark) {g{stroke:#FFFFFF}}</style></svg>",
    )
}

pub(super) fn antigravity_manifest() -> serde_json::Value {
    json!({
        "name": "colib",
        "displayName": "CoLib",
        "version": crate::CLIENT_VERSION,
        "description": "Markdown + Git collaborative study knowledge base with pure-logic SQLite graph engine, Remote MCP, on-demand reader, and PDF library.",
        "logo": "assets/logo.svg",
        "suggestedPrompts": [
            "带我认识 CoLib，讲讲哪些内容会与小组共享",
            "打开 CoLib 看板并查看目前有哪些悬赏问题与藏书",
            "最近组里谁在和我学一样的内容？整理相关笔记给我",
            "初始化 CoLib"
        ]
    })
}

pub fn export_client_pack(
    out_dir: &Path,
    server_url: &str,
    member_id: &str,
    token: &str,
) -> Result<()> {
    export_client_pack_with_options(
        out_dir,
        server_url,
        member_id,
        token,
        &PromptStore::embedded(),
        None,
    )
}

pub fn export_client_pack_with_options(
    out_dir: &Path,
    server_url: &str,
    member_id: &str,
    token: &str,
    prompts: &PromptStore,
    local_stdio: Option<&LocalStdioSpec>,
) -> Result<()> {
    let base_url = server_url.trim_end_matches('/');
    let mcp_url = format!("{base_url}/mcp");

    let remote_mcp_cfg = json!({
        "mcpServers": {
            "colib": {
                "url": mcp_url,
                "headers": {
                    "Authorization": format!("Bearer {token}")
                }
            }
        }
    });
    fs::create_dir_all(out_dir)?;
    fs::write(
        out_dir.join("antigravity-mcp_config.json"),
        serde_json::to_string_pretty(&remote_mcp_cfg)?,
    )?;

    let env_name = format!("COLIB_TOKEN_{}", member_id.to_ascii_uppercase());
    let codex_toml = format!(
        "# Add to ~/.codex/config.toml\n\
         [mcp_servers.colib]\n\
         url = \"{mcp_url}\"\n\
         startup_timeout_sec = 5\n\
         tool_timeout_sec = 30\n\n\
         [mcp_servers.colib.http_headers]\n\
         Authorization = \"Bearer {token}\"\n\n\
         # Alternative (CLI-only env var):\n\
         # bearer_token_env_var = \"{env_name}\"\n"
    );
    fs::write(out_dir.join("codex-config.toml"), codex_toml)?;

    let creds = json!({
        "member_id": member_id,
        "url": base_url,
        "token": token
    });
    fs::write(
        out_dir.join("credentials.json"),
        serde_json::to_string_pretty(&creds)?,
    )?;

    // Standalone Skill folder (useful for Codex ~/.codex/skills/)
    write_skill_bundle(
        &out_dir.join("skills").join("colib-librarian"),
        member_id,
        prompts,
    )?;

    // Standard Antigravity Plugin bundle: plugins/colib/
    let plugin_dir = out_dir.join("plugins").join("colib");
    let assets_dir = plugin_dir.join("assets");
    fs::create_dir_all(&assets_dir)?;

    let plugin_manifest = antigravity_manifest();
    fs::write(
        plugin_dir.join("plugin.json"),
        serde_json::to_string_pretty(&plugin_manifest)?,
    )?;
    fs::write(assets_dir.join("logo.svg"), adaptive_logo())?;

    let rules_dir = plugin_dir.join("rules");
    fs::create_dir_all(&rules_dir)?;
    fs::write(rules_dir.join("AGENTS.md"), prompts.skill_constitution())?;

    write_skill_bundle(
        &plugin_dir.join("skills").join("colib-librarian"),
        member_id,
        prompts,
    )?;

    if let Some(spec) = local_stdio {
        let mut args = vec![
            "mcp-stdio".to_string(),
            "--data-dir".to_string(),
            spec.data_dir.to_string_lossy().into_owned(),
            "--member".to_string(),
            member_id.to_string(),
        ];
        if let Some(port) = spec.http_port {
            args.push("--http-port".to_string());
            args.push(port.to_string());
        }
        let stdio_cfg = json!({
            "mcpServers": {
                "colib": {
                    "command": spec.binary_path.to_string_lossy().into_owned(),
                    "args": args
                }
            }
        });
        fs::write(
            plugin_dir.join("mcp_config.json"),
            serde_json::to_string_pretty(&stdio_cfg)?,
        )?;
        fs::write(
            plugin_dir.join("mcp_config.remote.json"),
            serde_json::to_string_pretty(&remote_mcp_cfg)?,
        )?;
    } else {
        fs::write(
            plugin_dir.join("mcp_config.json"),
            serde_json::to_string_pretty(&remote_mcp_cfg)?,
        )?;
    }

    let plugin_readme = format!(
        "# CoLib Antigravity Plugin (@{member_id})\n\n\
         将该整个 `colib/` 目录复制到 `~/.gemini/config/plugins/colib/` 即可启用：\n\
         - 包含 `colib` MCP 服务（支持 `aux_pane` 侧边栏与 `global` 全幅看板）\n\
         - 内置 `colib-librarian` 渐进式 Skill 与 `init` / 流式 PDF 上传脚本\n\n\
         若需把本地模式切换为云端 HTTPS 服务，可将 `mcp_config.remote.json` 覆盖为 `mcp_config.json`。\n"
    );
    fs::write(plugin_dir.join("README.md"), plugin_readme)?;

    fs::write(out_dir.join("Drop to CoLib.cmd"), r#"@echo off
setlocal
if "%~1"=="" (
  echo Drop a Markdown file or PDF here.
  pause
  exit /b 1
)
set "COLIB_CREDENTIALS=%~dp0credentials.json"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0skills\colib-librarian\scripts\upload.ps1" -FilePath "%~f1"
pause
"#.replace('\n', "\r\n"))?;
    fs::write(
        out_dir.join("drop-to-colib.command"),
        r#"#!/usr/bin/env bash
set -eu
here=$(cd "$(dirname "$0")" && pwd)
export COLIB_CREDENTIALS="$here/credentials.json"
exec bash "$here/skills/colib-librarian/scripts/upload.sh" "$@"
"#,
    )?;
    super::client_kit::write_setup(out_dir, base_url, prompts)?;

    let readme = format!(
        "# CoLib 成员接入说明（@{member_id}）\n\n\
         远端 MCP 入口：`{mcp_url}`\n\n\
         **首次接入** 解压后双击 `Install-CoLib.cmd`，macOS / Linux 执行 `sh install.sh`。详见 `START-HERE.md`。这份包带个人凭据，只能交给本人。更新可直接共用 `colib export-kit` 生成的无密钥包。\n\n\
         ## 1. Google Antigravity（手动安装）\n\
         1. 将 `plugins/colib/` 整个目录复制到 `~/.gemini/config/plugins/colib/`。\n\
         2. 将 `credentials.json` 复制到 `~/.colib/credentials.json`（让流式上传脚本自动读取凭据，不把 Token 写入 Skill）。\n\
         3. 确认 `~/.gemini/config/mcp_config.json` 与 `~/.gemini/config/skills/` 中没有重复旧版 `colib` 配置。\n\n\
         ## 2. OpenAI Codex（手动安装，已有同名表时只更新该表）\n\
         将 `codex-config.toml` 追加到 `~/.codex/config.toml`（已采用静态 `http_headers` 避免桌面端 401，并带 `startup_timeout_sec = 5`），\n\
         并将 `skills/colib-librarian/` 复制到 `~/.codex/skills/colib-librarian/`，将 `credentials.json` 放到 `~/.colib/credentials.json`。\n\n\
         ## 3. 首次本地笔记库适配（纯 Skill `init` 工作流）\n\
         在对话中直接说：**“帮我 init CoLib，我的笔记在 <目录路径>”**，Agent 会按 Skill 规范只读测绘你的本地笔记拓扑并生成 `~/.colib/profiles/<workspace>-<hash>.json`，原文件一字节不改。\n\n\
         ## 4. 个人交互风格定制（可选 `AGENTS.md`）\n\
         分发包自带团队默认宪章 `AGENTS.md`；如需微调问答口吻或确认粒度，可将其复制到 `~/.colib/AGENTS.md` 后按末尾示例追加个人偏好。\n"
    );
    fs::write(out_dir.join("README-SETUP.md"), readme)?;
    fs::write(out_dir.join("AGENTS.md"), prompts.skill_constitution())?;

    Ok(())
}

fn write_skill_bundle(skill_dir: &Path, member_id: &str, prompts: &PromptStore) -> Result<()> {
    for (path, text) in skill_files(member_id, prompts) {
        let target = skill_dir.join(path);
        fs::create_dir_all(target.parent().expect("skill relative path"))?;
        fs::write(target, text)?;
    }
    Ok(())
}

pub(super) fn skill_files(
    member_id: &str,
    prompts: &PromptStore,
) -> BTreeMap<&'static str, String> {
    let mut files = BTreeMap::from([
        ("SKILL.md", prompts.render_skill_md(member_id)),
        // v0.6.9's native Mac updater copies all skill assets, but only one
        // top-level logo. Keep both Codex variants available on old installs.
        ("assets/colib.svg", LIGHT_ICON.into()),
        (
            "assets/book-light.svg",
            tool_art()["dashboard"]["light"].as_str().unwrap().into(),
        ),
        (
            "assets/book-dark.svg",
            tool_art()["dashboard"]["dark"].as_str().unwrap().into(),
        ),
        ("assets/colib-dark.svg", DARK_ICON.into()),
        (
            "assets/tool-light.svg",
            tool_art()["server"]["light"].as_str().unwrap().into(),
        ),
        (
            "assets/tool-dark.svg",
            tool_art()["server"]["dark"].as_str().unwrap().into(),
        ),
        (
            "assets/workbench.gz.b64",
            include_str!("../../web/dist/workbench.gz.b64").into(),
        ),
        (
            "scripts/workbench.py",
            include_str!("../client/workbench.py")
                .replace("__WORKBENCH_VERSION__", crate::CLIENT_VERSION),
        ),
        (
            "scripts/inspect-notes.py",
            include_str!("../client/inspect_notes.py").into(),
        ),
        (
            "scripts/review.py",
            include_str!("../client/review.py").into(),
        ),
        (
            "assets/review.html",
            include_str!("../../web/dist/review.html").into(),
        ),
        ("references/agent-guide.md", prompts.agent_guide()),
        ("references/constitution.md", prompts.skill_constitution()),
        ("references/init-workflow.md", prompts.skill_init_workflow()),
        (
            "references/upload-transform.md",
            prompts.skill_upload_transform(),
        ),
        (
            "references/query-and-cite.md",
            prompts.skill_query_and_cite(),
        ),
        ("references/handwriting.md", prompts.skill_handwriting()),
        ("references/bounty-review.md", prompts.skill_bounty_review()),
        (
            "scripts/upload.ps1",
            include_str!("../client/transfer/upload.ps1").into(),
        ),
        (
            "scripts/download.ps1",
            include_str!("../client/transfer/download.ps1").into(),
        ),
        (
            "scripts/connection.sh",
            include_str!("../client/transfer/connection.sh").into(),
        ),
        (
            "scripts/upload.sh",
            include_str!("../client/transfer/upload.sh").into(),
        ),
        (
            "scripts/download.sh",
            include_str!("../client/transfer/download.sh").into(),
        ),
    ]);
    for text in files.values_mut() {
        if text.contains("\r\n") {
            *text = text.replace("\r\n", "\n");
        }
    }
    files
}
