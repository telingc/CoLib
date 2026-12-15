use crate::prompts::PromptStore;
use anyhow::Result;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LocalStdioSpec {
    pub binary_path: PathBuf,
    pub data_dir: PathBuf,
    pub http_port: Option<u16>,
}

const COLIB_LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 28" fill="none">
  <style>
    .s { stroke: #18181B; }
    @media (prefers-color-scheme: dark) { .s { stroke: #FAFAFA; } }
  </style>
  <g class="s" transform="translate(2, 2)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none">
    <path d="M10 2v8l3-3 3 3V2"/>
    <path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20"/>
  </g>
</svg>
"##;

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
    let upload_url = format!("{base_url}/api/upload");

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

    let plugin_manifest = json!({
        "name": "colib",
        "displayName": "CoLib",
        "version": "0.3.1",
        "description": "Markdown + Git collaborative study knowledge base with pure-logic SQLite graph engine, Remote MCP, on-demand reader, and PDF library.",
        "logo": "assets/logo.svg",
        "suggestedPrompts": [
            "打开 CoLib 看板并查看目前有哪些悬赏问题与藏书",
            "最近组里谁在和我学一样的内容？整理相关笔记给我",
            "帮我 init CoLib 本地笔记目录并整理提交一篇新笔记"
        ]
    });
    fs::write(
        plugin_dir.join("plugin.json"),
        serde_json::to_string_pretty(&plugin_manifest)?,
    )?;
    fs::write(assets_dir.join("logo.svg"), COLIB_LOGO_SVG)?;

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

    let win_cmd = format!(
        "@echo off\r\n\
         if \"%~1\"==\"\" (\r\n\
           echo Drag a .md or .pdf file onto this script to upload to CoLib.\r\n\
           pause\r\n\
           exit /b 1\r\n\
         )\r\n\
         curl.exe --ssl-no-revoke -sS -X POST \"{upload_url}\" -H \"Authorization: Bearer {token}\" -F \"file=@%~1\"\r\n\
         echo.\r\n\
         pause\r\n"
    );
    fs::write(out_dir.join("Drop to CoLib.cmd"), win_cmd)?;

    let mac_cmd = format!(
        "#!/bin/bash\n\
         if [ -z \"$1\" ]; then\n\
           echo \"Usage: $0 <file.md|file.pdf>\"\n\
           exit 1\n\
         fi\n\
         curl -sS -X POST \"{upload_url}\" -H \"Authorization: Bearer {token}\" -F \"file=@$1\"\n\
         echo \"\"\n"
    );
    fs::write(out_dir.join("drop-to-colib.command"), mac_cmd)?;

    let readme = format!(
        "# CoLib 成员接入说明（@{member_id}）\n\n\
         远端 MCP 入口：`{mcp_url}`\n\n\
         ## 1. Google Antigravity（推荐：一键插件包）\n\
         1. 将 `plugins/colib/` 整个目录复制到 `~/.gemini/config/plugins/colib/`。\n\
         2. 将 `credentials.json` 复制到 `~/.colib/credentials.json`（让流式上传脚本自动读取凭据，不把 Token 写入 Skill）。\n\
         3. 确认 `~/.gemini/config/mcp_config.json` 与 `~/.gemini/config/skills/` 中没有重复旧版 `colib` 配置。\n\n\
         ## 2. OpenAI Codex（CLI / Desktop / VS Code 共用）\n\
         将 `codex-config.toml` 追加到 `~/.codex/config.toml`（已采用静态 `http_headers` 避免桌面端 401，并带 `startup_timeout_sec = 5`），\n\
         并将 `skills/colib-librarian/` 复制到 `~/.codex/skills/colib-librarian/`，将 `credentials.json` 放到 `~/.colib/credentials.json`。\n\n\
         ## 3. 首次本地笔记库适配（纯 Skill `init` 工作流）\n\
         在对话中直接说：**“帮我 init CoLib，我的笔记在 <目录路径>”**，Agent 会按 Skill 规范只读测绘你的本地笔记拓扑并生成 `~/.colib/profiles/<workspace>.json`，原文件一字节不改。\n\n\
         ## 4. 个人交互风格定制（可选 `AGENTS.md`）\n\
         分发包自带团队默认宪章 `AGENTS.md`；如需微调问答口吻或确认粒度，可将其复制到 `~/.colib/AGENTS.md` 后按末尾示例追加个人偏好。\n"
    );
    fs::write(out_dir.join("README-SETUP.md"), readme)?;
    fs::write(out_dir.join("AGENTS.md"), prompts.skill_constitution())?;

    Ok(())
}

fn write_skill_bundle(skill_dir: &Path, member_id: &str, prompts: &PromptStore) -> Result<()> {
    let refs_dir = skill_dir.join("references");
    let scripts_dir = skill_dir.join("scripts");
    fs::create_dir_all(&refs_dir)?;
    fs::create_dir_all(&scripts_dir)?;

    fs::write(skill_dir.join("SKILL.md"), prompts.render_skill_md(member_id))?;
    fs::write(refs_dir.join("constitution.md"), prompts.skill_constitution())?;
    fs::write(refs_dir.join("init-workflow.md"), prompts.skill_init_workflow())?;
    fs::write(
        refs_dir.join("upload-transform.md"),
        prompts.skill_upload_transform(),
    )?;
    fs::write(
        refs_dir.join("query-and-cite.md"),
        prompts.skill_query_and_cite(),
    )?;

    let upload_ps1 = r#"param(
  [Parameter(Mandatory=$true)][string]$FilePath,
  [string]$Title = "",
  [string]$Kind = ""
)
$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $FilePath)) {
  Write-Error "File not found: $FilePath"
  exit 1
}

