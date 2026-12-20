import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { createHash } from "node:crypto";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { workspace } from "./panel-host.mjs";
import { laboratory } from "./laboratory.mjs";

test(
  "Isolated account · selected source → private draft → request a change → explicit review",
  { timeout: 60000 },
  async (t) => {
    const lab = await laboratory();
    t.after(lab.cleanup);
    const token = lab.identity("conway");
    await lab.start();
    const rpc = lab.request(token);
    const notes = async (action, args = {}) => {
      const result = await rpc("tools/call", { name: "notes", arguments: { action, ...args } });
      assert(!result.isError, result.content[0]?.text);
      return result.structuredContent;
    };
    const { dir, state } = sandbox(t);
    writeFileSync(
      join(state, "credentials.json"),
      JSON.stringify({ member_id: "conway", token, url: lab.host }),
    );
    const root = join(dir, "Notes");
    mkdirSync(root);
    const content = "# 轨道\n\n我认为必须从面积速度不变开始，才能理解角动量。";
    const file = join(root, "2024-10-17-Orbit.md");
    writeFileSync(file, content);
    writeFileSync(join(root, "Revision card.md"), "deck: example\n\n私人复习内容");
    const result = scan(root, state);
    const c = await client(t, state, result.batch, false);
    assert.equal((await c.agent("list")).todo.length, 0);
    const host = await open(t, c, 1240);
    host.page.setDefaultTimeout(14500);
    const { frame, button, page } = host;
    await button("开始整理 1 篇").click();
    await button("暂停").waitFor();
    // Other windows can be in the middle of a read or a manual entry
    // while the same queue is being processed.
    // Hold the next cloud list until the reader has actually left their
    // preview. The local receipt may arrive first on a slow connection.
    let hold = false, releaseList;
    const waiting = new Promise((resolve) => { releaseList = resolve; });
    t.after(() => releaseList());
    const reader = await open(t, {
      ...c,
      tool: async (name, args) => {
        if (hold && args?.review?.action === "list") await waiting;
        return c.tool(name, args);
      },
    }, 364, "dark");
    await reader.frame.locator('button[aria-label="上传笔记"]:enabled').waitFor();
    hold = true;
    await reader.frame.locator(".wb-row button").filter({ hasText: "Orbit" }).click();
    await reader.frame.locator(".nb-ink").waitFor();
    const writer = await open(t, c, 1024);
    await writer.button("上传笔记").click();
    const input = writer.frame.locator("textarea.nb-textarea");
    await input.fill("仍在输入的一句话。");
    const first = await c.agent("next");
    assert.equal(first.path, "2024-10-17-Orbit.md");
    const req = {
      wiki_updates: [
        {
          slug: "orbit",
          tags: ["orbit", "轨道", "角动量", "力学"],
          markdown_body: "# 轨道\n\n初步推导 {{colib:raw-citation}}",
        },
      ],
    };
    const pinned = { id: first.id, lease: first.lease, wiki_updates: req.wiki_updates };
    assert.equal(first.original_in_content, true);
    assert.equal(
      (
        await c.tool("organize", {
          action: "prepare",
          batch: result.batch,
          ...pinned,
          raw: { content: "篡改" },
        })
      ).isError,
      true,
    );
    assert.equal((await notes("list")).pending.length, 0);
    const receiptBefore = await c.agent("prepare", pinned);
    assert.equal(receiptBefore.state, "pending");
    const draft = { id: receiptBefore.draft_id };
    assert.equal((await c.agent("done", { id: first.id, lease: first.lease })).draft_id, draft.id);
    const full = await notes("get", { draft_id: draft.id });
    assert.equal(full.request.raw.content, content);
    assert.equal(full.request.raw.note_date, "2024-10-17");
    assert.equal(full.request.raw.title, "轨道");
    assert.equal((await notes("list")).pending.length, 1);
    assert(!JSON.stringify(full.request).includes(file));
    assert.equal((await c.agent("next")).state, "idle");
    // The review list opens on completion, without a synthetic prompt or a click.
    await frame.locator('.nb-filters button[aria-label="待确认"][aria-pressed="true"]').waitFor();
    assert.equal(await button("本机").count(), 0);
    assert.equal(host.ui.filter((m) => m.method === "ui/message").length, 1);
    await reader.button("完成阅读").waitFor();
    assert.match(await reader.frame.locator(".nb-ink").textContent(), /面积速度/);
    assert.equal(await input.inputValue(), "仍在输入的一句话。");
    assert(![...reader.ui, ...writer.ui].some((m) => m.method === "ui/message"));
    await reader.button("完成阅读").click();
    await reader.button("本机").waitFor({ state: "hidden" });
    assert.equal(await reader.button("待确认").getAttribute("aria-pressed"), "true");
    hold = false;
    releaseList();
    await reader.frame.locator(".nb-row").filter({ hasText: "轨道" }).waitFor();
    await frame.locator(".nb-row").filter({hasText:"轨道"}).click();
    await button("交给 Agent 修改").click();
    await button("保留原推导").click();
    await button("补充解释").click();
    await button("发送修改意见").click();
    await frame.getByText(/已保存修改意见/).waitFor();
    const original = await notes("get", { draft_id: draft.id });
    assert.equal(original.edit.feedback, "保留原推导，补充解释");
    assert(!JSON.stringify(host.ui).includes("私人复习内容"));
    assert(!JSON.stringify(host.ui).includes("面积速度"));
    assert.equal((await notes("list")).published.length, 0);
    req.wiki_updates[0].markdown_body =
      "# 轨道\n\n保留面积速度与角动量的推导。 {{colib:raw-citation}}";
    const revised = await notes("prepare", {
      draft_id: draft.id,
      edit_ticket: original.edit.ticket,
      request: req,
    });
    assert.notEqual(draft.id, revised.id);
    await frame.getByText("Agent 已修改 · 查看上版建议").waitFor();
    assert.equal((await notes("list")).pending.length, 1);
    await shot(page, "revised");
    await noOverflow(host);
    await button("确认发布").click();
    await frame.getByText("已发布到共学库").waitFor();
    const receipt = await notes("status", { request_ids: [first.request] });
    assert.equal(receipt.statuses[first.request], "saved");
    assert.equal((await notes("list")).published.length, 1);
    assert.equal(await button("本机").count(), 0);
    await frame.locator(".wb-row").filter({hasText:"Orbit"}).waitFor({state:"hidden"});
    assert.equal(await frame.getByRole("heading",{name:"我的笔记"}).count(),1);
    assert.equal(scan(root, state).to_read, 0);
    writeFileSync(file, content + "\n\n新的想法。");
    assert.equal(scan(root, state).to_read, 0);
    assert.equal((await c.agent("list")).todo.length, 0);
    const after = (await c.tool("app_local", { ...c.toolResult._meta, action: "list" }))._meta;
    assert.equal(after.rows.find((r) => r.title.endsWith("Orbit")).state, "changed");
    assert(!after.rows.some((r) => r.checked));
    assert.equal((await c.agent("next")).state, "idle");
  },
);

