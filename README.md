# CoLib · Collaborative AI Librarian Knowledge Base

以 **Markdown + Git** 为核心、由 **后台单点 AI 图书管理员** 维护的多人共学知识库系统（Rust 单二进制，常驻内存极低，适配 1 GB RAM Azure Linux VM）。

## 核心特性

- **活的知识结构（LLM Wiki + 三层渐进检索）**：`raw/<member>/`（只读原始材料）与 `wiki/`（AI 编译的概念页、主题页、导读页、悬赏墙）分离；结合目录漫游 + SQLite FTS5（英文 `unicode61` + 中文 `trigram`）+ 768 维语义向量 RRF 融合。
- **图书馆管线**：短 PDF（≤30 页）自动按页切片交 Gemini 视觉高保真转写 LaTeX 与 `<!-- p.N -->` 页码锚点；长教材先秒级编目 `CATALOG.md`，学到哪一章再按需 `submit(action="ingest_chapter")`。
- **Agent 主入口 + 分层 Skill + shadcn/ui 边栏工作台**：通过 Streamable HTTP Remote MCP（`browse` / `search` / `read` / `pulse` / `submit` / `dashboard` + 管理员 `admin`）与渐进加载 `colib-librarian` Skill（支持本地只读 `init` 工作流无损适配不同笔记目录与跨平台流式上传脚本）接入 **Google Antigravity** 与 **OpenAI Codex**；单个持久 **shadcn/ui** 边栏支持 `overview`（知识图谱、独立热力图/悬赏/书架）、`note`（原稿/润色对照）与 `pdf`（按页切片 Canvas 阅读），并附带 GitHub Pages 脱敏展示页。
- **安全可撤销**：个人 Bearer Token 鉴权（仅存 SHA-256），凭据独立存放在 `~/.colib/credentials.json`（不写入 Skill），管理员支持一键 `admin(action="revert")` 安全回滚并自动重建索引。

## 本地快速试运行（`--mock-ai` 无需 API Key）

```bash
# 1. 初始化知识仓库
cargo run -- init-vault

# 2. 创建成员与管理员 Token（明文 Token 只打印一次）
cargo run -- member add telingc --name "telingc" --admin
cargo run -- member add lin --name "林致远"

# 3. 启动本地服务（默认 http://127.0.0.1:3456）
cargo run -- serve --mock-ai

# 4. 为成员导出零配置接入包（Antigravity + Codex + SKILL.md + 桌面拖放脚本）
cargo run -- export-client --member lin --url http://127.0.0.1:3456 --out ./out/lin
```

或直接双击 [Start Local.cmd](scripts/Start%20Local.cmd) 与 [Manage Members.cmd](scripts/Manage%20Members.cmd)。

## 生成脱敏 GitHub Pages 展示页

```bash
cargo run -- build-pages --out ./dist
```

私有知识仓库可直接复用 `deploy/github-pages-action.yml` 在每次提交后自动更新公开脱敏陪伴墙。

## Azure Linux 部署建议

1. 推送代码到 GitHub 后，`.github/workflows/build-linux.yml` 会自动编译 Linux 单二进制 `colib`，无需在 1 GB 小主机上运行 `cargo build`。
2. 将 `colib` 二进制、`.env`、以及 `deploy/colib.service` 放到 `/opt/colib/`，启动 `systemd` 服务。
3. 使用 `deploy/Caddyfile`（4 行自动 HTTPS）或 `deploy/cloudflared.yml`（免域名/免开端口隧道）对外暴露 `/mcp` 与 `/api/upload`。
