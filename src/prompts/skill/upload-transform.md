# CoLib 笔记清洗、拓扑定位与提交 / PDF 网盘操作指南

> 写作厚度、语言铁律（**`wiki/` 必须全中文**）、合并伦理与预览粒度严格遵循 [constitution.md](./constitution.md)。

## 1. 读取本地适配器与双轨准备
1. 若 `~/.colib/profiles/` 有匹配当前笔记的 JSON：先校验 `exclude_globs` 与 `strip_tags`，命中即停并向用户确认；同时读取其 `topology.clusters`、`default_citation`、`seed_tags` 与 `local_hubs`。
2. **在内存中做两份分离准备（不修改原文件）**：
   - **`raw`（原稿归档）**：保留用户原语言，只剥离 Obsidian 私有块/草稿标签，将 `![[foo.png]]` 替换为 `[本地插图：foo.png]`，保留全部 LaTeX 公式。
   - **`wiki_updates`（共享中文概念页）**：不论原稿是英文还是中英混写，提炼翻译为**纯中文正文**（遵循 `constitution.md` §1–§3），同时吸收 `seed_tags` + 本篇中英文核心别名作为检索 `tags`。

## 2. 拓扑引导的 2 步落点决策
1. **定位**：提取笔记核心概念与邻近 `local_hubs` 词条，扩写中英文同义词调 `locate(queries=[...])`（关注命中的 `hits` 与 `gaps`）。
2. **三选一决定落点**：
   - **① 合并已有页**：命中同概念页 → 调 `read(targets=[slug], pin_to_panel=false)` 取全文、已有 `sources` 与 **`base_sha`**；在不删除同伴内容的前提下融入对应小节并尾注 `[@<member_id>]`。
   - **② 填补缺口（`gap`）**：正好匹配现存 `gaps` 中的 `slug` → 直接以该完全一致的 `slug` 新建，闭合图谱断边。
   - **③ 新建并挂边**：全新概念 → 取小写英文短横线 `slug`，根据 `topology` 里的 `local_hubs` / `cross_cluster_bridges` 与云端现有节点在 `links` 挂 1–3 条关联边。
   - *批量提交同一目录/章节时，按 `sequence_hint` 先建枢纽页再提交分支概念页。*

## 3. `commit` 结构化 JSON 严苛契约
调用 `commit(raw=..., wiki_updates=[...], bounty=..., log_summary=...)` 时注意：
- **`wiki_updates` 每项字段**（YAML 与 `updated` 由服务端自动生成）：
  - `slug`（必填）：扁平概念名，不含 `wiki/` 或 `.md`
  - `tags`（必填，4–8 项）：中英文别名、简称与方程符号名
  - `links`（可选）：关联概念 `slug` 数组（正文里的 `[[slug]]` 也会被自动收进边表）
  - `sources`（可选）：已有 `raw/` 或 `library/` 路径（若本次同时传了 `raw`，服务端会自动追加新 `raw` 路径）
  - `citations`（可选）：标准化教材/论文出处（可从 `default_citation` 补全）
  - `markdown_body`（必填）：**纯中文 Markdown 正文，首行必须以 `# 中文标题` 开头；严禁在 `markdown_body` 顶部写 `---` YAML frontmatter**
  - `base_sha`（更新旧页必填）：来自 `read` 返回值；新建页省略
  - `allow_shrink`（默认 `false`）：旧页 >300 字时若非刻意精简，保持完整性防止触发防截断保护
- **悬赏联动**：问句笔记（`kind="question"`）或遇到未解疑问可附 `bounty: { action: "open", title, citation }`；若解决了悬赏墙问题则附 `bounty: { action: "solve", bounty_id: "Q-NNN" }`。

## 4. 确认预览后提交
按 [constitution.md](./constitution.md) §5 向用户展示预览清单（新建 3 行；合并额外附 3–5 行拟改小节摘要），用户确认后调用 `commit` 并附上返回的可点击 GitHub 原文与 Wiki 链接。

## 5. PDF 共享书架：流式上传与按需下载（0-Token 传输）
**禁止把 PDF 读入模型上下文转 base64！** 执行前请基于**当前正在加载的 `colib-librarian` Skill 所在目录**定位 `scripts/` 下的脚本（Antigravity 通常位于 `~/.gemini/config/plugins/colib/skills/colib-librarian/scripts/`，Codex 通常位于 `~/.codex/skills/colib-librarian/scripts/`，不要写死跨客户端路径）：
- **上传到网盘**：
  - Windows：`& "<SKILL_DIR>\scripts\upload.ps1" -FilePath "<pdf_path>" -Title "<book_title>"`
  - macOS / Linux：`bash "<SKILL_DIR>/scripts/upload.sh" "<pdf_path>" "<book_title>"`
- **按需下载到本地阅读**（先用 `locate(view="books")` 查 `book_slug`；边栏轻预览用 `dashboard(view="pdf", book_slug=..., page=...)`）：
  - Windows：`& "<SKILL_DIR>\scripts\download.ps1" -BookSlug "<book_slug>" -OutPath ".\<book_slug>.pdf"`
  - macOS / Linux：`bash "<SKILL_DIR>/scripts/download.sh" "<book_slug>" "./<book_slug>.pdf"`