test("An empty shortlist closes locally and skipped notes remain recoverable", async (t) => {
  const { dir, state } = sandbox(t);
  const lab = await laboratory();
  t.after(lab.cleanup);
  const token = lab.identity("conway");
  await lab.start();
  writeFileSync(join(state, "credentials.json"), JSON.stringify({ member_id: "conway", token, url: lab.host }));
  const root = join(dir, "Notes");
  mkdirSync(root);
  writeFileSync(join(root, "Field.md"), "# 电场\n\n我发现这两种表示用了相同的对称性。");
  const c = await client(t, state, scan(root, state).batch, false);
  const host = await open(t, c, 1000);
  const { frame, button, ui } = host;
  await button("以后略过").click();
  await frame.getByText(/本次没有待整理的笔记/).waitFor();
  assert.equal(await button("本机").count(), 0);
  await frame.getByLabel("更多笔记").click();
  await button("筛选偏好").waitFor();
  await button("已略过").click();
  await button("撤销略过").click();
  await button("本机").click();
  await frame.locator(".wb-row").filter({ hasText: "Field" }).waitFor();
  assert.equal((await c.agent("next")).state, "idle");
  assert(!ui.some(m => m.method === "ui/message"));
  assert(!host.calls.some(c => ["submit", "prepare", "publish"].includes(c.arguments.action)));
  await noOverflow(host);
});

