use anyhow::Result;
use serde_json::json;
use std::fs;
use std::path::Path;

pub fn export_client_pack(
    out_dir: &Path,
    server_url: &str,
    member_id: &str,
    token: &str,
) -> Result<()> {
    let base_url = server_url.trim_end_matches('/');
    let mcp_url = format!("{base_url}/mcp");
    let upload_url = format!("{base_url}/api/upload");

    let skill_dir = out_dir.join("skills").join("colib-librarian");
    let refs_dir = skill_dir.join("references");
    let scripts_dir = skill_dir.join("scripts");
    fs::create_dir_all(&refs_dir)?;
    fs::create_dir_all(&scripts_dir)?;

    let agy_cfg = json!({
        "mcpServers": {
            "colib": {
                "url": mcp_url,
                "headers": {
                    "Authorization": format!("Bearer {token}")
                }
            }
        }
    });
    fs::write(
        out_dir.join("antigravity-mcp_config.json"),
        serde_json::to_string_pretty(&agy_cfg)?,
    )?;

    let env_name = format!("COLIB_TOKEN_{}", member_id.to_ascii_uppercase());
    let codex_toml = format!(
        "# Add to ~/.codex/config.toml\n\
         [mcp_servers.colib]\n\
         url = \"{mcp_url}\"\n\
         startup_timeout_sec = 5\n\
         tool_timeout_sec = 30\n\
         bearer_token_env_var = \"{env_name}\"\n\n\
         # Or direct static header (optional for local testing):\n\
         # [mcp_servers.colib.http_headers]\n\
         # Authorization = \"Bearer {token}\"\n"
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

    // Main SKILL.md (<80 lines, progressive disclosure, NO plaintext token, NO hardcoded URL)
    let skill_md = format!(
        r#"---
name: colib-librarian
description: >-
  Use this skill whenever the user asks about the CoLib shared study knowledge base,
  wants to initialize a non-destructive local note adapter (`init`), asks what peers
  are studying, wants to format/archive Markdown notes or bounties, or uploads PDF textbooks/handouts.
---

# CoLib 学习小组协作指南（@{member_id}）

你是本地客户端中的共学助手，通过远端 `colib` MCP 服务与本机流式脚本协作。**严禁修改或破坏用户本地原始笔记与 PDF 文件。**

## 1. 工具总览（6 核心 + 1 管理）
- `browse`：按 `view` 查看 `overview` / `pages` / `books` / `bounties`。
- `search`：中英文 FTS5 + 语义向量混合检索。
- `read`：读取单篇全文、出链与反向链入（供 Agent 推理）。
- `pulse`：查询近期同频共学同伴、任务动态或单个 `job_id` 进度。
- `submit`：归档转换后的 Markdown（`note` / `question` / `insight`）或触发教材章节精读 `ingest_chapter`。
- `dashboard`：统一驱动 CoLib 侧边栏（`view="overview"` 看知识图谱/热力图/悬赏/书架；`view="note"` 展示原始笔记与润色后 Wiki 对照；`view="pdf"` 打开馆藏 PDF 原书与转写对照）。**当用户想在看板查看某篇笔记或某本 PDF 时，务必调用 `dashboard(view="note"|"pdf", ...)`，直接更新边栏界面。**
- `admin`（仅管理员）：`revert` 安全回滚 / `lint` 健康巡检。

## 2. 按场景按需读取参考手册
- **首次接入或本地目录变动（`init`）**：先读 [init-workflow.md](./references/init-workflow.md)
- **整理、转换并上传本地笔记或 PDF**：先读 [upload-transform.md](./references/upload-transform.md)
- **查库问答、同伴动向与双层引证**：先读 [query-and-cite.md](./references/query-and-cite.md)

## 3. Subagent 协作分工（多文件/深检索推荐）
- 批量格式化或清洗多篇本地笔记时，优先委派**只读格式化 subagent** 在内存中完成清洗与出处抽取，再统一提交，避免污染主上下文或改动本地文件。
- 跨多篇概念页/教材章节深度比对与引证核查时，可委派**只读检索 subagent** 汇总后再向用户作答。

## 4. 四条铁律
1. **本地只读**：任何时候不得覆盖、重命名或删除用户的原始 `.md` / `.pdf`。
2. **隐私拦截**：上传前先核对 `~/.colib/profiles/*.json` 的 `exclude_globs`，命中隐私/草稿区必须停止并确认。
3. **凭据隔离**：上传脚本自动读取 `~/.colib/credentials.json`（或环境变量 `COLIB_URL` / `COLIB_TOKEN`），不要把 Token 写入任何笔记或 Skill。
4. **PDF 不走 base64**：PDF 统一调用 [upload.ps1](./scripts/upload.ps1)（Windows）或 [upload.sh](./scripts/upload.sh)（macOS/Linux）流式直传。
"#
    );
    fs::write(skill_dir.join("SKILL.md"), skill_md)?;

    let init_workflow_md = r##"# CoLib 本地 `init` 无损适配流程

当用户要求“初始化 / init CoLib”，或首次上传本地笔记/PDF 却在 `~/.colib/profiles/` 找不到匹配配置时执行（纯本地工作流，不改原笔记）：

## Step 1：对齐知识库规范与已有词表
1. 调用 MCP `read(path="SCHEMA.md")` 与 `browse(view="books")` 了解当前知识库的引证格式、主题约定和已上架书名（若服务暂未连上也可先基于本地目录结构初始化）。

## Step 2：只读扫描本地笔记目录（严禁写入原目录）
在不修改任何源文件内容的前提下，探测用户指定的本地根目录（如 Obsidian vault、课程目录或散装 Markdown 文件夹）：
- **笔记体系**：是否存在 `.obsidian/`、`[[wikilink]]`、`![[embed]]`、YAML frontmatter，或按章节分目录。
- **标题来源**：一级 `# H1` 标题优先还是文件名优先。
- **教材/章节映射线索**：路径或笔记中提到的教材名称，尽量对照书架书名标准化（如统一映射为 `《Griffiths 4e》`）。
- **隐私与草稿边界**：识别 `.obsidian/**`、`.trash/**`、`Daily/**`、`Private/**`、`backup/**` 等绝对不能上传的目录与 `#private`、`#wip` 标签。
- **PDF 位置**：定位课本与讲义所在子目录。

## Step 3：向用户简短确认（不超过 4 个要点）
列出：1) 识别到的根目录与排除目录；2) 标题与出处提取规则；3) 本地图片/私有标签清洗策略；4) 是否还有额外隐私目录。用户确认后进入 Step 4。

