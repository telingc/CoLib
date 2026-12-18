# 投稿、合并与 PDF 操作

沿用 [团队宪章](./constitution.md)。用户只要求润色或检查时，停在本地草稿。严禁直接编辑原稿、远端仓库或 SQLite。

## 1. 确认范围与隐私

- 匹配 `~/.colib/profiles/` 下 `root_dir` 与当前文件的实际路径，优先最深的匹配根。缺配置按 [初始化流程](./init-workflow.md) 处理。先检查 `exclude_globs`，再在本地检查 `transform.strip_tags`、私有块、凭据、个人信息和未授权材料。命中时停下该文件，只说明原因。不要把敏感片段传给检索或共享库。
- 对由程序维护的笔记库，先看匹配 profile 的 `workflow.sources`、`generated`、`ownership` 与引用规则。命中输出目录、聚合页、导航或缓存时，回溯到已确认的输入，不能把同一内容投稿两次。构建配置变化、一个输出对应多份原稿、只有 Notebook、TeX 或数据库且没有经用户确认的 Markdown 源时，先按[本地适配](./init-workflow.md)澄清边界。未经批准不运行程序、不自动转换或投稿。
- 准备两份独立文本。`raw.content` 保留原语言、公式、脚注与完整演算；不默删、不翻译、不用摘要替代。若本地嵌图会泄漏路径或缺少附件，先列出问题，待用户明确选择分享副本或跳过。Wiki 可用中文描述已核实的图意，不能谎称附件已上传。
- 主题簇的 `seed_tags`、`local_hubs`、`default_citation` 仅是候选提示。不要把目录名自动变成权威引证。

- 批量前在本机检查相对图片、`![[嵌入]]`、`file://`、绝对路径、缺失附件与依赖程序生成的内容。逐份记录可分享、需补附件或暂缓，给出计数与原因。不要跳过缺页后声称全部成功。保留原文中的教材线索，默认不打开 PDF、不查书架、不做 OCR。只有用户明确要求核对教材原文时才对指定范围补证。

## 看板交给 Agent 的任务

收到「继续 CoLib 本机整理任务」时，使用所给 batch 和本机 colib_local 工具，不再扫描全库或询问用户选哪些。没有任务、设备不匹配或授权不明时停止。不得直接编辑选稿数据库或代用 app_local、app_notes。聊天中的文字不能代替真实选稿状态。

1. 用 `organize(action="next",batch=...)` 领取一篇。idle 表示没有排队项，paused 停止，busy 保留已有任务，不要重复启动。原文件有变化时跳过并继续。核对返回的 scope 与当前账号 upload 章的 import_scope、workspace 与本机来源一致。只读返回的 path，在当前授权根内核对 SHA-256，使用返回的 date 和 request 作为 raw.note_date 与 request_id。缺失、隐私、附件或转写问题不能自行补造。若已有 previous，核对最新原稿，按修订流程处理。
2. 用 `notes(action="status",request_ids=[request])` 先查回执。已 pending 或 saved 时不重复提交。查库并完成去重和中文 Wiki 整理。已关联页面冲突时等待上一项处理。发送前用 `organize(action="check",batch=...,id=...,lease=...)` 复核原稿，只有 authorized 才执行 `notes(action="prepare",request_id=request,operation="publish",request={raw,wiki_updates},reason=...)`。此授权只涵盖该项的本人私有草稿。
3. 收到回执后用 `organize(action="done",batch=...,id=...,lease=...)` 让本机看板核对。失败时用相同参数的 failed 加简短 message，勿贴私密内容。暂停或待确认区满时结束当前轮，不忙等。其余继续 next 直到 idle。看板自动更新，不为每篇再开标签页，不另写报告。只报告数量和需处理项，绝不代点发布。
4. 当成员点「交给 Agent 修改」，用 `notes(action="get",draft_id=...)` 检查 edit.ticket 与消息中的票据一致。只按 edit.feedback 调整 Wiki，逐字段完整保留原有 request.raw。用 `notes(action="prepare",draft_id=...,edit_ticket=...,request=完整新版)` 保存。不传新 request_id，不覆盖原稿，不再建平行草稿。票据失效或已处理时停止，不能绕过确认。成员可以再次反馈。新建议与上一版由看板展示。

