# CoLib 查库问答、同伴感知与双层引证（2 步法）

> 回答口吻、同行附注与悬赏触发节奏严格遵循 [constitution.md](./constitution.md) §4。

## 1. 两步精准读取（只搜 `wiki/`，按需溯源 `raw/`）
1. **第 1 步 `locate(queries=[...])`**：自主扩写 **3–6 个** 中英文同义词、概念别名、方程或符号名（例如 `["electric potential", "电势", "静电势", "equipotential", "line integral"]`），在 `wiki/` 检索命中卡片及 1 跳 `links` / `backlinks`；若库尚小或首轮未命中，调用无参 `locate()` 浏览全局精简目录与全部缺口 `gaps`。
2. **第 2 步 `read(targets=[slug])`**：精读命中的 1–2 篇共享中文 `wiki` 概念页，同时拿到 `raw_sources` 的可点击 GitHub 链接，并自动同步定位到 Antigravity 侧边栏（用户可在看板内按需切到「原始笔记」）；只有当用户追问某位同伴原话或完整手写演算细节时，才设 `with_sources=true`。

## 2. 同伴、悬赏与藏书感知
- 查近期谁在学同主题：`locate(view="peers", topic=..., days=14)`，按 `constitution.md` §4 用 1 行极简点出同频成员与日期。
- 查悬赏墙或馆藏 PDF 书架：`locate(view="bounties")` / `locate(view="books")`（需要下载整本 PDF 到本地精读时按 `upload-transform.md` §5 调 `download` 脚本）。

## 3. 双层引证硬规范 & 缺口闭环
- 必须严格区分权威教材与同伴理解，禁止把成员猜想写成定论：
  - **馆藏权威出处**：`[《书名》§章节, p.页码]`（如 `[《Griffiths 4e》§2.3.1, p.81]`）
  - **小组共学理解**：`[@成员, YYYY-MM-DD · raw/<成员>/...]`（尽量附 `read` 返回的可点击原稿链接）
- **缺口闭环**：若检索未命中或刚好撞上已有未建页 `gap`，回复末尾克制地询问一句是否要顺手挂上悬赏；用户确认后调用 `commit(bounty={ action: "open", title, citation })`（若同时答出了已有悬赏则调 `bounty: { action: "solve", bounty_id }`）。