## Step 4：写入独立适配器与凭据（不污染笔记目录）
1. 在 `~/.colib/profiles/<workspace_name>.json` 写入映射配置，参考模板：
   ```json
   {
     "version": 1,
     "workspace_name": "<note-folder-name>",
     "root_dir": "<absolute-path-to-notes>",
     "note_style": "obsidian | folder-tree | flat",
     "exclude_globs": [".obsidian/**", ".trash/**", "**/Private/**", "**/Daily/**"],
     "title_source": "h1_then_filename",
     "citation_rules": [
       { "match": "Griffiths/**", "citation": "《Griffiths 4e》" }
     ],
     "transform": {
       "strip_tags": ["#private", "#wip"],
       "replace_local_embeds": "placeholder",
       "keep_local_files_readonly": true
     },
     "pdf_dirs": ["Textbooks/", "Handouts/"]
   }
   ```
2. 检查 `~/.colib/credentials.json` 是否存在；若不存在，引导用户填入 `{"url": "...", "token": "..."}`（从导出包 `credentials.json` 复制）。
3. 返回配置路径与适配规则摘要，确认 `keep_local_files_readonly: true` 已启用。
"##;
    fs::write(refs_dir.join("init-workflow.md"), init_workflow_md)?;

    let upload_transform_md = r#"# CoLib 无损转换与上传指南

## 1. 读取本地适配规则
上传前先在 `~/.colib/profiles/` 查找匹配当前目录的 JSON 配置；若不存在，先按 [init-workflow.md](./init-workflow.md) 完成初始化。

## 2. Markdown 内存无损转换（绝不写回源文件）
1. **排除检查**：若路径命中 `exclude_globs` 或包含 `strip_tags`（如 `#private`），立即拦截并向用户确认，不得擅自上传。
2. **元数据抽取**：
   - `title`：按 `title_source` 提取清晰概念/例题/提问标题；
   - `kind`：学习笔记用 `note`，未解疑问/求解答用 `question`（会自动进入悬赏墙），对话提炼用 `insight`；
   - `library_citation`：结合路径规则 `citation_rules` 与正文书名/章节/页码标准化为 `《书名》§章节, p.页码`。
3. **格式清洗**：
   - 保留全部 LaTeX 公式（`$...$`、`$$...$$`）、核心推导与边界条件；
   - 剥离 Obsidian 插件私有元数据块或临时草稿标签；
   - 将本地图片/附件嵌入（如 `![[foo.png]]`）替换为安全文字占位说明 `[本地插图：foo.png]`；
   - 若原文档过长或含混合草稿，**只在内存中整理出一份干净结构化稿件**。
4. **多篇批量转换（Subagent 模式）**：
   - 一次整理 >=3 篇笔记时，可开启只读格式化 subagent，输入 `profile.json` + 原文件路径列表，让 subagent 在只读状态下逐篇产出 `{title, kind, library_citation, content}` JSON 数组，主代理校验无误后调用 MCP `submit(action="markdown", ...)` 入队。
5. **跟进回执**：记住返回的 `job_id`，必要时用 `pulse(job_id=...)` 确认归档完成。

## 3. PDF 0-Token 流式直传
**绝对不要**把 PDF 读入模型上下文或转成 base64！直接调用 Skill 内置脚本：
- Windows PowerShell：
  ```powershell
  & "$HOME\.gemini\config\skills\colib-librarian\scripts\upload.ps1" -FilePath "D:\books\griffiths.pdf" -Title "Griffiths Electrodynamics 4e"
  ```
