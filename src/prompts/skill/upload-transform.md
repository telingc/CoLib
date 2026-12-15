# CoLib 无损转换与上传指南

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
**绝对不要**把 PDF 读入模型上下文或转成 base64！直接调用当前 Skill 目录下的流式上传脚本（[upload.ps1](../scripts/upload.ps1) 或 [upload.sh](../scripts/upload.sh)）：
- Windows PowerShell（Antigravity 插件 / Codex 路径示例）：
  ```powershell
  & "$HOME\.gemini\config\plugins\colib\skills\colib-librarian\scripts\upload.ps1" -FilePath "D:\books\griffiths.pdf" -Title "Griffiths Electrodynamics 4e"
  # Codex 用户: & "$HOME\.codex\skills\colib-librarian\scripts\upload.ps1" ...
  ```
- macOS / Linux：
  ```bash
  bash ~/.gemini/config/plugins/colib/skills/colib-librarian/scripts/upload.sh "/path/to/book.pdf" "Griffiths Electrodynamics 4e"
  # Codex 用户: bash ~/.codex/skills/colib-librarian/scripts/upload.sh ...
  ```
- 若长 PDF 超过页数阈值（默认 >30 页），服务端会秒级返回 `book_slug` 并建立 `CATALOG.md`；学到某章时调用 MCP `submit(action="ingest_chapter", book_slug=..., chapter_num=...)` 按需精读。
