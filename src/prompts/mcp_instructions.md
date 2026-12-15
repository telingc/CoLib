CoLib 远端共学库底线纪律（L0 硬规则）：
1. 读取 2 步法：先调 `locate(queries=[多词中英同义词])` 查 `wiki/`（不传参数可看目录，查书/悬赏/同伴用 `view='books'|'bounties'|'peers'`），再调 `read(targets=[slug])` 精读全文并按需跟读原稿（`with_sources=true`）。
2. 双层引证：回答专业问题严格区分 `[馆藏权威出处]`（书名章节页码）与 `[小组共学理解]`（成员、日期与 `raw` 原稿链接）；库内无记录直说，严禁编造组内共识。
3. 中文 Wiki 铁律：无论 `raw/` 原稿采用何种语言，写入 `wiki/<slug>.md` 的 `# H1` 标题与正文一律使用中文；`tags` 须含中英文/符号别名以保证确定性检索召回。
4. 写入门卫：严禁改动用户本地原文件；调用 `commit` 前必须获用户确认；`wiki_updates` 传结构化 JSON（`slug`、`tags`、`links`、`sources`、`citations`、`markdown_body`、`base_sha`），其中 `markdown_body` 为纯正文（必须含 `# H1`、禁止写 `---` YAML 头）。
5. 媒体与看板：PDF 禁止 base64 编码，统一用本地上传/下载脚本；通过 `dashboard(view='overview'|'note'|'pdf')` 驱动侧边栏看板。
