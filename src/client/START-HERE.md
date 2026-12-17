# 在本机接入 CoLib

## 第一次使用

1. 打开管理员私发的邀请，确认站点和成员 ID，点击 **Join now**。24 小时内可激活一次。链接、邀请包及个人凭据仅供本人使用，不要转发或粘贴到聊天中。
2. Windows 双击 `CoLib-Setup.exe`，核对浏览器和安装器上显示的配对码，只在两边一致时确认。重新邀请时，回到安装器核对账号，点「确认激活」后才会开始切换凭据。若切换了浏览器，可在本组配对页粘贴原始邀请链接。安装器自动识别本机客户端。若本机已接入本人账号，日常升级选「沿用本机账号」，使用新邀请选「重新配对」。
3. macOS 和 Linux 解压后在该目录执行 `sh install.sh`，需要 Python 3.9 或更高版本。未启用 EXE 的 Windows 站点请解压后运行 `Install-CoLib.cmd`。
4. 打开链接、下载、配对确认和仅检查都不会消耗邀请。本人账号成功激活后，所有旧凭据立即失效。重新邀请不影响笔记和历史贡献。若只需更新，无须请管理员重新邀请。
5. 安装器不上传笔记。安装完成后可以在小窗中复制「在标签页打开 CoLib 看板」，重启客户端，在新对话中发送这句话。只查资料无需初始化笔记目录。

## 安装遇到问题

- 首次激活中断时，在同一台机器、同一系统账号下重跑原安装器。不要删改 `~/.colib/` 下的激活暂存文件。邀请过期、取消或被替换且账号尚未激活时，请管理员重新生成。已有账号不重复注册。
- 如果安装器检测到的是其他成员的账号，先确认当前系统用户、邀请接收人和服务器地址。不要覆盖别人的配置。
- 已有本人凭据时可以用 `-Offline` 或 `--offline` 跳过联网检查。离线无法激活新邀请，联网后再用仅检查模式核对连接。

## 可以这样用

- 「在标签页里打开 CoLib。」支持原生入口的 Codex 可从当前对话或应用入口进入，具体位置由客户端决定。已有看板时可以说「在这个看板里展示电势」。只想查资料时直接提问即可。
- 看板重新可见时会检查更新。需要立即核对可点右上角「刷新看板」。如果看到连接中断提示，当前内容可能已过期。恢复网络后点「重试」。
- 「打开图书馆，找电磁学讲义。」在「更多书籍」里可按分类、上传者和关键词筛选。打开一本书后，点击页码输入数字，点击缩放百分比恢复页宽。
- 在图书馆点「上传 PDF」，拖入或选择多份文件，确认书名和分类后再上传。宿主受限时点「在独立页面上传」，在新页面重新选文件。链接仅限本人一次使用，过期请重新打开。日常整理笔记默认只追溯原稿，有需要再说「帮我核对教材原页」。
- 「打开悬赏 Q-012 的详情。」想参与时在详情接榜。发榜人或接榜成员点击「请 Agent 验收」，评阅通过后亲自点击「确认归档」。解答改动后需重新评阅。他人归档时，发榜人可在右上角铃铛中查看结果。奖励由成员线下商量兑现。
- 「我的笔记由脚本整理，先识别输入、目录清单和输出。」确认后 `init` 将每个根目录的映射写到 `~/.colib/profiles/`，有特殊语法时再补充 `~/.colib/adapters/`。不会运行笔记项目里的程序。

## 更新与检查

看板、工具与在线流程由服务提供，重开看板或重连即可获取新版。旧版 Windows 用户只需安装一次新版 EXE。Windows 安装器提供可关闭的登录更新，每天首次成功检查后不重复下载。打开 `~/.colib/updater/CoLib-Setup.exe` 可手动检查，或取消勾选登录更新。在启动目录中可以看到 `CoLib Update` 快捷方式。登录时只在本地组件版本提高且签名和文件校验均通过后更新，不常驻后台。更新后重启已打开的客户端。

公共包 `/install/CoLib.zip` 继续用于手动升级、没有 EXE 的站点和首次配置管理员。在解压目录运行下面的命令，默认复用 `~/.colib/credentials.json`。无本机凭据时可在安装器的隐藏输入框粘贴完整私人链接或本人的 Token。不要把秘密放在命令参数中。只更新受管的插件、Skill 与连接文件。用户偏好、映射、适配器及笔记保留。旧文件备份在本机 `~/.colib/backups/`，可能包含个人密钥。

| 操作 | Windows，在解压目录运行 | macOS / Linux |
| --- | --- | --- |
| 仅检查连接与安装计划 | `.\Install-CoLib.cmd -CheckOnly` | `sh install.sh --check-only` |
| 只装 Codex | `.\Install-CoLib.cmd -Client Codex` | `sh install.sh --client codex` |
| 只装 Antigravity | `.\Install-CoLib.cmd -Client Antigravity` | `sh install.sh --client antigravity` |
| 两端都装 | `.\Install-CoLib.cmd -Client Both` | `sh install.sh --client both` |
| 指定凭据文件 | `.\Install-CoLib.cmd -Credentials .\credentials.json` | `sh install.sh --credentials ./credentials.json` |

Codex 优先使用本地插件目录 `~/.colib/marketplace/` 和 Codex CLI。已经安装独立 Skill 或没有 CLI 时使用 `$CODEX_HOME/skills/colib-librarian/`。旧 CLI 不支持插件时可加 `-CodexMode Skill` 或 `--codex-mode skill`。两种方式都使用用户配置中唯一的 `mcp_servers.colib`。默认 `CODEX_HOME` 是 `~/.codex`。

Antigravity 使用 `~/.gemini/config/plugins/colib/`。若之前手工在全局 MCP 配置中注册过同名服务，先保留一份备份再移除重复项。此安装器使用 HTTP 连接。开发者本机的 stdio 模式沿用 `export-client --local-stdio` 生成的专用插件。

## 文件边界

`~` 表示当前用户的主目录，Windows 通常是 `C:\Users\<用户名>`。个人凭据和宿主连接文件可能含密钥，禁止向别人转发。只有原始公共 ZIP 可以分发。禁止转发私人邀请、含 `invitation.txt` 的压缩包、安装后的配置、个人导出目录或备份。