- macOS / Linux：
  ```bash
  bash ~/.gemini/config/skills/colib-librarian/scripts/upload.sh "/path/to/book.pdf" "Griffiths Electrodynamics 4e"
  ```
- 若长 PDF 超过页数阈值（默认 >30 页），服务端会秒级返回 `book_slug` 并建立 `CATALOG.md`；学到某章时调用 MCP `submit(action="ingest_chapter", book_slug=..., chapter_num=...)` 按需精读。
"#;
    fs::write(refs_dir.join("upload-transform.md"), upload_transform_md)?;

    let query_and_cite_md = r#"# CoLib 查库、同伴感知与双层引证规范

## 1. 三层渐进检索（省 Token、精准定位）
1. **看全貌**：先调用 `browse(view="overview")` 或 `browse(view="books")` 了解现有主题、悬赏与馆藏教材。
2. **精准检索**：调用 `search(query=..., mode="hybrid", scope="all")` 定位相关概念页与教材页码锚点 `<!-- p.N -->`。
3. **读原文**：对命中页面调用 `read(path=...)` 读完整内容与双向链接；遇到复杂跨章节问题，可派**只读检索 subagent** 并行核查多个页面后再综合输出。

## 2. 同伴共学感知
当用户问“谁在和我学一样的东西 / 最近大家在看什么 / 谁能帮我解答这个问题”时：
- 调用 `pulse(topic=..., days=14)` 获取同频成员与近期整理任务；
- 用自然语言直接点出**成员名、日期和各自正在关注的笔记/悬赏**，方便用户线下直接找对应同伴讨论。

## 3. 双层引证硬性规范
回答专业知识问题时，必须明确区分两类出处，禁止把同伴个人理解写成教材定论：
- **馆藏权威出处**：`[《书名》§章节, p.页码]`（例如 `[《Griffiths 4e》§2.3.1, p.81]`）
- **小组共学理解**：`[@成员, YYYY-MM-DD · [[wiki/sources/...]]]`
"#;
    fs::write(refs_dir.join("query-and-cite.md"), query_and_cite_md)?;

    let upload_ps1 = r#"param(
  [Parameter(Mandatory=$true)][string]$FilePath,
  [string]$Title = "",
  [string]$Kind = "",
  [string]$Citation = "",
  [switch]$HighQuality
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
  (Join-Path $PSScriptRoot "..\..\..\credentials.json")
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
$curlArgs = @("-sS", "-X", "POST", $endpoint, "-H", "Authorization: Bearer $token", "-F", "file=@$resolved")
if (-not [string]::IsNullOrWhiteSpace($Title)) { $curlArgs += @("-F", "title=$Title") }
if (-not [string]::IsNullOrWhiteSpace($Kind)) { $curlArgs += @("-F", "kind=$Kind") }
if (-not [string]::IsNullOrWhiteSpace($Citation)) { $curlArgs += @("-F", "citation=$Citation") }
if ($HighQuality.IsPresent) { $curlArgs += @("-F", "high_quality=true") }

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

    let win_cmd = format!(
        "@echo off\r\n\
         if \"%~1\"==\"\" (\r\n\
           echo Drag a .md or .pdf file onto this script to upload to CoLib.\r\n\
           pause\r\n\
           exit /b 1\r\n\
         )\r\n\
         curl.exe -sS -X POST \"{upload_url}\" -H \"Authorization: Bearer {token}\" -F \"file=@%~1\"\r\n\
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
         你的专属 MCP 入口：`{mcp_url}`\n\n\
         ## 1. Google Antigravity\n\
         1. 将 `antigravity-mcp_config.json` 中的 `colib` 项合并到 `~/.gemini/config/mcp_config.json`。\n\
         2. 将 `skills/colib-librarian/` 整个目录复制到 `~/.gemini/config/skills/`。\n\
         3. 将 `credentials.json` 复制到 `~/.colib/credentials.json`（让流式上传脚本自动读取凭据，不把 Token 写入 Skill）。\n\n\
         ## 2. OpenAI Codex CLI\n\
         运行下面两条命令（或参考 `codex-config.toml`，已带 `startup_timeout_sec = 5` 防启动卡顿）：\n\
         ```bash\n\
         export {env_name}=\"{token}\"\n\
         codex mcp add colib --url \"{mcp_url}\" --bearer-token-env-var {env_name}\n\
         ```\n\
         同时将 `skills/colib-librarian/` 复制到 `~/.codex/skills/`，把 `credentials.json` 放到 `~/.colib/credentials.json`。\n\n\
         ## 3. 首次本地笔记库适配（纯 Skill `init` 工作流）\n\
         在对话中直接说：**“帮我 init CoLib，我的笔记在 <目录路径>”**，Agent 会按 Skill 规范只读扫描你的本地笔记目录并生成 `~/.colib/profiles/<workspace>.json`，原文件一字节不改。\n"
    );
    fs::write(out_dir.join("README-SETUP.md"), readme)?;

    Ok(())
}
