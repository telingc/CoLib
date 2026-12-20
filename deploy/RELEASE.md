# 发布 CoLib

服务版本使用 Cargo 和前端 package 版本。Windows 和 Mac 的本地组件版本在 `src/client/VERSION`。只改服务、看板、在线宪章和工作流时，沿用现有签名包。确实需要升级本机 Skill、插件、传输脚本或安装逻辑时，递增组件版本并发布新包。

## Windows 发布电脑

先构建前端、调试版和发行版。使用项目的 Windows 开发终端，在仓库根目录运行。

递增服务版本时，将新版本追加到 [PANEL_RELEASES](../src/adapters/mcp.rs)，保留所有旧版本。Codex 恢复会话时会使用当时保存的面板 URI。发布前用真实传输测试同时检查旧侧栏、新全屏入口和首次读取重试。

```powershell
npm --prefix web ci
npm --prefix web run typecheck
npm --prefix web run test:world
npm --prefix web run build
npm --prefix web run test:ui
npm --prefix web run test:review
cargo build --locked
npm --prefix web run test:notebook
python -B tests/workbench.py -v
npm --prefix web run test:workbench
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm --prefix web run test:transport
python tests/bootstrap.py -v
python tests/invitations.py -v
python tests/client_setup.py -v
npm --prefix web run test:windows
cargo build --release --locked
```

复现 v0.7.5 正式构建时使用 `v0.7.5+layout.1` 标签。它包含全屏分栏修复，保留服务和本机组件的版本号 `0.7.5`。早期的 `v0.7.5` 标签仅用于首轮构建。

升级到 v0.7.6 前，另存一份已验证的 v0.7.5 可执行文件。下面的命令在临时目录模拟成员、设备、邀请、笔记、撤回和回退期间的新增投稿，最后检查数据库及 Git。不要使用正式数据运行。

```powershell
python -B tests/upgrade.py --previous C:\staging\colib-0.7.5.exe --current target\release\colib.exe
```

选稿测试使用虚构原文、回环服务和临时成员。真实验收需本人授权，在本机设置 `COLIB_READONLY_PROFILE` 和 `COLIB_READONLY_REFERENCE` 指向本机映射和先前的筛选参考。测试在临时状态目录使用虚构账号、不可连接的地址和 `--offline`，只为存疑项回放历史判断。核对原文哈希和不重复筛选，不截图、不同步、不发布。

Windows 演练和 CI 仅使用临时签名密钥。手动演练可双击 `scripts/Xavier-Lab.cmd`，它使用本地调试程序和系统 .NET Framework 编译器，启动回环服务、临时管理员看板和空白用户目录。演练版内置模拟旧版 v0.5.99，使用独立服务的签名包做真实升级。点「模拟下次登录」调用更新器。关闭安装器后点「结束并清理」，也可以在终端按 Ctrl+C。浏览器下载目录里的演练版 EXE 没有账号信息，结束后可删除。

### 发布签名

正式站点的更新签名在发布电脑上生成。仅首次建立站点时在下列命令末尾加 `-InitializePublisher`，之后用同一 Windows 用户构建。把示例地址替换为站点 HTTPS 根地址。

```powershell
powershell.exe -NoProfile -File scripts\Build-Windows.ps1 -Url https://colib.example.org -OutDir target\client-release
```

- 站点独立的 RSA 私钥由 Windows DPAPI 保护，保存在发布者的 `~/.colib-publisher/`。将该 Windows 用户配置与密钥纳入加密备份。不要提交、上传到服务或发给成员。失去密钥时旧安装器无法信任新签名，需要通过可信渠道重新分发安装器。
- 发布脚本将站点和公钥编进 EXE，用 RSA/SHA-256 签署站点、版本、组件包与程序摘要。客户端只从固定站点下载，拒绝重定向、无效签名、旧版和文件摘要不匹配。签名验证用于组件更新。EXE 本身没有 Windows Authenticode 证书，系统可能提示未知发布者。首次运行前核对站点与通过可信渠道取得的文件摘要。
- 只上传 `CoLib-Setup.exe`、`client.zip`、`release.json` 三个公开文件。禁止上传 `.colib`、个人导出目录、密钥或演练产物。

旧版 Windows 更新器会在替换自身之前先读取 `client.json`，上限是 2,097,152 个 UTF-16 代码单元。构建脚本会在签名前检查这个限制。手写核对页的静态模块在前端构建时用 gzip 压缩，浏览器在本机解压。手稿和原件不进入构建流程。改动阅读器后请同时执行 `npm --prefix web run test:review` 和 `npm --prefix web run test:windows`，确认旧设备可以直接升级。

