// npm run test:notebook after the web build and cargo build. Real stdio
// MCP, disposable SQLite/Git storage, no production credentials or network.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, mkdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { workspace } from "./panel-host.mjs";

const binary = resolve(
  process.env.COLIB_TEST_BINARY ||
    fileURLToPath(
      new URL(
        "../../target/debug/colib" + (process.platform === "win32" ? ".exe" : ""),
        import.meta.url,
      ),
    ),
);

function localService(t, limit) {
  const cwd = mkdtempSync(join(tmpdir(), "colib-notes-"));
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !key.toUpperCase().startsWith("COLIB_")),
  );
  Object.assign(env, { COLIB_DATA_DIR: join(cwd, "data"), COLIB_GIT_AUTO_PUSH: "false" });
  if (limit !== undefined) env.COLIB_MEMBER_HOURLY_LIMIT = String(limit);
  const options = { env, cwd, windowsHide: true };
  execFileSync(binary, ["member", "add", "conway", "--admin"], options);
  const child = spawn(binary, ["mcp-stdio", "--member", "conway"], options);
  const pending = new Map();
  let id = 0;
  createInterface({ input: child.stdout }).on("line", (line) => {
    const response = JSON.parse(line);
    pending.get(response.id)?.(response.result);
    pending.delete(response.id);
  });
  child.stderr.resume();
  t.after(async () => {
    if (child.exitCode === null) {
      const stopped = once(child, "exit");
      child.stdin.end();
      await stopped;
    }
    rmSync(cwd, { recursive: true, force: true, maxRetries: 4 });
  });
  return async (name, args = {}) => {
    const key = ++id;
    const result = new Promise((resolve) => pending.set(key, resolve));
    child.stdin.write(
      JSON.stringify({
        jsonrpc: "2.0",
        id: key,
        method: "tools/call",
        params: { name, arguments: args },
      }) + "\n",
    );
    const reply = await result;
    if (!reply || reply.isError || reply._meta) return reply;
    return reply.structuredContent;
  };
}

async function shot(page, label) {
  const dir = process.env.COLIB_SCREEN_DIR;
  if (!dir) return;
  mkdirSync(dir, { recursive: true });
  await page.screenshot({ path: join(dir, label + ".png") });
}

async function start(t, width = 1280, mode = "global", theme = "light", limit) {
  const call = localService(t, limit);
  const result = await call("explore");
  assert.equal(result.viewer_id, "conway", JSON.stringify(result?.content));
  await call("app_devices", {
    action: "seen",
    version: JSON.parse(readFileSync(new URL("../package.json", import.meta.url))).version,
  });
  const host = await workspace(t, { ...result, mode }, call, {
    host: { webmcp: true, context: { theme }, scriptOnly: true },
    viewport: { width, height: width < 500 ? 710 : 825 },
    colorScheme: theme,
  });
  host.page.setDefaultTimeout(8000);
  await host.button("我的笔记").waitFor();
  return { ...host, call };
}

const raw = {
  title: "镜像法",
  content:
    "# 镜像法\n\n## 为什么可以用镜像电荷？\n\n我原来以为，镜像电荷只是为了算得方便。重新看了一遍推导后，发现关键在于边界条件与唯一性。\n\n在接地平面的上半空间，电势为\n\n$$\\varphi=\\frac{q}{4\\pi\\varepsilon_0}\\left(\\frac{1}{r_+}-\\frac{1}{r_-}\\right).$$\n\n### 一个没有想透的问题\n\n圆反演能不能帮我理解球形导体的情形？",
  note_date: "2025-10-21",
};
const wiki = {
  slug: "mirror",
  tags: ["镜像法", "电磁学", "唯一性定理", "边值问题"],
  markdown_body:
    "# 镜像法\n\n用区域外的虚拟电荷满足边界条件，借助唯一性定理确定区域内的解。\n\n{{colib:raw-citation}}",
};

