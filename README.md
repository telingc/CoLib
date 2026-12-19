# CoLib · Collaborative Librarian

CoLib 帮学习小组把个人推导整理成可追溯的中文 Wiki。读者可以从概念页回到同伴原稿，对照课本，沿知识图谱继续读，或邀请同伴共同解答问题。

## 作为成员加入

1. **第一次加入**。打开管理员私发的邀请，核对站点和成员 ID，点 **Join now**。Windows 双击 `CoLib-Setup.exe`。Mac 安装后从「应用程序」打开 CoLib。选「使用邀请」，核对浏览器与安装器的配对码。
2. **加第二台电脑**。新电脑打开本站 `/join`，安装后选「已有账号」。在旧电脑看板右下角打开「我的设备 → 添加设备」，输入新机的 10 位配对码，核对平台并授权。回新机确认账号。两台电脑各有独立凭据，原设备保持登录。
3. **开始使用**。重启 Codex 或 Antigravity，在新对话里说「在标签页打开 CoLib 看板」。查资料无需初始化笔记目录。每台设备独立更新，更新后重启客户端。看板版本和本机插件版本分别提示，右下角「我的设备 → 更新日志」可以回看。

Apple Silicon Mac（macOS 13 及以上）双击 `CoLib-Setup.pkg`，安装后从「应用程序」打开 CoLib。Mac 包尚未通过 Apple Developer ID 签名和公证。若系统阻止打开，改用下载页的通用 ZIP。需要 Python 3.9+，在解压目录执行 `sh install.sh --add-device` 添加设备，首次加入或日常更新用 `sh install.sh`。Linux 同样可用。

[安装与排查](src/client/START-HERE.md) · [Agent 使用手册](AGENT_GUIDE.md) · [界面与实现](DESIGN.md)

## 可以这样用

- 「帮我查电势零点，对比同学的推导，并标出各自的出处。」
- 「带我在探索地图找到边界条件，看看还有什么缺口。」
- 「找一本电磁学讲义，打开第 12 页。」
- 在笔记目录说「初始化 CoLib」。本机选稿自动勾选常规笔记，少量存疑项由 Agent 复核。可以全选、搜索后全选、拖动复选框或按住 Shift 连选。初始化不会上传，原文件只读。
- 留下一句疑问也可以。学习日期优先沿用原稿，无法确定时默认今天（UTC），可以逐篇或整批修改。点「开始整理」后，本机核验选中原稿，Agent 只写中文 Wiki。原文和 Wiki 同步至个人待确认区。
- 「把这两页手写笔记转成 Markdown，先给我逐页核对。」Agent 标出不确定的符号和步骤。对照原件，确认后保存 Markdown，是否投稿由作者决定。
- 「我又改了上次那份笔记，先看差异。」作者可以追加修订，原始笔记按版本切换。旧文和旧引证保留，同一篇笔记只计算一次学习日。
- 「看看这份解答能否解决悬赏，列出还需验证的假设。」

从看板右上角进入「我的笔记」，也能直接上传 Markdown 或粘贴一句话。点「开始整理」，本机 Agent 会新建或补充中文 Wiki。等你确认后，原稿和 Wiki 一起共享。发布后可对照版本、检查引用、撤回并恢复。撤回不会清除 Git 历史、备份或共编记录。

在「我的笔记 → 待确认」可取消投稿、提出修改意见、对照上一版或确认发布。独立新笔记每批最多 50 篇，修订、更新已有 Wiki 和手写转写需单独确认。默认每位成员每小时可写入 60 次。如果余量不足，可以先选最早的几篇，其余留在待确认区。在「待确认」直接勾选后确认，看到「服务器已接收」就能关页，重开可查进度或停止后续。未完成的笔记仍需本人核对。

本机选稿时只整理当前筛选结果中勾选的原稿。退出后可以说「继续整理 CoLib」。手动输入的新稿在宿主允许时本地暂存 7 天。上传 PDF 需保持页面打开，中断后先查馆藏再补选文件。阅读时选中文字可点「解释选段」。

完整选稿使用本机 Python 3.9+ 和安装器注册的 `colib_local`。它通过标准输入输出提供本机标签页，不监听端口。候选标题、理由和进度保存在 `~/.colib/workbench/`，正文按需只读。云端服务不接收候选清单。没有本机工具但宿主支持 WebMCP 时可使用临时选稿，关闭页面后不保留。仅支持普通 MCP 的宿主可在「我的笔记」手动选文件。

查库默认保持当前视图，只追溯原稿和已有引文。要核对教材原页时请明确指出书名或页码。成员也可在图书馆点「上传 PDF」，直接选择文件。

在「我的设备 → 看板在线时长」可以选择开启个人统计，默认关闭。只有看板可见、连接正常的时段计时，多个设备重叠时只算一次。按 UTC 日汇总，记录可暂停、清除，不影响投稿热力图。

需要展示内容时，可以说「在 CoLib 标签页里打开这篇笔记」。支持原生入口的 Codex 提供对话和全局入口，位置由宿主决定。已打开的看板可接收展示请求，回到标签页后检查更新，右上角可手动刷新或查看通知。较早的消息可在通知底部点「查看更多通知」。Antigravity 仍支持侧栏。

悬赏可直接输入或导入 Markdown，支持公式、表格和 Wiki 链接。多人可接榜。提交方案后，发榜人可反复请求补充，也可采纳多份不同解法。Agent 提供评阅意见，发榜人决定是否采纳。采纳后默认保持开放，发榜人可在有采纳结果后归档。作答者首次从通知进入采纳详情会看到礼花。奖励按人线下兑现，可选择首位、前两位、所有获采纳者或所有提交者。