## 从本地候选到本人确认

1. 先在本机核对内容。默认优先选成员自己的解释、完整演算、错误分析、不同解法、未解决的问题或有理由的猜想。排除速记小卡片、孤立公式、背诵问答、纯摘抄、目录索引和程序输出。短而重要的一个反例值得保留，篇幅不能代替判断。只要求检查或润色时停在本地。
2. 初始化与筛选按 init 章在本机看板给出篇名和理由，注明准备同步到服务器的个人待确认区。已明确指定稿件和同步范围可继续。尚未获准时不要上传完整目录、潜在候选或原文。草稿只在本人设备间可见，服务端不做 AI 筛选。
3. 先 `notes(action="list")` 和 `read(...,pin_to_panel=false)` 去重。用 `notes(action="prepare",operation="publish",request={raw,wiki_updates},reason="说明保留这篇的理由",request_id="稳定请求号")`。只做原稿、只合并 Wiki 时省略另一项。一次一篇，不夹带悬赏。每个账号最多保留 50 项待确认内容，分小批准备，重叠页面应等前一项确认后再读再合并。
4. `status="pending"` 仅表示待确认。多份互不冲突的普通新稿，可提示成员在「待确认 → 批量核对」逐一勾选。修订、合并、手写稿和撤回分别核对。用当前标签页 `show_colib(view="notebook",draft_id=...)` 展示，宿主未提供时用 `dashboard(view="notebook",draft_id=...)`。成员暂停跟随或正在编辑时保持原页。没有界面的宿主提示从看板右上角「我的笔记 → 待确认」查看。不要使用浏览器或 `app_*` 代为确认。
5. 本人确认后用 `notes(action="status",draft_id=...)` 或请求号查实际回执。只报告已经确认的结果。如果本人改过草稿，以新版回执为准。冲突时先读最新原文与差异，重新准备。不要改用老接口绕过确认。

### 撤回、恢复和协作

用 `notes(action="list")` 只列本人的笔记，`notes(action="get",target="本人完整 raw 路径")` 查版本和引用。存在同名笔记时请本人选定。撤回用 `notes(action="prepare",operation="withdraw",target=...)`，恢复用 `operation="restore"`。交给上面同一确认界面，不调用管理员回滚。逐项解释 `impact.pages` 的下架、保留和恢复情况。撤回会涉及全部版本，不移除 Git 历史、备份和同伴已引用的段落。共编页可以单独提出修改建议，不得把其他成员的版本或署名改成自己的。

## 按日期全量上传

「全量上传」默认导入当前笔记库中经核实可共享的历史原稿。先完成缺少的本机初始化，调用已安装 Skill 的 `scripts/inspect-notes.py <根目录> --plan`。若有 `next_offset`，用 `--offset <next_offset>` 取完所有页。若 `limited=true`，分目录补查并全局排序。旧助手不支持时按相同规则在本机生成清单。先核对 `notes` 工具 `request.raw` 支持 `note_date`，缺失时请成员重新连接 CoLib 并在新对话继续，禁止把整批旧稿默认为今天。

1. 以作者明确的写作或上课日为准。先用经核实的项目规则，其次检查 YAML 的 `note_date`、`date`、`created`、文件名与目录、正文开头明确标注的日期。带时区的时间保留作者写下的日历日。只认完整年月日，禁止猜测月份、用修改时间、复制时间或上传日补缺。缺失、冲突、无效、晚于 UTC 今天的暂缓。把能依据项目约定解决的歧义自行核实。
2. 在本机按日期升序、同日按课程顺序或相对路径排序。对照原文哈希、已有回执和库内来源，去重并跳过已成功的原稿。汇总一次日期范围、每月数量、首尾样例、拟新建与合并范围、排除及暂缓原因。用户选定同步范围后无需在对话反复追问，发布在看板由本人确认。只有新增范围、稿件发生变化或实质分歧才单独暂缓。
3. 每次一份原稿，使用 `raw.note_date` 传 `YYYY-MM-DD`，与相关 Wiki 一起串行准备待确认项。同一概念合并前重读。保留原文及已有引文，使用 `{{colib:raw-citation}}`，不手填归档路径、引证日期或 Wiki 的 `updated`。正文没引用教材就留空，不读 PDF。
4. 在本机 `~/.colib/imports/<profile_key>/` 按成员和站点分开保存最小进度。提交前记相对路径、内容哈希、原日期及稳定 `request_id`，成功后补 `raw_path`、Wiki 路径和提交号。不存正文、凭据或本机绝对路径。恢复时先查未决回执。原文、日期或目标变化先核实，禁止用新编号盲重传。
5. 核对回执 `note_date`、归档路径中的年份与日期。遇 `note_date_conflict` 表示相同原稿已经在另一日归档，原件保持不变，列出待核对。`invalid_note_date` 先核实来源。遇 `rate_limited` 保存进度，按 `retry_after_seconds` 等待后从未完成项继续，不轮询刷写。若宿主中断可说「继续上次的 CoLib 全量上传」。最后区分已写入、已跳过、待核对和失败的篇数。

