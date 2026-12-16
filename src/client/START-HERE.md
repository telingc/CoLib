# 在本机接入 CoLib

## 第一次使用

解压整个 ZIP。Windows 双击 `Install-CoLib.cmd`。macOS 和 Linux 在解压目录执行 `sh install.sh`，需要 Python 3.9 或更新版本。安装只影响当前账号。Windows 启动器调用系统 PowerShell，参数只对这个进程生效。

1. **收到私人邀请**，打开管理员私发的链接，在确认过的站点下载并解压 `CoLib-invite.zip`。运行安装器即可。只有第一次激活需要联网兑换 24 小时内有效的一次性邀请，打开网页、下载和仅检查均不会消耗邀请。无需把密钥交给 Agent。
2. **已经接入过**，直接从同一站点的 `/join` 下载 `CoLib.zip` 更新。优先沿用 `~/.colib/credentials.json`。旧个人包也可将本人的 `credentials.json` 放在安装器旁。换账号或密钥时请用公共包并显式指定 `-Credentials` 或 `--credentials`。
3. **手里只有公共包**，没有本机凭据时在安装器中核对地址，再粘贴完整私人邀请链接或已有 Token。输入过程隐藏。不要把链接或 Token 粘进聊天、截图或命令行参数。
4. 安装器会检查账号与工具连接，不上传本机笔记。重启客户端或新开会话，说「带我认识 CoLib」或「打开 CoLib 看板」。只查资料无需初始化笔记目录。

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

所有成员可复用同一份新版 ZIP，解压到新目录再运行一次即可。只会更新受管的插件、Skill 与 MCP 连接。`~/.colib/AGENTS.md`、`profiles/`、`adapters/` 和原稿保留。文件变动前会备份到 `~/.colib/backups/<时间>/`。其中可能有本机认证配置，只应在本机保留。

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