test(
  "Notebook · Agent opens a review, app edits, approves once, withdraws and restores the family",
  { timeout: 60000 },
  async (t) => {
    const { call, frame, button, show, page, calls, notify, wake } = await start(t);
    const draft = await call("notes", {
      action: "prepare",
      operation: "publish",
      reason: "这篇有独立推导，还留下了一个关于圆反演的开放问题。",
      request: { raw, wiki_updates: [wiki] },
    });
    assert.equal(draft.status, "pending", JSON.stringify(draft));
    await wake();
    await frame.getByTitle("我的笔记 · 有待确认内容").waitFor();
    assert.equal((await show({ view: "notebook", draft_id: draft.id })).isError, false);
    await button("确认发布").waitFor();
    await frame.getByText("新建 Wiki", { exact: false }).first().waitFor();
    await shot(page, "01-agent-review");
    await button("编辑").click();
    const input = frame.getByLabel("原稿正文");
    await input.fill(raw.content + "\n\n我想补一个例子。");
    assert.equal((await show({ view: "library" })).isError, true);
    await notify(await call("explore"));
    assert.ok((await input.inputValue()).includes("补一个例子"));
    await button("保存并预览").click();
    await button("确认发布").click();
    await button("上传新版").waitFor();
    const published = await call("notes", { action: "list" });
    assert.equal(published.published.length, 1);
    assert.equal(published.pending.length, 0);
    const target = published.published[0].path;
    assert.equal(calls.filter((c) => c.arguments.action === "confirm").length, 1);
    await frame.getByText("我想补一个例子。", { exact: true }).waitFor();
    await frame.locator('.nb-row[aria-current="true"]').first().waitFor();
    await frame.locator(".nb-ink").first().waitFor();
    await shot(page, "02-published");
    await button("上传新版").click();
    await input.fill(raw.content + "\n\n第二版补充了对球面边界的分析。");
    await button("开始整理").click();
    await button("重新发送").waitFor();
    const handoff = frame.getByRole("dialog", { name: "发给我的 Agent" });
    const message = await handoff.locator("textarea").inputValue();
    assert(!message.includes("第二版补充"));
    assert(message.includes("wiki_updates"));
    await button("关闭指令").click();
    assert.equal(await button("确认发布新版").count(), 0);
    const revision = (await call("notes", { action: "list" })).pending[0];
    const pending = await call("notes", { action: "get", draft_id: revision.id });
    assert.equal(pending.request.raw.revision_of, target);
    assert(pending.edit.ticket && message.includes(pending.edit.ticket));
    const prepared = await call("notes", {
      action: "prepare",
      draft_id: revision.id,
      edit_ticket: pending.edit.ticket,
      request: { wiki_updates: [{ ...wiki, slug: "mirror-boundary" }] },
    });
    assert.equal(prepared.status, "pending");
    await wake();
    await button("对照修改").click();
    await frame.getByText("当前内容", { exact: true }).waitFor();
    await button("确认发布新版").click();
    await button("版本").click();
    await button("以第 1 版新建修订").waitFor();
    await shot(page, "03-history");
    await button("以第 1 版新建修订").click();
    assert.ok((await input.inputValue()).includes("补一个例子"));
    assert.equal(await button("取消").count(), 0);
    await input.fill("修订中的内容");
    await button("返回").click();
    await button("继续编辑").click();
    assert.equal(await input.inputValue(), "修订中的内容");
    await page.keyboard.press("Escape");
    await button("确认放弃").click();
    await button("撤回").click();
    await button("确认撤回").waitFor();
    await frame.getByText("随原稿下架").nth(1).waitFor();
    assert.equal(await frame.getByText("随原稿下架").count(), 2);
    assert.equal((await call("notes", { action: "list" })).published.length, 1);
    await shot(page, "04-withdraw");
    await button("取消撤回").click();
    await button("撤回").waitFor();
    assert.equal((await call("notes", { action: "list" })).pending.length, 0);
    await button("撤回").click();
    await button("确认撤回").click();
    await button("恢复发布").waitFor();
    assert.equal((await call("notes", { action: "list" })).withdrawn.length, 1);
    await button("恢复发布").click();
    await button("确认恢复发布").click();
    await button("上传新版").waitFor();
    assert.equal((await call("notes", { action: "get", target })).editions.length, 2);
    await button("跟随 Agent").click();
    assert.equal((await show({ view: "library" })).isError, true);
    await button("跟随 Agent").click();
    assert.equal((await show({ view: "notebook", target })).isError, false);
    await button("版本").click();
    await button("以第 1 版新建修订").waitFor();
  },
);