### 本机续传记录

取本次 `locate(view="guide",section="upload")` 返回的 `structuredContent.import_scope`。它标识当前站点和成员，不能代替授权，不需要打开凭据文件。新版助手把进度单独存在 `~/.colib/imports/<profile_key>/`。以下命令由 Agent 执行，无需成员手填。旧版工具缺少参数或没有范围标识时，沿用上文的最小手工记录，不能把一个站点的进度挪给另一个。

1. `selection.suggestion` 为 `consider` 时优先阅读本机原文，`review` 需辨认内容，`hold` 默认跳过。信号只用于初筛，严禁自动发布。只有作者点名选择某一张卡片时才对该篇使用 `--include-card`。
2. 在 `scripts/inspect-notes.py <根目录> --plan` 后加 `--scope <import_scope>`。先看全部 `flags` 和 `limited`。`import.state` 中 `saved` 可跳过，`pending` 先查回执，`changed` 比较上版，`possible_copy` 核对是否移动或重名，`check_date` 核实日期变化。`new` 只代表本机没记录，新电脑和历史投稿需结合共享库来源判断。
3. 当本机有旧回执时，用 `notes(action="status",request_ids=[...])` 每批核对最多 100 个。结果 `withdrawn` 才用下述脚本、同一根目录和范围加 `--withdrawn <请求编号>`，跳过该稿。恢复后结果 `saved` 且已核对原回执时才用 `--restored <请求编号>`。服务器返回 `pending` 时用 `drafts` 的编号打开已有预览，`discarded` 表示已丢弃，`unknown` 先查原稿与账号。禁止静默重发撤回稿。
4. 选定同步范围后，每篇提交前用 `scripts/inspect-notes.py <根目录> --scope <范围> --begin <计划里的相对路径> --sha256 <计划中的哈希>`。只有 `prepared` 表示可首次发送，使用返回的 `request_id`。修订另加 `--revision-of <本人最新版>`。同一路径确已换成另一篇时才用 `--as-new`。预览过的文件发生变化须先列明差异。
5. 仅当看板确认成功且取回真实回执后，用同一脚本和根目录、范围加 `--finish <请求编号> --raw-path <回执中的原稿路径>`。如有提交号附 `--commit-hash <提交号>`，每个概念页附 `--wiki-path <路径>`。数据来自回执，不猜路径。原件中途又改过时下次计划仍会提示变化。
6. 超时或未查到回执时保留 `pending`，不要换号。先核实远端回执和实际写入。只有确认已拒绝且未写入时用 `--failed <请求编号>` 结束这次准备，再修正内容。记录丢失或损坏时先核对远端，不删除记录、不盲目重传。

## 修订已发布的原稿