`locate` 查概念、书籍、悬赏、同伴和使用手册，`read` 核对正文和来源，`dashboard` 与 `explore` 打开交互视图。服务端用 Rust、SQLite FTS5 和 Git 维护索引、写入与版本，不调用大模型。推理、排版与悬赏验收由成员使用的 Agent 处理。选择客户端和模型时请考虑笔记隐私。

`raw/` 保存正在分享的原稿，每次修订都追加新版本。作者能预览并撤回整份笔记，已撤回版本保存在服务端个人区。`wiki/` 保存扁平中文概念页，已有页更新需要最新 `base_sha`。`bounties/` 按题号存放可选 Markdown 题面。`library/books/` 保存书目，PDF 原件单独存储，阅读时按需切片。代码仓库和学习资料仓库分开维护。

## 自建服务

一个小组只需一份服务和一个数据目录。可以先在一台电脑试用，再把同一套数据迁到 Linux 服务器。单机运行不要求 GitHub、Pages、模型接口或发布签名。成员在自己的 Codex 或 Antigravity 中完成推理，模型和客户端的数据处理约定由成员自行选择。

### 1. 构建或取用二进制

有 Linux x86-64 构建产物的团队可以取对应标签下的 `colib-linux-x86_64`，解压后给 `colib` 执行权限，运行机器需要 Git。从源码构建需 Rust stable、Git、Node.js 24 和 npm，Windows 使用 MSVC x64 开发者终端。在代码仓库根目录运行下列命令。面板、Pages、下载页和手写核对页都编入二进制，改前端后先重新打包。

```sh
npm --prefix web ci
npm --prefix web run typecheck
npm --prefix web run build
cargo test --locked
cargo build --release --locked
```

### 2. 在空目录启动

以下命令假设在仓库根目录启动首次试用，使用默认的 `./data`。如果已经有正式库，请先阅读 [生产部署与备份](deploy/SELF-HOST.md)，不要对已有资料重复执行首次配置。使用下载的二进制时把命令路径改为 `./colib`。

```sh
./target/release/colib member add owner --admin
./target/release/colib init-vault
./target/release/colib serve
```

第一条命令只显示一次管理员凭据。在私人终端执行并立即妥善保存。第二条命令创建独立的 Markdown 与 Git 资料库。第三条命令开始监听，保持这个终端运行。

- 打开 [本机健康检查](http://127.0.0.1:3456/health) 查看 `status`、服务版本 `version` 和本机组件目标版本 `client_version`。这不能证明 Git 推送成功，首次投稿后还需核对回执。
- 管理员从 [本机通用 ZIP](http://127.0.0.1:3456/install/CoLib.zip) 下载安装包。解压后在 Windows 打开 `Install-CoLib.cmd`，macOS 或 Linux 用 Python 3.9+ 运行 `sh install.sh`。在隐藏输入框填自己的凭据，勿粘贴到聊天或命令行。重启客户端，在新对话说「在标签页打开 CoLib 看板」。
- 本机地址只有这台电脑能访问。给同伴分发前先完成 [HTTPS 部署](deploy/SELF-HOST.md)，并从正式站点重新配置管理员连接。下载页和安装器使用服务配置的 `COLIB_PUBLIC_URL`。

### 3. 邀请成员

管理员在看板右下角的「成员管理」操作，也可以在服务所在目录用下列命令。把生成的链接私下交给本人，每条链接 24 小时内可激活一次。

| 目标 | 操作 | 对旧设备的影响 |
| --- | --- | --- |
| 首次邀请普通成员 | `colib member invite xavier` | 创建待激活邀请 |
| 本人添加另一台电脑 | 新机选「已有账号」，旧机点「我的设备 → 添加设备」 | 保持登录 |
| 所有旧电脑都不可用 | `colib member reinvite xavier` | 新链接激活后旧设备才失效 |
| 停用成员 | `colib member revoke xavier` | 立即停用全部设备 |
| 恢复已停用成员 | `colib member reinvite xavier --restore` | 需重新激活 |

未配置站点签名包时，下载页提供通用 ZIP。按 [发布与回滚](deploy/RELEASE.md) 配置签名包后，Windows 和 Apple Silicon Mac 可安装图形程序并选择自动检查本机组件。安装器本体升级见 [客户端说明](src/client/START-HERE.md)。

### 4. 验证与演练

- 在仓库根目录运行 `cargo build --locked`，再用 `python tests/bootstrap.py -v` 在临时目录验证首次自建、初始提交失败重试、管理员接入和通用包安装。无需真实账号。Windows 还可双击 [Xavier 演练](scripts/Xavier-Lab.cmd) 试用独立看板、浏览器配对和升级。
- `npm --prefix web run test:ui` 用 Chrome 验证交互。`npm --prefix web run test:review` 用合成样稿验证核对页面与文件导出。`cargo build --locked` 后运行 `npm --prefix web run test:transport` 可在回环地址测试安装包下载、邀请重试、上传、刷新和归档。
- 前端构建后运行 `npm --prefix web run demo:board` 和 `npm --prefix web run demo:bounties`，在 `out/` 生成看板和悬赏离线演示。前者可模拟同伴改稿、提交通知与断线恢复，后者演示接榜、提交、采纳和首次打开通知的礼花。
- 有 Chrome 和 Python 3 时，运行 `npm --prefix web run demo:review`。打开 `out/guides/CoLib-handwriting-example.html`，点击「待核」，逐页核对模拟电势推导中的负号和幂次。演示全部使用合成数据。测试、配置和素材来源见 [DESIGN.md](DESIGN.md)。
