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
    const items = (await c.agent("list")).todo.map(({ id, path }) => ({
      id,
      group: path.includes("Orbit") ? "pick" : "skip",
      reason: "分离推导与复习卡片。",
    }));
    await c.agent("classify", { scan: result.scan, items });
    const host = await open(t, c, 1240);
    host.page.setDefaultTimeout(14500);
    const { frame, button, page } = host;
    await button("全选推荐").click();
    await button("交给 Agent 整理 1").click();
    await button("暂停").waitFor();
    const first = await c.agent("next");
    assert.equal(first.path, "2024-10-17-Orbit.md");
    const req = {
      raw: { content, title: "Orbit", note_date: first.date },
      wiki_updates: [
        {
          slug: "orbit",
          tags: ["orbit", "轨道", "角动量", "力学"],
          markdown_body: "# 轨道\n\n初步推导 {{colib:raw-citation}}",
        },
      ],
    };
    const draft = await notes("prepare", { request: req, request_id: first.request });
    assert.equal((await c.agent("done", { id: first.id, lease: first.lease })).draft_id, draft.id);
    assert.equal((await c.agent("next")).state, "idle");
    await button("核对草稿").click();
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
    await button("本次整理").click();
    await frame.getByText("原稿未变，无需重复整理。").waitFor();
    assert.equal(scan(root, state).to_read, 0);
    writeFileSync(file, content + "\n\n新的想法。");
    assert.equal(scan(root, state).to_read, 1);
    assert.equal((await c.agent("list")).todo.length, 1);
    assert.equal((await c.agent("next")).state, "idle");
  },
);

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
    ["-I", "-B", script, "stdio", "--state-dir", state, ...(offline ? ["--offline"] : [])],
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
  if (process.env.COLIB_TEST_WORKBENCH) {
    for (const name of ["workbench", "organize"]) {
      const icons = list.find((t) => t.name === name).icons;
      assert.deepEqual(
        icons.map((i) => i.theme),
        ["light", "dark"],
      );
      assert.notEqual(icons[0].src, icons[1].src);
    }
  }
  assert.equal(list.find((t) => t.name === "app_local")._meta.ui.visibility[0], "app");
  const uri = list.find((t) => t.name === "workbench")._meta.ui.resourceUri;
  const html = (await rpc("resources/read", { uri })).contents[0].text;
  const toolResult = await tool("workbench", { batch: id });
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
  await host.frame.getByRole("main", { name: "本次整理" }).waitFor();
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
  const { todo } = await c.agent("list");
  await frame.getByText("已分析 0 / 2 篇").waitFor();
  await c.agent("classify", {
    scan: result.scan,
    items: todo.map(({ id }) => ({ id, group: "pick", reason: "完整推导与个人疑问。" })),
  });
  await frame.getByText("已分析 2 篇 · 仅本机可见").waitFor();
  assert.equal(await frame.getByRole("checkbox", { checked: true }).count(), 0);
  await button("全选推荐").click();
  await button("交给 Agent 整理 2").click();
  await frame.getByRole("dialog").getByLabel("Field 学习日期").fill("2025-01-02");
  await frame.getByRole("dialog").getByRole("button", { name: "交给 Agent 整理 2" }).click();
  await button("暂停").waitFor();
  assert.equal(ui.filter((m) => m.method === "ui/message").length, 1);
  assert(!JSON.stringify(ui).includes("Field.md"));
  await button("暂停").click();
  await button("继续").waitFor();
  assert.equal((await c.agent("next")).state, "paused");
  await button("继续").click();
  await button("暂停").waitFor();
  const first = await c.agent("next");
  assert.equal(first.date, "2025-01-01");
  assert.equal((await c.agent("next")).state, "busy");
  await c.agent("failed", { id: first.id, lease: first.lease, message: "可重试的异常" });
  await frame.getByText("可重试的异常", { exact: true }).waitFor();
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
  assert(!narrow.calls.some((x) => x.arguments.action === "review"));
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
    assert.equal(result.to_read, 76);
    assert.equal(result.limited, false);
    assert.equal(result.reference_dates, 21);
    const c = await client(t, state, result.batch);
    assert.equal(c.toolResult._meta.offline, true);
    const ui = async (args) =>
      (await c.tool("app_local", { ...c.toolResult._meta, ...args }))._meta;
    const host = await open(t, c, 1360);
    const { frame, button, page } = host;
    await frame.getByText("已分析 0 / 76 篇").waitFor();
    let read = 0;
    while (read < 76) {
      const { todo, scan } = await c.agent("list");
      assert(todo.length);
      const items = [];
      for (const item of todo.slice(0, 12)) {
        const entry = entries.get(item.path);
        assert(entry, "Unexpected source outside the reference.");
        const data = await ui({ action: "preview", id: item.id });
        assert(
          data.text === readFileSync(entry.path, "utf8").replace(/^\uFEFF/, ""),
          "Preview changed the original",
        );
        items.push({ id: item.id, group: entry.group, reason: entry.reason });
      }
      await c.agent("classify", { scan, items });
      read += items.length;
    }
    await frame.getByText("已分析 76 篇 · 仅本机可见").waitFor();
    const batch = await ui({ action: "list" });
    assert.deepEqual(
      ["pick", "review", "skip"].map((g) => batch.rows.filter((r) => r.group === g).length),
      [4, 27, 45],
    );
    assert.equal(batch.rows.filter((r) => r.hint_kind === "建题").length, 7);
    assert.equal(batch.rows.filter((r) => r.hint_kind === "建卡").length, 14);
    assert.equal(batch.rows.filter((r) => r.date).length, 0);
    assert.equal(await frame.getByRole("checkbox", { checked: true }).count(), 0);
    const sample = batch.rows.find((r) => r.group === "pick").title;
    await frame.getByText(sample, { exact: true }).first().click();
    await frame.locator(".nb-ink").waitFor();
    await noOverflow(host);
    await shot(page, "private-desktop");
    await button("全选推荐").click();
    await button("交给 Agent 整理 4").click();
    await frame.getByRole("dialog", { name: "核对学习日期" }).waitFor();
    assert(await button("还有 4 篇缺少日期").isDisabled());
    await button("关闭").click();
    await frame.getByLabel("搜索候选").fill(sample);
    await frame.getByRole("checkbox", { name: "选择 " + sample, exact: true }).click();
    await button("交给 Agent 整理 3").waitFor();
    const second = scan(root, state);
    assert.equal(second.to_read, 0);
    assert.equal(second.batch, result.batch);
    assert.equal((await ui({ action: "list" })).rows.filter((r) => r.checked).length, 3);
    for (const width of [320, 390, 760, 1440]) {
      const narrow = await open(t, c, width, "dark");
      await narrow.button("交给 Agent 整理 3").waitFor();
      await noOverflow(narrow);
      if (width === 390) await shot(narrow.page, "private-narrow");
      await narrow.frame.getByText(sample, { exact: true }).first().click();
      await narrow.frame.locator(".nb-ink").waitFor();
      await noOverflow(narrow);
      if (width === 1440) await shot(narrow.page, "private-dark");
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
      "Read-only acceptance: 76/76 byte-identical, 4/27/45 reviewed, 21 creation hints, 0 repeated analyses, no draft or publish.",
    );
  },
);