- 先判明意图。只改共享 Wiki 时用 `wiki_updates` 和 `base_sha`，不附带原稿。新的一篇同题演算仍是独立投稿。只有作者确认是同一篇笔记的新版，才关联上次回执中的 `raw_path`。本机同名、同标题、同一节都不足以证明。
- `read(targets=[上版路径], pin_to_panel=false)` 核对署名、正文、日期与 `raw_revision`。有 `latest_raw` 就再读该路径，用它与本机待改内容比较。若另一台电脑已修订，保留对方改动并预览冲突。确认后提交完整新版 `raw.content` 和 `raw.revision_of`，值为刚读过的最后一版路径。沿用原日期，可省略 `note_date`。不手写版本号、文件名或 YAML。其他人的原稿不能修订。
- 用户只想打磨本机文档时不投稿。手写初稿和手写稿修订按 [手写核对](./handwriting.md) 做完本人核对，保留 `kind="handwritten"`。转写稿默认只在本机。
- 预览正文差异、哪些结论变化、哪些 Wiki 需要一同更新。每篇关联 Wiki 更新都重读后带 `base_sha`，保留旧引文，修订处使用 `{{colib:raw-citation}}`。成功后记录回执的实际路径和 `raw_revision.number`。首稿日期保留，不重复计入学习日。
- `raw_revision_conflict` 时从上次路径重读到最新版再合并。`invalid_revision` 或 `permission_denied` 核对成员与来源。不能去掉 `revision_of` 硬发成新稿。旧服务不识别该字段时先停止，保留草稿。

## 2. 决定落点

1. 提取核心概念并调 `locate(queries=[...])`。检查 `hits` 的定义、入边、出边和 `gaps`。同一个概念优先合并，区分相同词名但适用域不同的概念。
2. 已有页调 `read(targets=[slug], pin_to_panel=false)`，保存本轮 `items[].base_sha`、完整 `markdown`、`tags`、`links`、`citations` 和 `sources[].path`。将新证据放入对应小节，保留原有来源和合理分歧。提交的是整页。
3. 现有缺口且语义吻合时沿用缺口 slug。全新页选择扁平小写英文短横线 slug。只连真实先修或相邻概念，正文可写 `[[electric-potential|电势]]`。刻意留缺口时，在正文用简短的中文术语作为显示别名，例如 `[[green-function|格林函数]]`。在预览中说明缺什么，保留原 slug 方便后续补页。禁止把原稿路径或教材名写成 Wiki 边。
4. 一篇原稿可支持多个紧密相关的概念。每个 slug 在同一请求只出现一次。服务端会把本次原稿追加到每个目标页，无关稿件必须分开提交。批量按依赖顺序逐份核验回执，共用同一页时以后一次读取的新哈希为准。

## 3. 形成可提交的内容

原稿传 `title`、`content`，可选 `kind`（`note`、`question`、`insight` 或已核对的 `handwritten`）和 `note_date`。历史稿必填核实过的原稿日期。日常投稿省略日期时采用 UTC 当天。身份、目录及重名后缀由服务端确定。`kind="question"` 本身不会发布悬赏。

每项 `wiki_updates` 均检查以下内容。

- `slug` 不带 `wiki/` 和 `.md`。`tags` 提供 4–8 个去重的中英别名、缩写或检索词。`links` 为相关 slug 数组。`sources` 填已有原稿或馆藏相对路径，沿用已有来源，不预填本次尚未生成的文件名。
- `citations` 沿用已有引证。原稿所引需注明转引。没有教材或论文出处就用 `[]`，无需另找 PDF。`markdown_body` 从 `# 中文标题` 开始，写完整中文 Markdown。不要拼接 YAML、`title`、`updated` 或 `contributors`。首段给物理图像与适用前提，核心小节给符号、公式和关键推导，随后给自检、边界或反例。按实际需要删去空节。
- 本次同时提交 `raw` 且工具描述支持 `{{colib:raw-citation}}` 时，将这个完整标记放在相应论断之后。服务端会替换为 `[@成员, YYYY-MM-DD · raw/...]`。已有同伴引证照原路径保留。旧服务端未声明此能力时，先用已核实的来源或明确标注本次原稿见 sources，禁止猜路径。仅更新 Wiki 时不得使用这个标记。
- 已有页必须附本轮 `base_sha`。新建页省略。默认 `allow_shrink=false`。旧正文超过 300 个字符且新文少于原长度的 65% 时会被拒绝，先排查截断。只有用户明确批准该精简方案才可开启例外。

以下是新建示意，示例无已核实教材，不填虚构出处。实际提交需替换为本次用户原文与经过核验的推导。