test(
  "Notebook · dark sidebar keeps local files offline until Save, handles discard and no overflow",
  { timeout: 45000 },
  async (t) => {
    const { call, page, button, frame, show, calls, embedded } = await start(
      t,
      364,
      "overview",
      "dark",
    );
    await button("我的笔记").click();
    await button("待确认").waitFor();
    assert.equal(await button("本机").count(), 0);
    await frame.getByLabel("更多笔记").click();
    assert.equal(await button("继续选稿").count(), 0);
    assert.equal(await button("已略过").count(), 0);
    await frame.getByLabel("更多笔记").click();
    await button("上传笔记").click();
    await frame.getByLabel("选择原稿文件").setInputFiles({
      name: "2025-10-21-mirror.md",
      mimeType: "text/markdown",
      buffer: Buffer.from(raw.content),
    });
    await frame.locator('input[type="date"][value="2025-10-21"]').waitFor();
    await button("本地预览").click();
    await frame.locator(".nb-ink math").first().waitFor();
    assert.equal(calls.filter((c) => c.arguments.action === "prepare").length, 0);
    assert.equal((await show({ view: "library" })).isError, true);
    await button("继续编辑").click();
    await shot(page, "05-dark-edit");
    await button("开始整理").click();
    await button("关闭指令").click();
    await button("重新发送").waitFor();
    assert.equal(await button("确认发布").count(), 0);
    await shot(page, "06-dark-review");
    assert.equal((await call("notes", { action: "list" })).published.length, 0);
    assert.equal((await call("notes", { action: "list" })).pending.length, 1);
    for (const width of [320, 350, 380, 500, 751, 768, 1024, 1480]) {
      await page.setViewportSize({ width, height: 685 });
      assert.ok(
        await embedded.evaluate(() => {
          const b = document.querySelector(".nb-actions").getBoundingClientRect();
          return (
            document.body.scrollWidth <= innerWidth &&
            b.bottom <= innerHeight &&
            b.right <= innerWidth
          );
        }),
        "Overflow at " + width,
      );
    }
    await page.setViewportSize({ width: 364, height: 710 });
    await button("取消投稿").click();
    await button("确认取消投稿").click();
    await frame.getByText("没有待确认的笔记", { exact: true }).first().waitFor();
    const empty = await call("notes", { action: "list" });
    assert.equal(empty.pending.length + empty.published.length + empty.withdrawn.length, 0);
  },
);

test(
  "Notebook · Edit a shared Wiki from the reader, then manage the exact original",
  { timeout: 45000 },
  async (t) => {
    const { call, button, show, frame, page } = await start(t);
    const published = await call("commit", { raw, wiki_updates: [wiki] });
    assert.equal((await show({ view: "note", target: "mirror" })).isError, false);
    await button("笔记详情与操作").click();
    await button("补充 Wiki").click();
    const body = frame.getByLabel("完整正文");
    const add = "另一种理解来自球面边界上的对称性。";
    await body.fill((await body.inputValue()) + "\n\n" + add);
    await button("保存并预览").click();
    await button("对照修改").click();
    await frame.getByText(add, { exact: true }).waitFor();
    await shot(page, "07-merge");
    await button("确认发布").click();
    await frame.getByText("已发布到共学库", { exact: true }).waitFor();
    const shared = (await call("read", { targets: ["mirror"], with_sources: true })).items[0];
    assert.ok(shared.markdown.includes(add));
    assert.equal(shared.sources[0].markdown, raw.content);
    assert.equal((await show({ view: "raw", target: published.raw_path })).isError, false);
    await button("笔记详情与操作").click();
    await button("管理我的原稿").click();
    await button("上传新版").waitFor();
    await button("引用").click();
    await button("请 Agent 整理 Wiki").waitFor();
  },
);

