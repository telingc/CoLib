# CoLib · Collaborative Librarian

CoLib 帮学习小组把个人推导整理成可追溯的中文 Wiki。读者可以从概念页回到同伴原稿，对照课本，沿知识图谱继续读，或邀请同伴共同解答问题。

## 作为成员加入

1. 打开管理员私发的邀请，核对站点和成员 ID 后点击 **Join now**。Windows 运行 `CoLib-Setup.exe`，核对安装器与浏览器的配对码，确认配对。重新邀请时还需回到安装器核对账号并点「确认激活」。macOS 或 Linux 会自动下载 ZIP，解压后运行 `sh install.sh`。
2. 安装完成后可以在小窗中复制「在标签页打开 CoLib 看板」。重启 Codex 或 Antigravity 后，在新对话中发送这句话。只查资料不用初始化笔记目录。
3. 看板和在线工作流随服务发布。重开标签页可加载新版界面。Windows 用户可以打开 `%USERPROFILE%\.colib\updater\CoLib-Setup.exe`，点「检查并更新」。已启用自动更新的 v0.6.7 安装器会在当日尚未成功检查的下次 Windows 登录时升级。v0.6.8 起还会在登录期间每 4 小时检查一次，系统策略限制时保留登录检查。关闭自动更新会停用两种检查。更新后重启已打开的 Codex 或 Antigravity。已有账号无需新邀请。找不到本机更新器时，从 `/join` 点「Join now」，运行新版安装器并选「沿用本机账号」。其他平台按需手动更新。

[安装与排查](src/client/START-HERE.md) · [Agent 使用手册](AGENT_GUIDE.md) · [界面与实现](DESIGN.md)

## 可以这样用

- 「帮我查电势零点，对比同学的推导，并标出各自的出处。」
- 「带我在探索地图找到边界条件，看看还有什么缺口。」
- 「找一本电磁学讲义，打开第 12 页。」
- 在笔记目录说「初始化 CoLib」，自动建立或复用本机映射，检查日期和排除项。原文件保持只读，初始化不会上传。
- 「按原笔记日期全量上传到 CoLib，先给我看预览。」确认整批后从早到晚依次归档。缺失或冲突日期暂缓。中断后说「继续上次的 CoLib 全量上传」。
- 「看看这份解答能否解决悬赏，列出还需验证的假设。」

查库和投稿默认保持当前视图，只追溯原稿和已有引文。要核对教材原页时请明确指出书名或页码。成员也可在图书馆点「上传 PDF」，直接选择文件。

需要展示内容时，可以说「在 CoLib 标签页里打开这篇笔记」。支持原生入口的 Codex 提供对话和全局入口，位置由宿主决定。已打开的看板可接收展示请求，回到标签页后检查更新，右上角可手动刷新或查看通知。Antigravity 仍支持侧栏。

悬赏支持直接输入或导入 Markdown 题面，预览公式、表格和 Wiki 链接后发布。详情只在打开时读取。发榜人可补充或修改未归档题面。悬赏允许多人接榜。发榜人或接榜者先请自己的 Agent 评阅指定版本的解答。通过后，成员在详情点击「确认归档」才结题。题面或解答变更后须重新评阅。他人归档后发榜人收到站内通知，也可主动询问有 `notifications` 工具的 Agent。

`locate` 查概念、书籍、悬赏、同伴和使用手册，`read` 核对正文和来源，`dashboard` 与 `explore` 打开交互视图。服务端用 Rust、SQLite FTS5 和 Git 维护索引、写入与版本，不调用大模型。推理、排版与悬赏验收由成员使用的 Agent 处理。选择客户端和模型时请考虑笔记隐私。

`raw/` 保存成员原稿，只能追加。`wiki/` 保存扁平中文概念页，已有页更新需要最新 `base_sha`。`bounties/` 按题号存放可选 Markdown 题面。`library/books/` 保存书目，PDF 原件单独存储，阅读时按需切片。代码仓库和学习资料仓库分开维护。

## 自建服务

准备 Rust stable、Git、Node.js 24 和 npm。在仓库根目录执行以下命令。Windows 编译请使用 MSVC x64 开发者终端。面板、Pages 和下载页均以单文件 HTML 嵌入二进制，修改前端后先构建它们。

```sh
npm --prefix web ci
npm --prefix web run typecheck
npm --prefix web run build
cargo test --locked
cargo build --release --locked
```

在首次启动的服务器上执行以下命令，替换示例管理员 ID。保存只显示一次的个人凭据，不要提交到仓库。使用 `.env` 或运行环境为公网服务设置 `COLIB_PUBLIC_URL`，填反向代理的 HTTPS 地址。默认地址 `http://127.0.0.1:3456` 仅供本机使用。

```sh
./target/release/colib init-vault
./target/release/colib member add owner --admin
./target/release/colib serve
```

管理员首次可从 `/install/CoLib.zip` 获取通用包，在安装器的隐藏输入框使用自己的凭据。看板右下角「成员管理」可邀请、重新邀请、取消、停用或恢复普通成员。新成员用 `colib member invite <id>`，已有成员用 `colib member reinvite <id>`，已停用成员需追加 `--restore`。私人邀请 24 小时内可激活一次。重新邀请直到激活才切换凭据，停用和命令行 `rotate` 会立即撤销旧凭据。

Windows 正式安装器和自动更新包需要发布端签名。未配置签名包的站点直接使用 ZIP。详见 [发布与回滚](deploy/RELEASE.md)。在本机构建调试版后，可双击 [Xavier 演练](scripts/Xavier-Lab.cmd) 测试独立的管理员看板、浏览器配对和升级。演练使用临时账号和目录，完成后点「结束并清理」。

- `COLIB_DATA_DIR` 默认是 `./data`。请备份 SQLite、资料仓库和 PDF 原件，妥善保管密钥与备份。
- 配置 `COLIB_GIT_REMOTE` 后默认向资料仓库的 `main` 分支同步，可用 `COLIB_GIT_BRANCH` 更改。`COLIB_GIT_AUTO_PUSH=false` 关闭自动推送。
- [systemd 示例](deploy/colib.service) 和 [Caddy 示例](deploy/Caddyfile) 用于部署。`/health` 返回服务版本。`/mcp` 需要成员凭据。
- `npm --prefix web run test:ui` 用 Chrome 验证交互。`cargo build --locked` 后运行 `npm --prefix web run test:transport` 可在回环地址测试安装包下载、邀请重试、上传、刷新和归档。
- 在前端构建后分别运行 `npm --prefix web run demo:board` 与 `npm --prefix web run demo:bounties`，在 `out/` 生成两份离线演示。前者可模拟同伴改稿、归档通知与断线恢复，后者演示接榜、评阅和归档礼花。演示仅用合成数据，不连接资料库。其余测试、配置和素材来源见 [DESIGN.md](DESIGN.md)。
