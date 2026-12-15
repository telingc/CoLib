# CoLib 本地 `init` 拓扑测绘与无损适配流程

当用户要求“初始化 / init CoLib”，或首次上传本地笔记却在 `~/.colib/profiles/` 找不到匹配配置时执行（**严禁改动原笔记目录**）：

## Step 1：静默对齐云端规范（不切走看板）
1. 调用 `read(path="SCHEMA.md", pin_to_panel=false)` 与 `locate(view="books")` 获取当前库引证标准、规范及书架书名（若服务暂离线，可先基于本地目录完成测绘）。

## Step 2：只读目录扫描与拓扑测绘（严格控制上下文）
**只扫目录树与抽样少量代表笔记的标题/开头/双向链接**（切勿把大量全文读入上下文），提炼出局部笔记库的拓扑地图：
1. **体系与链接风格**：判断 Obsidian（`.obsidian/`、`[[wikilink]]`、`![[embed]]`）、普通分级目录还是扁平文件夹。
2. **知识簇划分（`clusters`）**：按主题/章节目录归纳各簇的：
   - `dir`（相对路径）与 `domain`（如 `electrostatics`）
   - `default_citation`（对照书架对齐为如 `《Griffiths 4e》Ch.2`）
   - `seed_tags`（该目录下每篇笔记应自动继承的中英文种子标签）
   - `local_hubs`（核心枢纽概念 slug，用于后续连边）与 `sequence_hint`（概念先后脉络）
3. **跨簇桥梁（`cross_cluster_bridges`）**：如数学基础目录指向物理章节的典型前置依赖。
4. **隐私与草稿边界**：识别 `.obsidian/**`、`.trash/**`、`Daily/**`、`Private/**`、`backup/**`、`#private`、`#wip`。
5. **PDF 书目位置**：定位本地课本/讲义目录 `pdf_dirs` 并统计数量（**仅在末尾客观列出数量，不主动催促上传**）。

## Step 3：一轮简明确认
向用户展示一份精简测绘确认单（1. 识别到的知识簇拓扑与默认出处；2. 排除的隐私/草稿边界；3. 标题/图片占位清洗策略；4. 本地 PDF 目录数量），用户回一句确认即可进入 Step 4（仅当有明显歧义的教材归属时多问一句）。

## Step 4：写入版本 2 本地适配器配置
1. 将映射结果写入 `~/.colib/profiles/<workspace_name>.json`（绝不写入原笔记目录）：
   ```json
   {
     "version": 2,
     "workspace_name": "<note-folder-name>",
     "root_dir": "<absolute-path-to-notes>",
     "note_style": "obsidian | folder-tree | flat",
     "topology": {
       "hierarchy": "subject -> chapter -> concept",
       "clusters": [
         {
           "dir": "Electrodynamics/Ch2-Electrostatics",
           "domain": "electrostatics",
           "default_citation": "《Griffiths 4e》Ch.2",
           "seed_tags": ["电动力学", "静电场", "electrostatics"],
           "local_hubs": ["electric-potential", "gauss-law"],
           "sequence_hint": ["coulomb-law", "gauss-law", "electric-potential"]
         }
       ],
       "link_style": "obsidian_wikilink",
       "cross_cluster_bridges": ["vector-calculus -> electrostatics"]
     },
     "exclude_globs": [".obsidian/**", ".trash/**", "**/Private/**", "**/Daily/**"],
     "title_source": "h1_then_filename",
     "transform": {
       "strip_tags": ["#private", "#wip"],
       "replace_local_embeds": "placeholder",
       "keep_local_files_readonly": true
     },
     "pdf_dirs": ["Textbooks/"]
   }
   ```
2. 检查 `~/.colib/credentials.json` 是否存在；若缺失则提示用户从分发包复制过来。
3. 简短汇报已生成的 profile 路径与拓扑摘要。