test(
  "Notebook · an explicit shortlist publishes in study order and leaves all other items pending",
  { timeout: 50000 },
  async (t) => {
    const { call, button, frame, calls, page } = await start(t, 960);
    const ids = [];
    for (const [title, n] of [
      ["边界", 2],
      ["电流", 1],
      ["磁通", 3],
    ]) {
      const d = await call("notes", {
        action: "prepare",
        request: {
          raw: { title, content: "关于" + title + "的独立思考", note_date: "2025-10-0" + n },
          wiki_updates:
            n === 3
              ? []
              : [
                  {
                    ...wiki,
                    slug: "page-" + n,
                    markdown_body: "# " + title + "\n\n推导 {{colib:raw-citation}}",
                  },
                ],
        },
      });
      ids.push(d.id);
    }
    await button("我的笔记").click();
    await button("待确认").click();
    assert.equal(await button("批量核对").count(), 0);
    assert.equal(await frame.getByRole("button", { name: /确认发布 \d+ 篇/ }).count(), 0);
    await frame.getByRole("checkbox", { name: "全选可批量发布的笔记" }).check();
    await frame.getByText("请先在这篇笔记中完成 Wiki 整理。").waitFor();
    assert.equal(calls.filter((c) => c.arguments.action === "batch").length, 1);
    assert(await frame.getByLabel("选择「磁通」").isDisabled());
    await frame.getByLabel("选择「边界」").uncheck();
    await frame.getByLabel("选择「边界」").check();
    await button("确认发布 2 篇").waitFor();
    await shot(page, "08-shortlist");
    await button("确认发布 2 篇").click();
    await frame.getByText("已发布 2 篇笔记", { exact: true }).waitFor();
    const current = await call("notes", { action: "list" });
    assert.deepEqual(
      current.pending.map((d) => d.id),
      [ids[2]],
    );
    assert.deepEqual(
      calls
        .filter((c) => c.arguments.action === "publish_batch")
        .flatMap((c) => c.arguments.items.map((i) => i.draft_id)),
      [ids[1], ids[0]],
    );
  },
);

test("Batch review checks available writes before selecting a smaller batch, with no automatic confirmation", async (t) => {
  const { call, frame, button, calls, page } = await start(t, 390, "overview", "light", 1);
  for (const n of [2, 1]) {
    await call("notes", {
      action: "prepare",
      request: {
        raw: {
          title: "边界问题 " + n,
          content: "我想对照两种边界条件 " + n,
          note_date: "2025-01-0" + n,
        },
        wiki_updates: [
          {
            ...wiki,
            slug: "question-" + n,
            markdown_body: "# 边界问题 " + n + "\n\n一次提问 {{colib:raw-citation}}",
          },
        ],
      },
    });
  }
  await button("我的笔记").click();
  await button("待确认").click();
  await frame.getByRole("checkbox", { name: "全选可批量发布的笔记" }).check();
  await frame.getByText("当前还能发布 1 篇，其余保留在待确认区。").waitFor();
  assert(await button("确认发布 2 篇").isDisabled());
  await shot(page, "quota-hint");
  await button("刷新可用次数").click();
  await button("只选最早的 1 篇").click();
  await button("确认发布 1 篇").waitFor();
  assert.equal(await frame.getByLabel("选择「边界问题 1」").isChecked(), true);
  assert.equal(await frame.getByLabel("选择「边界问题 2」").isChecked(), false);
  assert.equal(calls.filter((c) => c.arguments.action === "confirm").length, 0);
  assert.equal((await call("notes", { action: "list" })).pending.length, 2);
  await shot(page, "quota-selection");
  await button("确认发布 1 篇").click();
  await frame.getByText("已发布 1 篇笔记", { exact: true }).waitFor();
  await button("待确认").click();
  await frame.locator(".nb-row").filter({ hasText: "边界问题 2" }).click();
  await frame.getByText(/本小时的写入次数已用完/).waitFor();
  assert.equal((await call("notes", { action: "list" })).pending.length, 1);
});