test("Initialization uses one dashboard, retains local selection and protects the editor", async (t) => {
  const { dir, state } = sandbox(t);
  const lab = await laboratory();
  t.after(lab.cleanup);
  const token = lab.identity("conway");
  await lab.start();
  writeFileSync(join(state, "credentials.json"), JSON.stringify({ member_id: "conway", token, url: lab.host }));
  const root = join(dir, "Notes");
  mkdirSync(root);
  writeFileSync(join(root, "Orbit.md"), "# 轨道\n\n我发现面积速度不随时间改变，为什么？");
  const { batch } = scan(root, state);
  const c = await client(t, state, batch, false);
  const home = await c.tool("dashboard", { view: "overview" });
  assert(home._meta.local_board && !home._meta.secret);
  const host = await workspace(t, null, c.tool, {
    host: { html: c.html, toolResult: home, scriptOnly: true, webmcp: true },
    viewport: { width: 360, height: 728 },
  });
  const { page, embedded, button, frame, show, ui } = host;
  page.setDefaultTimeout(8500);
  await button("我的笔记").waitFor();
  const original = await embedded.title();
  assert.equal(original, "CoLib · 看板");
  assert.equal((await show({ view: "notebook", batch })).isError, false);
  const choice = frame.locator(".wb-row input[type=checkbox]").first();
  await choice.waitFor();
  const checked = await choice.isChecked();
  await choice.click();
  await button("返回").click();
  await button("我的笔记").click();
  assert.equal(await embedded.title(), original);
  await choice.waitFor();
  assert.equal(await choice.isChecked(), !checked);
  await button("上传笔记").click();
  const input = frame.locator("textarea.nb-textarea");
  await input.fill("仍未保存的本机输入");
  await button("返回").click();
  await button("继续编辑").click();
  assert.equal(await input.inputValue(), "仍未保存的本机输入");
  assert.equal((await show({ view:"notebook", batch })).isError, true);
  await page.keyboard.press("Escape");
  await button("确认放弃").click();
  await button("返回").click();
  await button("我的笔记").waitFor();
  assert.equal(page.frames().length, 2);
  assert(!JSON.stringify(ui).includes("面积速度"));
  assert(!JSON.stringify(ui).includes(batch));
  assert(!host.calls.some(({ name, arguments: args }) =>
    name !== "app_local" && (args.batch || args.secret || args.action === "prepare")));
});


const script =
  process.env.COLIB_TEST_WORKBENCH ??
  fileURLToPath(new URL("../../src/client/workbench.py", import.meta.url));
const py = process.env.PYTHON || (process.platform === "win32" ? "python" : "python3");
const digest = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");
const site = "conway." + "1".repeat(24);

function sandbox(t) {
  const dir = mkdtempSync(join(tmpdir(), "colib-workbench-"));
  const state = join(dir, "state");
  mkdirSync(join(state, "profiles"), { recursive: true });
  writeFileSync(
    join(state, "credentials.json"),
    JSON.stringify({ member_id: "conway", token: "dummy", url: "http://127.0.0.1:1" }),
  );
  t.after(() => {
    assert.equal(dirname(dir), resolve(tmpdir()));
    rmSync(dir, { force: true, recursive: true, maxRetries: 4 });
  });
  return { dir, state };
}

function scan(root, state) {
  return JSON.parse(
    execFileSync(
      py,
      ["-I", "-B", script, "scan", root, "--scope", site, "--state-dir", state, "--offline"],
      { windowsHide: true, encoding: "utf8" },
    ),
  );
}