```json
{
  "action": "prepare",
  "request_id": "potential-reference-example-001",
  "request": {
    "raw": {
      "title": "电势零点",
      "kind": "note",
      "content": "Adding a constant to the potential leaves its gradient unchanged."
    },
    "wiki_updates": [{
      "slug": "potential-reference",
      "tags": ["电势零点", "参考电势", "potential reference", "electric potential"],
      "links": ["electric-potential"],
      "sources": [],
      "citations": [],
      "markdown_body": "# 电势零点\n\n静电场中，改变零点会给整个区域的[[electric-potential|电势]]加上同一常数，不改变电场。{{colib:raw-citation}}\n\n## 验证\n\n令 $V'=V+C$，其中 $C$ 与位置无关，则 $-\\nabla V'=-\\nabla V$。两点电势之差也保持不变。"
    }]
  },
  "reason": "作者说明了电势零点的选取，并给出梯度验证。"
}
```

## 4. 确认、提交与异常恢复

1. 按 [宪章 §5](./constitution.md) 汇总本次范围。涉及悬赏时遵循 [悬赏协作](./bounty-review.md)。上传解答页后如获授权，重读最新题面与已保存的解答，再单独提交方案。发榜人在详情中亲自采纳和归档。
2. 为每笔已确认的逻辑写入生成独立 `request_id`（建议 UUID，1–128 位 ASCII 字母数字或 `._-:`）。准备原稿或 Wiki 时把编号放在 `notes` 顶层，`raw` 和 `wiki_updates` 放进 `request`。同一请求超时保留原编号和原参数。正文或目标改变必须用新编号。检查 `isError`、`member_id`、`raw_path`、`wiki_pages[].path`、`bounty_id` 与 `commit_hash`。按实际回执给链接和未完成项。当回执中有 `sync_pending=true`，说明已保存在服务器但 Git 远端待同步。告知本人并暂停后续批量操作，不重复提交。
3. `conflict` 时重读最新整页，对照旧稿与拟稿逐节合并，用新 `base_sha`。禁止只换哈希强行覆盖。出现新分歧或实质变更，重新展示差异。缺来源先核对路径，不能删掉有效溯源来绕过校验。
4. 断线、超时或 Git 同步报错时，先查 `locate(view="receipt", request_id="原编号")`。查到本人回执就复用。未找到时再核对目标页、原稿链接和悬赏。相同成员、标题、类型、正文出现 `raw_reused=true` 时沿用旧路径，不当作新增。同名异稿先核实是否是同一篇的修订。若无法确认是否已落盘，明确报告状态未知，禁止盲目重试产生重复投稿。

## 5. PDF 传输与预览

优先解释手动入口。用户在图书馆点「上传 PDF」，多选或拖入，核对书名、类别后确认。遇到同名资料原件会保留，改名后只重试失败行。宿主不能选文件或直传时选「在独立页面上传」，重新选择文件。一次性链接和上传授权不能复制进聊天。

成员明确要求 Agent 代传或下载时，从正在加载的 Skill 定位 `scripts/`。不要回显凭据、输出含令牌的命令、转录整本 PDF 或把文件转为 base64。先核对共享授权、书名与版次。上传前用 `locate(view="books", queries=["书名关键词"])` 检查重名。相同书名或文件名生成的编号可能相同，换版时先确认是替换原书还是另存新版本。多门课程的同名讲义在标题中写清课程、学期和讲次。上传后用实际回执的编号查 `locate(view="books", queries=["实际编号"])` 核对 `id`、类型与页数。下载前选择未占用的目标路径，核实脚本成功且文件可读。页预览用 `dashboard(view="pdf", book_slug=..., page=...)`，页号从 1 起算。

明确资料类别时填写 `kind`。教材或专著用 `book`，讲义或课件用 `lecture`，论文用 `paper`，其他资料用 `other`。如果无法确定，省略这个参数。每个请求只传一份文件，多份书目可一次性确认清单，按清单逐份核实回执，跳过结果未知的重复项。下面是讲义的示例。

```powershell
& "<SKILL_DIR>\scripts\upload.ps1" -FilePath "<pdf_path>" -Title "<book_title>" -Kind lecture
& "<SKILL_DIR>\scripts\download.ps1" -BookSlug "<book_slug>" -OutPath ".\<book_slug>.pdf"
```

```bash
bash "<SKILL_DIR>/scripts/upload.sh" "<pdf_path>" "<book_title>" lecture
bash "<SKILL_DIR>/scripts/download.sh" "<book_slug>" "./<book_slug>.pdf"
```
