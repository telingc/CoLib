# 自建一个 CoLib 小组

本文使用一台 Linux 服务器、一个独立系统账号、一个数据目录和一个 HTTPS 域名。代码与资料分别存放。本机试用可以直接按 [README](../README.md) 操作。

## 准备

- 从已核验的发布标签取得适用于服务器的 `colib`。项目的 [Linux 工作流](../.github/workflows/build-linux.yml) 构建 x86-64 GNU 版本。运行环境需要 Git，SQLite 已编入程序。检查 `./colib --version`。下文命令假设当前目录有这个二进制和代码仓库中的 `deploy/` 和 `.env.example`。
- 准备独立的系统账号和可写目录。示例使用 `colib` 与 `/opt/colib`。服务器只需运行一个读写实例。默认资料目录应放在同一台机器的本地文件系统上。
- 准备指向此服务器的域名。采用下面的 Caddy 配置时，确保 DNS 与公网 80、443 端口可用。服务本身监听回环地址，不向公网直接开放 3456。已有反向代理的团队可以沿用它。[Caddy 的 HTTPS 条件](https://caddyserver.com/docs/automatic-https)

## 安装服务

以下命令用于全新的服务器。已有账号、资料或服务时，先核对现有配置并按 [升级说明](RELEASE.md) 操作。服务进程以普通系统用户运行，二进制和配置由管理员维护。

```sh
sudo useradd --system --user-group --home-dir /opt/colib --shell /usr/sbin/nologin colib
sudo install -d -m 0755 /opt/colib
sudo install -d -o colib -g colib -m 0700 /opt/colib/data
sudo install -m 0755 ./colib /opt/colib/colib
sudo install -m 0644 deploy/colib.service /etc/systemd/system/colib.service
sudo install -o root -g colib -m 0640 .env.example /opt/colib/.env
sudoedit /opt/colib/.env
```

在 `.env` 中检查这些值，换成实际的站点地址。不要在地址后加 `/mcp`、`/join`、令牌或查询参数。未配置正式站点时只支持 HTTP 回环地址。域名在邀请、客户端连接和站点签名包中必须一致。

```dotenv
COLIB_HOST=127.0.0.1
COLIB_PORT=3456
COLIB_PUBLIC_URL=https://colib.example.org
COLIB_DATA_DIR=/opt/colib/data
COLIB_GIT_REMOTE=
COLIB_GIT_BRANCH=main
COLIB_GIT_AUTO_PUSH=false
```

### 新建空库

在私有终端运行。将 `owner` 换成管理员 ID，只用小写英文字母、数字、下划线和短横线。立即保存第一条成员命令显示的凭据。不要把它写进服务日志、邀请链接或聊天。

```sh
cd /opt/colib
sudo -u colib ./colib member add owner --admin
sudo -u colib ./colib init-vault
sudo -u colib git -C data/vault status --short
sudo systemctl daemon-reload
sudo systemctl enable --now colib
curl --fail --silent --show-error http://127.0.0.1:3456/health
```

空库初始化后 Git 状态应该为空。初始提交失败时先修复 Git，再重跑 `init-vault`。只要账号创建已经成功，就保留该账号和首次显示的凭据。已有资料库时，不要用新建空库的步骤覆盖它。

### 使用已有资料或远端

- 从本机试用迁移时，停写并迁移整个数据目录和所需配置，确保新的系统账号可以读写。启动前检查站点地址、Git 远端和文件权限。已有管理员不需要重新创建。旧地址的插件和站点安装包需要按新地址配置。
- 有现成 Git 资料库时，先在空目标位置检出正确分支到 `data/vault`，核对仓库内容和当前分支。单纯填入远端地址不会在空目录自动克隆历史。
- 首次使用空远端时，可以先让本地资料库正常工作，再配置 `COLIB_GIT_REMOTE` 和 `COLIB_GIT_BRANCH`。远端认证由系统用户的 Git 环境提供，不要把长期凭据写到仓库 URL。需要自动推送时显式设置 `COLIB_GIT_AUTO_PUSH=true`，修改配置后重启服务。对已有资料库先检查 Git 状态与双方历史，避免出现不相关的两条历史。
- Git 资料包含成员原稿和讨论，建议使用私有仓库。GitHub Pages 可保持关闭。仅有资料仓库无法恢复设备、邀请、回执或 PDF 原件。

## HTTPS 和首次连接

参考 [Caddyfile](Caddyfile) 将域名换为配置的站点，在现有 Caddy 配置中加入这个站点块。保持 `/mcp`、`/api/`、`/join` 和 `/install/` 的原始路径以及认证请求头。代理的上传大小和超时应适合实际教材。先验证配置，再按 [Caddy 运行说明](https://caddyserver.com/docs/running) 重载已经启动的服务。

```sh
sudo caddy validate --config /etc/caddy/Caddyfile
sudo systemctl reload caddy
curl --fail --silent --show-error https://colib.example.org/health
curl --silent --show-error -o /dev/null -w '%{http_code}\n' \
  -H 'Content-Type: application/json' \
  --data '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  https://colib.example.org/mcp
```

健康检查应有 `status="ok"`，服务版本和组件目标版本也应符合预期。第二个请求没有凭据，应返回 401。健康检查不能替代实际读写、权限及备份验证。

1. 管理员用自己的电脑打开 `https://colib.example.org/install/CoLib.zip`，解压，运行 `Install-CoLib.cmd` 或 `sh install.sh`。首次在隐藏输入框使用刚保存的管理员凭据。已在同一台电脑安装另一站点时，先核对本机账号并保留原配置。
2. 重启客户端，新对话输入「在标签页打开 CoLib 看板」。确认成员身份与「成员管理」入口。首次邀请普通成员用「成员管理」，链接私发本人。已有成员加设备用「我的设备」。详见 [接入说明](../src/client/START-HERE.md)。
3. 没有签名包的站点仍可通过 ZIP 接入。需要原生程序或自动更新时，按 [发布与回滚](RELEASE.md) 生成与本站匹配的安装包。签名端的私钥不要复制到服务器。


## 资料分布与备份

默认数据目录下的文件各有用途。下面的路径都相对于 `COLIB_DATA_DIR`。

| 路径 | 内容 | 恢复时的用途 |
| --- | --- | --- |
| `state.db` | 成员、设备、邀请、回执、通知、可选在线时长、检索索引 | 恢复身份和协作状态，重新索引只能恢复检索部分 |
| `vault/` | `.git`、原稿和版本、Wiki、悬赏讨论、图书目录、派生索引 | 还原资料、引文与历史 |
| `library/pdfs/` | PDF 原件 | 必须与书目匹配 |
| `prompts/` | 可选的团队提示词覆盖 | 还原自定义约定 |
| `client-release/`、`mac-release/` | 可选的公开发布组件和安装程序 | 还原下载与组件更新 |
| `tmp/` | 临时上传、按页预览等缓存 | 可重新生成，备份跳过 |

`COLIB_MEMBER_HOURLY_LIMIT` 控制每位成员在最近 60 分钟的写入次数，默认 60，现有站点以配置文件为准。批量发布按篇计数，最多一次 50 篇。选稿、私有预览和查询余额不占次数。多台设备共用同一份额度，每次正式写入前都会再次检查。

PDF 页面预览按书和全馆两层限制缓存。每本最多 32 页、64 MiB，全馆默认 512 MiB。可在 `.env` 调整 `COLIB_PDF_CACHE_BYTES`。设成 `0` 时停止使用缓存，原有文件仍保留。首次写入或达到限额时统计目录，优先淘汰生成时间较早的单页。已归档的悬赏保留题面、讨论和来源，不重复复制整本教材。

### 只读查看容量

仓库的 [data_admin.py](../scripts/data_admin.py) 使用 Python 3.9+ 标准库。按下列示例把脚本安装到程序旁，在服务运行时执行 `size` 可按类别查看字节数。报告不打印笔记名和正文。容量按文件长度相加，未考虑磁盘压缩和硬链接。

```sh
# 在代码仓库根目录执行
sudo install -m 0755 scripts/data_admin.py /opt/colib/data_admin.py
sudo -u colib python3 /opt/colib/data_admin.py size /opt/colib/data
```

### 做一次可恢复的备份

以下命令只适用于上面的标准布局。自定义了 `COLIB_DB_PATH`、`COLIB_VAULT_DIR`、`COLIB_PDF_DIR`、`COLIB_PROMPTS_DIR`，或使用外置 Git 对象、链接与共享存储时，先逐项核实并备份所有实际目录。脚本不会读取 `.env`。另行保管站点配置、Git 认证、反向代理配置、安装器签名环境与对应版本二进制。

先停止服务和其他写入程序，保持数据库与 Markdown、PDF 同一时点。备份通过 [SQLite 备份接口](https://www.sqlite.org/backup.html) 保存数据库，包括已提交但仍在 [WAL 日志](https://www.sqlite.org/wal.html) 中的内容。备份目录含私密学习资料和账号状态，默认未加密。保留访问限制，将验证过的副本转移到受保护的独立存储。

```sh
sudo install -d -m 0700 -o colib -g colib /var/backups/colib
snapshot="/var/backups/colib/$(date -u +%Y%m%dT%H%M%SZ)"
sudo systemctl stop colib
sudo -u colib python3 /opt/colib/data_admin.py backup /opt/colib/data "$snapshot"
sudo systemctl start colib
sudo -u colib python3 /opt/colib/data_admin.py verify "$snapshot"
```

只有 `backup`、`verify` 都成功并且摘要一致才视为有效。若备份失败，及时重新启动未修改的原服务，排查原因，使用新的目标目录重试。脚本不覆盖同名目标。文件清单用于发现复制错误或损坏，不提供发布者身份验证。只恢复来源可信的备份。

### 在新目录演练恢复

```sh
sudo -u colib python3 /opt/colib/data_admin.py restore "$snapshot" /opt/colib/data-restored
cd /opt/colib
sudo -u colib ./colib --data-dir /opt/colib/data-restored member list
sudo -u colib git -C /opt/colib/data-restored/vault status --short
```

恢复会校验文件摘要、数据库完整性和外键，并保留工作区未提交的资料。核对 Git 历史、成员、原稿、PDF 总量与书目，再决定是否切换。不要将演练库暴露给公网，也不要把演练写入推到正式 Git 远端。恢复旧备份可能让已撤销的凭据重新生效，正式切换前应核对停用、移除设备和邀请记录，以及快照之后的新投稿。

## 故障定位

| 症状 | 先检查 |
| --- | --- |
| 服务起不来 | `systemctl status colib`、`journalctl -u colib -n 60`、数据目录写权限、Git 是否能以服务账号运行 |
| 本机能打开，朋友无法接入 | 外网 DNS、HTTPS、反向代理路径与 `COLIB_PUBLIC_URL`。地址变动后需核对已生成的链接和安装包 |
| 只有 ZIP，找不到 EXE 或 PKG | 查看站点签名包是否齐全、版本和域名是否匹配，参考 [发布流程](RELEASE.md) |
| 图谱与文件不一致 | 暂停并发写入，检查资料 Git 状态和磁盘空间。确认资料完整后在服务工作目录以服务用户运行 `./colib reindex` |
| 客户端报错而远端已有提交 | 用原请求编号核对回执和 Git 历史，先不要重传。检查服务用户的 Git 权限、分支和远端是否一致 |
| 新设备无法配对 | 新电脑选择「已有账号」，在已登录的看板输入本人的 10 位配对码，5 分钟内核对平台和号码。新机最后还需确认账号。过期请重新生成，重新邀请会在激活后替换旧凭据 |
| 点「核对设备」或回车跳页没有反应 | 先从插件入口重开看板，核对看板版本。部分宿主会阻止网页表单提交。v0.7.0 的看板直接处理点击和回车，无需放宽宿主安全设置。只反馈宿主名称、版本和操作步骤，勿发送真实配对码 |
| 手写核对页提示无法展开 | 用新版浏览器打开本地 HTML，确认浏览器支持 gzip 解压。若仍失败，在本机用新版组件和保留的草稿重新生成核对页 |
