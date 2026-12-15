# CoLib · Collaborative AI Librarian Knowledge Base

以 **Markdown + Git** 为核心、由 **后台单点 AI 图书管理员** 维护的多人共学知识库系统（Rust 单二进制，常驻内存极低，适配 1 GB RAM Azure Linux VM）。

## 核心特性

- **活的知识结构（LLM Wiki + 三层渐进检索）**：`raw/<member>/`（只读原始材料）与 `wiki/`（AI 编译的概念页、主题页、导读页、悬赏墙）分离；结合目录漫游 + SQLite FTS5（英文 `unicode61` + 中文 `trigram`）+ 768 维语义向量 RRF 融合。
- **图书馆管线**：短 PDF（≤30 页）自动按页切片交 Gemini 视觉高保真转写 LaTeX 与 `<!-- p.N -->` 页码锚点；长教材先秒级编目 `CATALOG.md`，学到哪一章再按需 `submit(action="ingest_chapter")`。
- **本体与适配器解耦**：`src/core/` 专注领域逻辑，`src/prompts/` 管理三层热可覆盖提示词，`src/adapters/` 提供 Streamable HTTP `/mcp`、本地 `colib mcp-stdio`、流式 `/api/upload` 与客户端插件打包；通过统一 `dashboard` 驱动 **shadcn/ui** 看板、原稿/润色对照与 Canvas PDF 阅读器。
- **安全可撤销**：个人 Bearer Token 鉴权（仅存 SHA-256），凭据独立存放在 `~/.colib/credentials.json`（不写入 Skill），管理员支持一键 `admin(action="revert")` 安全回滚并自动重建索引。

## 本地快速试运行（`--mock-ai` 无需 API Key）

```bash
# 1. 初始化知识仓库
cargo run -- init-vault

# 2. 创建成员与管理员 Token（明文 Token 只打印一次）
cargo run -- member add conway --name "Conway" --admin
cargo run -- member add xavier --name "Xavier"
cargo run -- member add yukawa --name "Yukawa"
cargo run -- member add zermelo --name "Zermelo"

# 3. 启动本地服务（默认 http://127.0.0.1:3456）
cargo run -- serve --mock-ai

# 4. 为成员导出接入包（Antigravity 插件 + Codex + SKILL.md + 桌面拖放脚本）
cargo run -- export-client --member xavier --url http://127.0.0.1:3456 --out ./out/xavier
```

或直接双击 [Start Local.cmd](scripts/Start%20Local.cmd) 与 [Manage Members.cmd](scripts/Manage%20Members.cmd)。

## 生成脱敏 GitHub Pages 展示页

```bash
# 导出一次性 HTML 模板到私有知识库（配合 deploy/github-pages-action.yml 自动发布）
cargo run -- build-pages --out /path/to/colib-vault/.github --template-only

# 或者直接在本地生成完整静态页
cargo run -- build-pages --out ./dist
```

## GitHub + Azure Linux 云端部署清单

1. **推送源码仓库到 GitHub**：打标签（如 `git tag v0.1.0 && git push --tags`）或在 Actions 手动触发 `.github/workflows/build-linux.yml`，编译下载 Ubuntu 22.04+ 兼容的 `colib` Linux 单二进制。
2. **准备私有知识库仓库（`colib-vault`）**：在云主机配置 Deploy Key（SSH `~/.ssh/id_ed25519` 或 PAT），在 `.env` 设置 `COLIB_GIT_REMOTE=git@github.com:<you>/colib-vault.git` 与 `COLIB_GIT_AUTO_PUSH=true`；如需公开脱敏陪伴墙，把 `deploy/github-pages-action.yml` 放到私有库的 `.github/workflows/pages.yml` 并放入 `pages-template.html`。
3. **云端部署与启动**：将 `colib` 二进制与 `.env`（填入 `GEMINI_API_KEY`、`COLIB_PUBLIC_URL=https://colib.example.com`）放到 `/opt/colib/`，注册成员并导出 4 份成员接入包，配合 `deploy/colib.service`（`systemd`）+ `deploy/Caddyfile`（自动 HTTPS）或 `deploy/cloudflared.yml` 运行。
4. **切换成员客户端**：将各成员插件目录中的 `mcp_config.remote.json` 覆盖为 `mcp_config.json`（或直接分发 `export-client` 生成的 `plugins/colib/` 与 `codex-config.toml`）。