$url = $env:COLIB_URL
$token = $env:COLIB_TOKEN

$credPaths = @(
  (Join-Path $HOME ".colib\credentials.json"),
  (Join-Path $PSScriptRoot "..\..\..\credentials.json"),
  (Join-Path $PSScriptRoot "..\..\..\..\..\credentials.json")
)
if ([string]::IsNullOrWhiteSpace($url) -or [string]::IsNullOrWhiteSpace($token)) {
  foreach ($cp in $credPaths) {
    if (Test-Path -LiteralPath $cp) {
      $creds = Get-Content -LiteralPath $cp -Raw -Encoding UTF8 | ConvertFrom-Json
      if ([string]::IsNullOrWhiteSpace($url) -and $creds.url) { $url = [string]$creds.url }
      if ([string]::IsNullOrWhiteSpace($token) -and $creds.token) { $token = [string]$creds.token }
      break
    }
  }
}

if ([string]::IsNullOrWhiteSpace($url) -or [string]::IsNullOrWhiteSpace($token)) {
  Write-Error "Missing CoLib credentials. Set COLIB_URL / COLIB_TOKEN or create $HOME\.colib\credentials.json"
  exit 1
}

$endpoint = ($url.TrimEnd('/')) + "/api/upload"
$resolved = (Resolve-Path -LiteralPath $FilePath).Path
$curlArgs = @("--ssl-no-revoke", "-sS", "-X", "POST", $endpoint, "-H", "Authorization: Bearer $token", "-F", "file=@$resolved")
if (-not [string]::IsNullOrWhiteSpace($Title)) { $curlArgs += @("-F", "title=$Title") }
if (-not [string]::IsNullOrWhiteSpace($Kind)) { $curlArgs += @("-F", "kind=$Kind") }

& curl.exe @curlArgs
exit $LASTEXITCODE
"#;
    fs::write(scripts_dir.join("upload.ps1"), upload_ps1)?;

    let upload_sh = r#"#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
  echo "Usage: $0 <file.md|file.pdf> [title] [kind]" >&2
  exit 1
fi

FILE_PATH="$1"
TITLE="${2:-}"
KIND="${3:-}"

if [ ! -f "$FILE_PATH" ]; then
  echo "File not found: $FILE_PATH" >&2
  exit 1
fi

URL="${COLIB_URL:-}"
TOKEN="${COLIB_TOKEN:-}"
CRED_FILE="${HOME}/.colib/credentials.json"

if { [ -z "$URL" ] || [ -z "$TOKEN" ]; } && [ -f "$CRED_FILE" ]; then
  if command -v python3 >/dev/null 2>&1; then
    eval "$(python3 -c '
import json, os, shlex
with open(os.path.expanduser("~/.colib/credentials.json")) as f:
    d = json.load(f)
print("URL=" + shlex.quote(d.get("url", "")))
print("TOKEN=" + shlex.quote(d.get("token", "")))
')"
  fi
fi

