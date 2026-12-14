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
    fs::create_dir_all(&skill_dir)?;

    let agy_cfg = json!({
        "mcpServers": {
            "colib": {
                "serverUrl": mcp_url,
                "headers": {
                    "Authorization": format!("Bearer {token}")
                },
                "timeoutSeconds": 600
            }
        }
    });
    fs::write(
        out_dir.join("antigravity-mcp_config.json"),
        serde_json::to_string_pretty(&agy_cfg)?,
    )?;

    let env_name = format!("COLIB_TOKEN_{}", member_id.to_ascii_uppercase());
    let codex_toml = format!(
        "# Add to ~/.codex/config.toml (recommended with env var {env_name})\n\
         [mcp_servers.colib]\n\
         url = \"{mcp_url}\"\n\
         bearer_token_env_var = \"{env_name}\"\n\n\
         # Or direct static header:\n\
         # [mcp_servers.colib.http_headers]\n\
         # Authorization = \"Bearer {token}\"\n"
    );
    fs::write(out_dir.join("codex-config.toml"), codex_toml)?;

    let skill_md = format!(
        r#"---
name: colib-librarian
description: Use this skill whenever the user asks about the CoLib shared study knowledge base, wants to know what peers are studying, wants to archive notes/questions, or wants to upload a Markdown or PDF file into the CoLib library.
---

# CoLib 学习小组协作指南（@{member_id}）

你是本地客户端中的学习助手，远端 `colib` MCP 服务是小组共学图书馆的前台。

## 1. 查库与回答纪律（三层渐进 + 双层引证）
- 先调用 `library_overview` 或 `search_library` 定位概念页、书架与页码锚点，再调用 `read_page` 读完整内容。
- 当用户问“最近谁在和我学一样的东西 / 大家在学什么”，调用 `find_study_peers` 与 `get_recent_activity`，结合各自近期关注点自然回答。
- 回答问题必须严格区分两层出处：
  - **馆藏权威出处**：`[《书名》§章节, p.页码]`
  - **小组共学理解**：`[@成员, YYYY-MM-DD · [[sources/xxx]]]`

## 2. 投稿 Markdown / 对话沉淀 / 悬赏
- 将本地 `.md` 笔记、学习感悟或待解问题归档时，直接调用 `submit_markdown`（`kind`: `"note"` | `"question"` | `"insight"`）。
- 投完立刻返回 `job_id`，稍后可用 `check_job` 查看整理回执。

## 3. 上传 PDF 到图书馆（0 Token 流式直传）
- **绝对不要** 把 PDF 转成 base64 塞进对话或 MCP。
- 直接使用系统终端执行 `curl -F` 上传到 `{upload_url}`：
  ```bash
  curl -sS -X POST "{upload_url}" \
    -H "Authorization: Bearer {token}" \
    -F "file=@/path/to/book.pdf" \
    -F "title=书名或讲义名"
  ```
- 上传大部头教材（>30 页）会秒级建立目录 `CATALOG.md`；学到某一章时再调用 MCP `ingest_chapter(book_slug, chapter_num)` 按需精读。
"#
    );
    fs::write(skill_dir.join("SKILL.md"), skill_md)?;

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
         你的专属入口：`{mcp_url}`\n\n\
         ## 1. Google Antigravity\n\
         将 `antigravity-mcp_config.json` 中的 `colib` 项合并到 `~/.gemini/config/mcp_config.json`，并将 `skills/colib-librarian/` 复制到 `~/.gemini/config/skills/`（或工作区 `.agents/skills/`）。\n\n\
         ## 2. OpenAI Codex CLI\n\
         运行下面两条命令（或参考 `codex-config.toml`）：\n\
         ```bash\n\
         export {env_name}=\"{token}\"\n\
         codex mcp add colib --url \"{mcp_url}\" --bearer-token-env-var {env_name}\n\
         ```\n\n\
         ## 3. 极简本地投递\n\
         直接把 `.md` 或 `.pdf` 拖到 `Drop to CoLib.cmd`（Windows）上即可秒传。\n"
    );
    fs::write(out_dir.join("README-SETUP.md"), readme)?;

    Ok(())
}