## Apple Silicon 安装包

可先在有 Git Bash、Python 和 OpenSSL 的 Windows 终端运行 `PYTHON=python bash scripts/build-mac.sh --check-inputs`（Git Bash），或在 Linux 运行 `bash scripts/build-mac.sh --check-inputs`。这步在临时目录验证组件、手写核对页和一次性签名。Swift 编译、配对和 PKG 验证仍在 macOS 上执行。

Mac 安装器和 Windows 使用同一份已签名的 `client.zip` 和 `release.json`。Mac 包按站点构建，支持 macOS 13 及以上的 Apple Silicon 设备。

1. 先在可信 Windows 发布电脑上按上文生成正式三件套。运行 `python scripts/mac-public-key.py target/client-release/CoLib-Setup.exe`，只会输出该安装器内嵌的 PKCS#1 公钥。
2. 在 GitHub Actions 的 **Build Mac installer** 中手动选择同一发布标签。将站点 HTTPS 根地址填入 `origin`，上一步的公钥填入 `public_key`。构建机无需任何私钥或成员凭据。自建环境可在 Apple Silicon 构建机设置 `COLIB_PUBLIC_URL` 和 `COLIB_PUBLIC_KEY` 后运行 `bash scripts/build-mac.sh`。两项都省略仅会生成测试包。
3. 工作流在临时用户目录验证签名、篡改、配置合并、配对、丢失激活回执和自动更新，再检查包内程序的架构与本地签名。下载 `colib-macos-arm64`，核对 `mac.json` 中的版本、站点、安装包摘要和公钥摘要。公钥摘要取不含换行的 Base64 文本的 SHA-256。
4. 产物包含 `CoLib-Setup.pkg` 和 `mac.json`。应用使用临时签名，安装包没有 Developer ID 签名或 Apple 公证。下载页注明限制，系统阻止时改用通用 ZIP。[Apple 对 Mac 应用安全检查的说明](https://support.apple.com/zh-cn/102445)。
5. Mac 自动更新按用户启用，使用 `~/Library/LaunchAgents/org.colib.client-check.plist` 在登录及每 4 小时运行一次 `CoLib --check`。只更新本地组件。变更安装器时重新分发 PKG。移除应用前在 CoLib 取消勾选自动更新并沿用本机账号执行一次更新。

## 上线和回滚

1. 推送通过测试的代码和版本标签。下载 GitHub Actions 对应提交的 `colib-linux-x86_64`，核对工作流、提交及归档摘要。正式签名私钥只留在发布电脑。
2. 在独立目录准备新二进制、Windows 三件套和可选的 Mac 两件套。先用临时数据目录和回环端口试运行，关闭 Git 自动推送。确认 `/health`、`/join` 和公开下载。
3. 保留上一版二进制和安装包。暂停服务，按 [数据备份与恢复](SELF-HOST.md) 同步保存 SQLite、Git 资料库、PDF 原件与配置。将三件套放进 `$COLIB_DATA_DIR/client-release/`，两件套放进 `$COLIB_DATA_DIR/mac-release/`。切换二进制后重启。缺包或校验不匹配时相应平台回退到通用 ZIP。
4. 核对公开 HTTPS 站点的 `/health`、`/join`、`/install/CoLib.zip`、`/install/CoLib-Setup.exe`、`/install/CoLib-Setup.pkg`、`/install/release.json` 与 `/install/client.zip`。确认摘要一致、未认证 MCP 被拒绝，保留既有用户和邀请。写入测试只在隔离环境运行。
5. 如有问题先停止写入，还原二进制和上一组签名文件。v0.6.9 在首次启动时将原账号凭据登记为独立设备，v0.6.8 仅识别原凭据，无法识别后来新增的设备。已被移除的原凭据不能复用。保留当前数据库和新增设备记录，优先发布版本号更高的修正版。不要用旧备份覆盖已有新写入的数据库。v0.7.0 的多轮提交和原稿版本需要对应版本的服务端读取，回退旧程序前要先核对新增的悬赏讨论与修订记录。

### 从 v0.7.6 回退到 v0.7.5

沿用原数据库和选稿格式。暂停写入，确认发布队列及 `note_journal` 均空闲。恢复 `v0.7.5+layout.1` 服务二进制和分发文件，保留现有资料库、设备及选稿进度。检查健康端点、资料库 Git 状态和新旧客户端的看板。旧服务不识别配对头，已升级设备可能暂时看到两套看板入口，优先从本机入口恢复选稿。

### 从 v0.7.5 回退到 v0.7.4

本次沿用原来的数据库、队列和选稿记录。暂停新写入，核对发布队列和 `note_journal` 均无进行中的写入，再按备份流程恢复 v0.7.4 服务及分发文件。保留当前资料库与成员进度。核对健康检查、原有设备、待确认区和资料库 Git 提交。已升级的成员客户端保留本机版本，重新打开看板即可。

### 从 v0.7.4 回退到 v0.7.3

先暂停新写入。等待成员已确认的队列完成，或由成员按「停止后续」。停服后核对 `SELECT count(*) FROM note_publications WHERE state IN ('queued','writing')` 和 `SELECT count(*) FROM note_journal` 均为 0。若还有记录，先运行 v0.7.4 恢复并核对回执。按下节备份流程替换服务及安装包，保留当前数据库、私有待确认项和资料库。v0.7.3 无法继续服务器队列，回退期间请逐篇操作。已升级的客户端无需删除或清理本机进度。

### 从 v0.7.3 回退到 v0.7.2

切换前保存同一版的服务、三个 Windows 文件、两个 Mac 文件和各自摘要。限制备份访问，记录 Git HEAD、工作区、设备及待确认计数。停服后核查 `note_journal` 为空，备份数据库并验证完整性。回退时只换成上版程序和安装包，沿用当前数据库及资料库。不要覆盖期间的新内容。恢复后验证健康、版本、Git、设备及请求回执。旧服务允许单独发布原稿，回退期间暂缓投稿。已升级的设备无需降级。修复后按正常发布流程切回。

### 从 v0.7.1 回退到 v0.7.0

- 切换前记录服务、Git HEAD、资料库工作区、活跃账号与设备、安装包和二进制摘要。保留上一版服务、同版三个 Windows 文件及两个 Mac 文件，数据库备份必须涵盖私有草稿、撤回副本、请求编号和回执。限制备份仅管理员可读。
- 暂停服务后先核对 `SELECT count(*) FROM note_journal` 返回 0。若仍有记录，使用 v0.7.1 完成恢复并核对 Git，再回退。预览中的草稿不会阻止回退。
- 回退时仅切回 v0.7.0 的二进制和整组安装包。沿用当前 `state.db`、资料库和 PDF，勿覆盖新写入。启动后检查健康接口、安装包摘要、Git 状态和既有设备登录。不要重置资料库或清理新增的表。
- 回退期间 v0.7.0 不提供「我的笔记」，已有撤回内容仍从当前资料库移除。旧服务无法为已撤回的同名路径保留位置，期间避免重传相关笔记，恢复前核对同名冲突。自动更新器拒绝降级，已升级的成员临时使用旧服务的只读入口或旧版功能。恢复 v0.7.1 后重新打开看板，核对个人待确认项和已撤回清单。
- `sync_pending` 表示服务器本地已有 Git 提交，远端尚未同步。先核对当前分支、工作区及远端状态，恢复网络或凭据后用正常的 Git 推送同步。避免重复提交或强推。

### 成员自动更新

Windows 通过当前用户启动目录的 `CoLib Update` 快捷方式运行 `~/.colib/updater/CoLib-Setup.exe --auto`。当天已成功检查时跳过。v0.6.8 起，已启用的账号也用当前用户的交互令牌注册 `CoLib Update <SID>`，首次在启用后 4 小时触发，此后每 4 小时运行一次 `--periodic`。该检查不受登录检查的每日去重限制，共用安装锁。无常驻进程，不需要管理员或用户口令。参见 [Windows 重复触发器](https://learn.microsoft.com/en-us/windows/win32/taskschd/repetitionpattern)。

签名构建将安装器摘要写入 `client.zip` 内的 `install.ps1`，再为整个 ZIP 和安装器签名。已启用的 v0.6.7 本机更新器走原有验签路径即可迁移。脚本只在更新器的临时安装目录、仅更新模式及摘要匹配时替换启动程序，沿用开关。主机拒绝注册时保留登录更新，本机 `~/.colib/updater/schedule.txt` 显示 `login-only`。移除自动更新应在本机更新器取消勾选，启动快捷方式与计划任务都会移除。即使系统拒绝删除任务，缺少启动快捷方式时也不会联网更新。通用 ZIP 不注册自动更新任务。Mac 原生应用通过当前用户的 LaunchAgent 检查组件更新。