async function client(t, state, id, offline = true) {
  const child = spawn(
    py,
    ["-I", "-B", script, "stdio", "--board", "--state-dir", state, ...(offline ? ["--offline"] : [])],
    { windowsHide: true },
  );
  let serial = 0;
  const pending = new Map();
  createInterface({ input: child.stdout }).on("line", (line) => {
    const r = JSON.parse(line);
    pending.get(r.id)?.(r.result);
    pending.delete(r.id);
  });
  child.stderr.resume();
  t.after(async () => {
    if (child.exitCode === null) {
      const exit = once(child, "exit");
      child.stdin.end();
      await exit;
    }
  });
  const rpc = async (method, params = {}) => {
    const id = ++serial;
    const p = new Promise((resolve) => pending.set(id, resolve));
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    return p;
  };
  const tool = (name, args = {}) => rpc("tools/call", { name, arguments: args });
  const agent = async (action, args = {}) => {
    const res = await tool("organize", { batch: id, action, ...args });
    assert(!res.isError, res.content[0]?.text);
    return res.structuredContent;
  };
  await rpc("initialize", { protocolVersion: "2025-11-25" });
  const list = (await rpc("tools/list")).tools;
  {
    for (const name of ["dashboard", "organize"]) {
      const icons = list.find((t) => t.name === name).icons;
      assert.deepEqual(
        icons.map((i) => i.theme),
        ["light", "dark"],
      );
      assert.notEqual(icons[0].src, icons[1].src);
      const svg = Buffer.from(icons[0].src.split(",")[1], "base64").toString();
      assert(svg.includes("lucide-book-open") && svg.includes('fill="none"'));
      assert(svg.includes(name === "dashboard" ? "#797B7D" : "#8E8F90"));
    }
  }
  assert.equal(list.find((t) => t.name === "app_local")._meta.ui.visibility[0], "app");
  const uri = list.find((t) => t.name === "dashboard")._meta.ui.resourceUri;
  const resource = (await rpc("resources/list")).resources.find((r) => r.uri === uri);
  assert.deepEqual(resource.icons, list.find((t) => t.name === "dashboard").icons);
  const html = (await rpc("resources/read", { uri })).contents[0].text;
  assert(html.includes('rel="icon"'));
  assert.equal(list.some((t) => t.name === "workbench"), false);
  assert.equal(list.filter((t) => t._meta?.["openai/ui"]?.entrypoints).length, 2);
  assert(uri.endsWith("/panel.html"));
  assert.equal(html, readFileSync(new URL("../dist/panel.html", import.meta.url), "utf8"));
  const toolResult = await tool("dashboard", { view: "notebook", batch: id });
  assert(!toolResult.isError);
  assert(!JSON.stringify(toolResult.structuredContent).includes("secret"));
  assert((await tool("app_local", { batch: id, action: "list" })).isError);
  return { agent, tool, toolResult, html };
}

async function open(t, c, width, theme = "light", message = true) {
  const host = await workspace(t, null, c.tool, {
    host: {
      html: c.html,
      toolResult: c.toolResult,
      scriptOnly: true,
      context: { theme },
      capabilities: message ? { message: {} } : {},
    },
    colorScheme: theme,
    viewport: { width, height: width > 700 ? 845 : 732 },
  });
  host.page.setDefaultTimeout(8000);
  await host.frame.getByRole("main", { name: "我的笔记" }).waitFor();
  return host;
}

async function shot(page, label) {
  const folder = process.env.COLIB_SCREEN_DIR;
  if (!folder) return;
  mkdirSync(folder, { recursive: true });
  await page.screenshot({ path: join(folder, label + ".png") });
}
async function noOverflow(host) {
  assert.deepEqual(
    await host.embedded.evaluate(() =>
      [
        ...document.querySelectorAll(
          "body,main,header,aside,footer,.nb-stage,.nb-filters,.nb-actions,article",
        ),
      ]
        .filter((el) => el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 2)
        .map((el) => [el.className, el.scrollWidth, el.clientWidth]),
    ),
    [],
  );
}