if [ -z "$URL" ] || [ -z "$TOKEN" ]; then
  echo "Missing credentials. Set COLIB_URL/COLIB_TOKEN or create ~/.colib/credentials.json" >&2
  exit 1
fi

ENDPOINT="${URL%/}/api/upload"
ARGS=(-sS -X POST "$ENDPOINT" -H "Authorization: Bearer $TOKEN" -F "file=@$FILE_PATH")
[ -n "$TITLE" ] && ARGS+=(-F "title=$TITLE")
[ -n "$KIND" ] && ARGS+=(-F "kind=$KIND")

curl "${ARGS[@]}"
echo ""
"#;
    fs::write(scripts_dir.join("upload.sh"), upload_sh)?;

    let download_ps1 = r#"param(
  [Parameter(Mandatory=$true)][string]$BookSlug,
  [string]$OutPath = ""
)
$ErrorActionPreference = "Stop"

$url = $env:COLIB_URL
$token = $env:COLIB_TOKEN

$credPaths = @(
  (Join-Path $HOME ".colib\credentials.json"),
  (Join-Path $PSScriptRoot "..\..\..\credentials.json"),
  (Join-Path $PSScriptRoot "..\..\..\..\..\credentials.json")
)
if ([string]::IsNullOrWhiteSpace($url) -or [string]::IsNullOrWhiteSpace($token)) {
  foreach ($cp in $credPaths) {
    if (Test-Path -LiteralPath $cp) {
      $creds = Get-Content -LiteralPath $cp -Raw -Encoding UTF8 | ConvertFrom-Json
      if ([string]::IsNullOrWhiteSpace($url) -and $creds.url) { $url = [string]$creds.url }
      if ([string]::IsNullOrWhiteSpace($token) -and $creds.token) { $token = [string]$creds.token }
      break
    }
  }
}

if ([string]::IsNullOrWhiteSpace($url) -or [string]::IsNullOrWhiteSpace($token)) {
  Write-Error "Missing CoLib credentials. Set COLIB_URL / COLIB_TOKEN or create $HOME\.colib\credentials.json"
  exit 1
}

$dest = if ([string]::IsNullOrWhiteSpace($OutPath)) {
  Join-Path (Get-Location).Path "$BookSlug.pdf"
} else {
  $OutPath
}
$parent = Split-Path -Parent $dest
if (-not [string]::IsNullOrWhiteSpace($parent) -and -not (Test-Path -LiteralPath $parent)) {
  New-Item -ItemType Directory -Path $parent -Force | Out-Null
}

$endpoint = ($url.TrimEnd('/')) + "/api/books/$BookSlug/pdf"
& curl.exe --ssl-no-revoke -fSL -H "Authorization: Bearer $token" $endpoint -o $dest
if ($LASTEXITCODE -ne 0) {
  exit $LASTEXITCODE
}
Write-Output $dest
"#;
    fs::write(scripts_dir.join("download.ps1"), download_ps1)?;

    let download_sh = r#"#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
  echo "Usage: $0 <book_slug> [out_path]" >&2
  exit 1
fi

BOOK_SLUG="$1"
OUT_PATH="${2:-./${BOOK_SLUG}.pdf}"

URL="${COLIB_URL:-}"
TOKEN="${COLIB_TOKEN:-}"
CRED_FILE="${HOME}/.colib/credentials.json"

if { [ -z "$URL" ] || [ -z "$TOKEN" ]; } && [ -f "$CRED_FILE" ]; then
  if command -v python3 >/dev/null 2>&1; then
    eval "$(python3 -c '
import json, os, shlex
with open(os.path.expanduser("~/.colib/credentials.json")) as f:
    d = json.load(f)
print("URL=" + shlex.quote(d.get("url", "")))
print("TOKEN=" + shlex.quote(d.get("token", "")))
')"
  fi
fi

if [ -z "$URL" ] || [ -z "$TOKEN" ]; then
  echo "Missing credentials. Set COLIB_URL/COLIB_TOKEN or create ~/.colib/credentials.json" >&2
  exit 1
fi

mkdir -p "$(dirname "$OUT_PATH")"
ENDPOINT="${URL%/}/api/books/${BOOK_SLUG}/pdf"
curl -fSL -H "Authorization: Bearer $TOKEN" "$ENDPOINT" -o "$OUT_PATH"
echo "$OUT_PATH"
"#;
    fs::write(scripts_dir.join("download.sh"), download_sh)?;

    Ok(())
}
