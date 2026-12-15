# CoLib 本地 `init` 无损适配流程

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