test("On-device notebook · progress, keyboard, manual dates, retry and resume with no publication", async (t) => {
  const { dir, state } = sandbox(t);
  const lab=await laboratory();t.after(lab.cleanup);
  const token=lab.identity("conway");await lab.start();
  writeFileSync(join(state,"credentials.json"),JSON.stringify({member_id:"conway",token,url:lab.host}));
  const root = join(dir, "Vault");
  mkdirSync(root);
  writeFileSync(
    join(root, "Field.md"),
    "# 电场\n\n我发现用了相同的对称性。<script>throw 1</script>\n\n![asset](https://example.invalid/never)",
  );
  writeFileSync(join(root, "2025-01-01-Orbit.md"), "# 轨道\n\n我猜，条件可以弱化。\n\n$$x^2$$");
  writeFileSync(join(root, "Cards.md"), "#private\n\nprivate");
  const result = scan(root, state);
  assert.equal(result.count, 2);
  const c = await client(t, state, result.batch, false);
  const host = await open(t, c, 1280);
  const { frame, button, page, ui } = host;
  assert.equal((await c.agent("list")).remaining, 0);
  await frame.getByText("2 篇 · 仅本机可见").waitFor();
  assert.equal(await frame.locator(".wb-row input:checked").count(), 2);
  await button("取消全选").click();
  await button("开始整理").waitFor();
  await button("已发布").click();
  assert.equal(await button("本机").count(), 0);
  await frame.getByLabel("更多笔记").click();
  await button("继续选稿").click();
  await frame.getByRole("checkbox", { name: "全选", exact: true }).click();
  await button("开始整理 2 篇").waitFor();
  await button("待确认").click();
  await button("本机").click();
  assert.equal(ui.filter((m) => m.method === "ui/message").length, 0);
  await button("改日期").click();
  const dialog = frame.getByRole("dialog", { name: "批量更改日期" });
  await dialog.getByLabel("批量学习日期").fill("2025-01-02");
  await dialog.getByRole("button", { name: "应用到 1 篇" }).click();
  await button("开始整理 2 篇").click();
  await button("暂停").waitFor();
  assert.equal(ui.filter((m) => m.method === "ui/message").length, 1);
  assert(!JSON.stringify(ui).includes("Field.md"));
  await button("暂停").click();
  await button("继续").waitFor();
  await button("待确认").click();
  await button("本机").click();
  assert.equal(ui.filter((m) => m.method === "ui/message").length, 1);
  assert.equal((await c.agent("next")).state, "paused");
  await button("继续").click();
  await button("暂停").waitFor();
  const first = await c.agent("next");
  assert.equal(first.date, "2025-01-01");
  assert.equal((await c.agent("next")).state, "busy");
  await c.agent("failed", { id: first.id, lease: first.lease, message: "可重试的异常" });
  await frame.getByText("可重试的异常", { exact: true }).waitFor();
  await button("已发布").click();
  await button("本机").click();
  await button("重新接手").click();
  await frame.getByText("可重试的异常", { exact: true }).waitFor({ state: "hidden" });
  const again = await c.agent("next");
  assert.equal(again.request, first.request);
  assert.notEqual(again.lease, first.lease);
  assert.equal((await c.agent("check", { id: again.id, lease: again.lease })).state, "authorized");
  assert.equal(scan(root, state).to_read, 0);
  await shot(page, "queue");
  await noOverflow(host);
  const narrow = await open(t, c, 320, "dark", false);
  await noOverflow(narrow);
  await narrow.frame.locator(".wb-row").getByText("2025-01-01-Orbit", { exact: true }).click();
  await narrow.button("重新接手").click();
  await narrow.frame.getByLabel("Agent 指令").waitFor();
  await narrow.button("关闭指令").click();
  await noOverflow(narrow);
  await narrow.button("返回清单").click();
  await narrow.button("筛选偏好").click();
  await narrow.frame.getByRole("dialog", { name: "筛选偏好" }).waitFor();
  await shot(narrow.page, "preferences");
  assert(!narrow.calls.some((x) => x.arguments.review?.action === "prepare"));
});