test(
  "A closed host cannot lose an accepted batch or authorize an extra item",
  { timeout: 30000 },
  async (t) => {
    const call = localService(t);
    const initial = await call("explore");
    await call("app_devices", {
      action: "seen",
      version: JSON.parse(readFileSync(new URL("../package.json", import.meta.url))).version,
    });
    for (const n of [1, 2, 3]) {
      const prepared = await call("notes", {
        action: "prepare",
        request: {
          raw: { title: "隔离稿 " + n, content: "测试原稿 " + n, note_date: "2025-02-0" + n },
          wiki_updates: [
            {
              ...wiki,
              slug: "local-" + n,
              markdown_body: "# 练习 " + n + "\n\n模拟推导 {{colib:raw-citation}}",
            },
          ],
        },
      });
      assert.ok(prepared.id);
    }
    let accepted, release;
    const ack = new Promise((resolve) => {
      accepted = resolve;
    });
    const hold = new Promise((resolve) => {
      release = resolve;
    });
    const tab = await workspace(t, initial, async (name, args) => {
      const result = await call(name, args);
      if (name === "app_notes" && args.action === "publish_batch") {
        accepted(result);
        await hold;
      }
      return result;
    });
    await tab.button("我的笔记").click();
    await tab.button("待确认").click();
    await tab.frame.getByRole("checkbox", { name: "全选可批量发布的笔记" }).check();
    await tab.frame.getByLabel("选择「隔离稿 3」").uncheck();
    await tab.button("确认发布 2 篇").click();
    const receipt = await ack;
    await tab.page.close();
    release();
    assert.equal(receipt._meta?.total, 2);
    const next = await workspace(t, await call("explore"), call);
    await next.button("我的笔记").click();
    await next.button("待确认").click();
    await next.frame.getByText("已发布 2 篇笔记", { exact: true }).waitFor();
    const shelf = await call("notes", { action: "list" });
    assert.equal(shelf.published.length, 2);
    assert.deepEqual(
      shelf.pending.map((row) => row.title),
      ["隔离稿 3"],
    );
    assert.equal(next.calls.filter((x) => x.arguments.action === "publish_batch").length, 0);
    await shot(next.page, "09-recovered");
    await next.button("收起发布结果").click();
    await next.frame.getByText("已发布 2 篇笔记", { exact: true }).waitFor({ state: "hidden" });
  },
);

test("Manual text survives reload on a storage-capable host without synchronization", async (t) => {
  const call = localService(t);
  const next = await workspace(t, await call("explore"), call);
  const { page, frame, button } = next;
  const text = "没有点开始整理，只有本机能见到这句话。";
  await button("我的笔记").click();
  await button("上传笔记").click();
  await frame.locator("textarea.nb-textarea").fill(text);
  await frame.getByText(/已暂存到本机/).waitFor();
  assert.equal(await button("返回").count(), 1);
  assert.equal(await button("取消").count(), 0);
  await button("返回").click();
  await button("继续输入").click();
  await frame.getByText(/已恢复上次输入/).waitFor();
  await page.keyboard.press("Escape");
  await button("继续输入").waitFor();
  await page.reload();
  await button("我的笔记").click();
  await frame.getByText("继续输入").click();
  await frame.getByText(/已恢复上次输入/).waitFor();
  assert.equal(await frame.locator("textarea.nb-textarea").inputValue(), text);
  assert.equal((await call("notes", { action: "list" })).pending.length, 0);
  assert.equal(next.calls.filter((c) => c.arguments.action === "prepare").length, 0);
  await shot(page, "10-local");
  await button("更多编辑操作").click();
  await button("放弃本次输入").click();
  await button("确认放弃").click();
  await button("上传笔记").click();
  assert.equal(await frame.locator("textarea.nb-textarea").inputValue(), "");
  await button("返回").click();
});