// Optional acceptance against an owner's existing local scan. Only the
// profile is copied to an isolated temporary home. Use a dead loopback URL,
// an offline bridge and DNS-blocked browser. No live credentials or drafts.
const reference = process.env.COLIB_READONLY_REFERENCE;
const profile = process.env.COLIB_READONLY_PROFILE;
test(
  "Real workspace · read-only selection and incremental re-open",
  { skip: !profile || !reference, timeout: 90000 },
  async (t) => {
    const { state } = sandbox(t);
    const raw = readFileSync(profile);
    const root = JSON.parse(raw.toString("utf8")).root_dir;
    writeFileSync(join(state, "profiles", "isolated.json"), raw);
    const entries = new Map();
    let group;
    for (const line of readFileSync(reference, "utf8").split(/\r?\n/)) {
      const section = line.match(/^## (\d)\./);
      if (section) group = ["pick", "review", "review", "skip"][Number(section[1]) - 1];
      const href = line.match(/<file:\/\/\/[^>]+>/);
      if (!href || !group) continue;
      const path = fileURLToPath(href[0].slice(1, -1));
      const rel = relative(root, path);
      assert(!rel.startsWith("..") && resolve(root, rel) === path);
      entries.set(rel.split(sep).join("/"), {
        path,
        group,
        sha: digest(path),
        reason: line.split("|").at(-2).trim(),
      });
    }
    assert.equal(entries.size, 76);
    const before = digest(profile);
    const result = scan(root, state);
    assert.equal(result.count, entries.size);
    assert(result.to_read > 0 && result.to_read < entries.size / 2);
    assert.equal(result.limited, false);
    assert.equal(result.reference_dates, 21);
    const c = await client(t, state, result.batch);
    assert.equal(c.toolResult._meta.offline, true);
    const ui = async (args) =>
      (await c.tool("app_local", { ...c.toolResult._meta, ...args }))._meta;
    const host = await open(t, c, 1360);
    const { frame, button } = host;
    await frame.getByText("还在核对 " + result.to_read + " 篇 · 可先选择").waitFor();
    // Compare the complete local view against the allowlisted originals.
    // Do not print a filename, a body, a hash or a private screenshot.
    const beforeRows = (await ui({ action: "list" })).rows;
    const notSeen = new Set(entries.values());
    const mapped = new Map();
    for (const row of beforeRows) {
      const data = await ui({ action: "preview", id: row.id });
      const entry = Array.from(notSeen).find(
        (e) => data.text === readFileSync(e.path, "utf8").replace(/^\uFEFF/, ""),
      );
      assert(entry, "Unexpected or changed preview.");
      mapped.set(row.id, entry);
      notSeen.delete(entry);
    }
    assert.equal(notSeen.size, 0);
    let read = 0;
    while (read < result.to_read) {
      const { todo, scan } = await c.agent("list");
      assert(todo.length);
      const items = [];
      for (const item of todo.slice(0, 12)) {
        const entry = entries.get(item.path);
        assert(entry, "Unexpected source outside the reference.");
        assert(mapped.get(item.id) === entry, "Source selection mismatch.");
        items.push({ id: item.id, group: entry.group, reason: entry.reason });
      }
      await c.agent("classify", { scan, items });
      read += items.length;
    }
    await frame.getByText("76 篇 · 仅本机可见").waitFor();
    const batch = await ui({ action: "list" });
    const candidates = batch.rows.filter((r) => r.group !== "skip");
    const retained = candidates.filter((r) => mapped.get(r.id).group !== "skip").length;
    assert.equal(retained, 31);
    assert(candidates.length <= retained + 2);
    assert(batch.rows.every((r) => r.ranked));
    assert.equal(batch.rows.filter((r) => r.hint_kind === "建题").length, 7);
    assert.equal(batch.rows.filter((r) => r.hint_kind === "建卡").length, 14);
    assert(batch.rows.every((r) => r.auto_date && r.date === batch.today));
    assert(batch.rows.every((r) => !r.checked || !r.flags.includes("local-path")));
    const n = batch.rows.filter((r) => r.checked).length;
    assert.equal(await frame.locator(".wb-row input:checked").count(), n);
    const sample = candidates.find((r) => r.checked).title;
    await frame.getByText(sample, { exact: true }).first().click();
    await frame.locator(".nb-ink").waitFor();
    await noOverflow(host);
    assert(await button("开始整理 " + n + " 篇").isDisabled());
    await button("取消全选").click();
    await button("开始整理").waitFor();
    await frame.getByLabel("搜索候选").fill(sample);
    await frame.getByRole("checkbox", { name: "全选搜索结果" }).click();
    await button("开始整理 1 篇").waitFor();
    await button("改日期").click();
    const modal = frame.getByRole("dialog", { name: "批量更改日期" });
    await modal.getByLabel("批量学习日期").fill("2024-02-29");
    await modal.getByRole("button", { name: "应用到 1 篇" }).click();
    await frame.getByRole("button", { name: "恢复默认" }).waitFor();
    const updated = await ui({ action: "list" });
    assert.equal(updated.rows.find((r) => r.checked).date, "2024-02-29");
    const second = scan(root, state);
    assert.equal(second.to_read, 0);
    assert.equal(second.batch, result.batch);
    assert.equal((await ui({ action: "list" })).rows.filter((r) => r.checked).length, 1);
    for (const width of [320, 390, 760, 1440]) {
      const narrow = await open(t, c, width, "dark");
      await narrow.button("开始整理 1 篇").waitFor();
      await noOverflow(narrow);

      await narrow.frame.getByText(sample, { exact: true }).first().click();
      await narrow.frame.locator(".nb-ink").waitFor();
      await noOverflow(narrow);

      assert(!narrow.calls.some((x) => x.arguments.action === "review"));
    }
    assert.equal((await c.agent("next")).state, "idle");
    assert(
      !host.calls.some((x) => x.arguments.action === "review" || x.arguments.action === "submit"),
    );
    assert(!host.ui.some((x) => x.method === "ui/message"));
    for (const e of entries.values()) assert(digest(e.path) === e.sha, "Source modified");
    assert.equal(digest(profile), before);
    assert.deepEqual(readdirSync(join(state, "profiles")), ["isolated.json"]);
    console.log(
      "Read-only acceptance: 76/76 unchanged, " +
        read +
        " cached judgments replayed, " +
        candidates.length +
        " candidates, " +
        n +
        " selected, 21 hints, zero re-analysis or sync.",
    );
  },
);

test("Visible selection · click, shift range, drag in both directions, rapid input and bulk dates", async (t) => {
  const { dir, state } = sandbox(t);
  const root = join(dir, "Ideas");
  mkdirSync(root);
  for (let n = 0; n < 9; n++) {
    const name = (n < 5 ? "Alpha" : "Beta") + n;
    writeFileSync(
      join(root, name + ".md"),
      "# 想法 " + n + "\n\n我猜这个结论可以推广到 " + n + " 维。",
    );
  }
  const result = scan(root, state);
  const c = await client(t, state, result.batch);
  const host = await open(t, c, 1140);
  const { frame, button, page } = host;
  const selected = () => frame.locator(".wb-row input:checked").count();
  const box = (n) => frame.locator(".wb-row input").nth(n);
  const visible = frame.getByRole("checkbox", { name: "全选", exact: true });
  await visible.waitFor();
  assert.equal(await selected(), 9);
  await visible.click();
  assert.equal(await selected(), 0);
  await box(1).focus();
  await box(1).press("Space");
  await box(3).click({ modifiers: ["Shift"] });
  assert.equal(await selected(), 3);
  assert.equal(await visible.evaluate((input) => input.indeterminate), true);
  const drag = async (a, b) => {
    const p = await box(a).boundingBox(),
      q = await box(b).boundingBox();
    await page.mouse.move(p.x + p.width / 2, p.y + p.height / 2);
    await page.mouse.down();
    await page.mouse.move(q.x + q.width / 2, q.y + q.height / 2, { steps: 10 });
    await page.mouse.up();
  };
  await drag(4, 7);
  assert.equal(await selected(), 7);
  await drag(6, 2);
  assert.equal(await selected(), 2);
  await frame.getByLabel("搜索候选").fill("Alpha");
  const found = frame.getByRole("checkbox", { name: "全选搜索结果", exact: true });
  await found.click();
  assert.equal(await selected(), 5);
  await button("开始整理 5 篇").waitFor();
  await found.click();
  assert.equal(await selected(), 0);
  await button("开始整理").waitFor();
  await frame.getByLabel("搜索候选").fill("");
  await frame.locator(".wb-row input").evaluateAll((nodes) => {
    for (const n of [0, 1, 2, 3, 4, 5, 6, 7, 8]) nodes[n].click();
  });
  await button("开始整理 8 篇").waitFor();
  await button("改日期").click();
  await frame.getByLabel("批量学习日期").fill("2024-02-29");
  await button("应用到 8 篇").click();
  await button("改日期").click();
  await frame.getByRole("dialog").getByRole("button", { name: "取消", exact: true }).click();
  const now = (await c.tool("app_local", { ...c.toolResult._meta, action: "list" }))._meta;
  assert.equal(now.rows.filter((r) => r.checked && r.date === "2024-02-29").length, 8);
  assert.equal(now.rows.filter((r) => !r.checked && r.auto_date).length, 1);
  await noOverflow(host);
  await shot(page, "selection");
  assert.equal((await c.agent("next")).state, "idle");
  assert(!host.ui.some((m) => m.method === "ui/message"));
});

test("More than 50 selected notes can be reduced to one batch locally without starting it", async (t) => {
  const { dir, state } = sandbox(t);
  const root = join(dir, "Thoughts");
  mkdirSync(root);
  for (let i = 0; i < 54; i++)
    writeFileSync(join(root, "Idea" + i + ".md"), "我猜还有另一种证明 " + i + "。");
  const result = scan(root, state);
  const c = await client(t, state, result.batch);
  const host = await open(t, c, 390);
  const { frame, button } = host;
  await button("开始整理 50 篇").waitFor();
  const all = frame.getByRole("checkbox", { name: "全选", exact: true });
  await all.click();
  await button("只选前 50 篇").click();
  await button("开始整理 50 篇").waitFor();
  assert.equal(await frame.locator(".wb-row input:checked").count(), 50);
  await noOverflow(host);
  assert.equal((await c.agent("next")).state, "idle");
  assert(!host.ui.some((m) => m.method === "ui/message"));
});
