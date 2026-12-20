// Run npm run build and npm run test:ui. Set CHROME_PATH to use another Chromium binary.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { browser, origin, pages, panel, workspace } from "./panel-host.mjs";
const members = ["xavier", "conway"].map((id) => ({
  id,
  display_name: id,
  light_color: "#217ddd",
  dark_color: "#93bbf9",
  role: "member",
}));
const node = (slug, label, kind = "concept") => ({
  id: kind + ":" + slug,
  kind,
  slug,
  label,
  path: "wiki/" + slug + ".md",
  contributors: ["xavier"],
  created_at: "2026-12-14",
});
const potential = node("potential", "电势");
const gauss = node("gauss-law", "高斯定律");
const gap = node("boundary", "边界条件", "gap");
const data = {
  mode: "global",
  schema_version: 3,
  today: "2026-12-15",
  members,
  bounties: [],
  graph: {
    nodes: [potential, gauss, gap],
    edges: [gauss, gap].map((n) => ({
      source: potential.id,
      target: n.id,
      kind: n === gap ? "gap" : "wikilink",
    })),
  },
  heatmap: [
    { date: "2026-12-14", entries: [{ member_id: "xavier", summary: "电势" }] },
    { date: "2026-12-15", entries: [] },
  ],
  books: Array.from({ length: 7 }, (_, i) => ({
    id: "book-" + i,
    title: "教材第" + (i + 1) + "册",
    pages: 2,
    uploader_id: "xavier",
    readers: [],
  })),
  latest_receipt: {
    member_id: "xavier",
    commit_hash: "ab1234567890",
    text: "共享 Wiki 提交",
    reverted: false,
  },
};
const sources = members.map(({ id }) => ({
  path: "raw/" + id + "/2026/2026-12-14-test.md",
  member_id: id,
  title: "演算",
  updated: "2026-12-14",
}));
const note = (n) => ({
  mode: "note",
  members,
  raw_sources: sources,
  related: [],
  polished: {
    ...n,
    title: n.label,
    tags: ["电势"],
    updated: data.today,
    markdown:
      "# " +
      n.label +
      "\n\n## 定义\n\n$E=0$，参见 [[gauss-law|高斯定律]]。\n\n~~~md\n## 示例代码\n~~~\n\n### 极限情形\n",
  },
});
const error = (text) => ({ isError: true, content: [{ type: "text", text }] });

test("Selection fallback uses local defaults with no server-side candidate list", async t=>{
  const live=liveHost();
  const {frame,show,calls,button,ui}=await workspace(t,live.data,(name,args)=>{
    if(name==="app_notes")return {content:[],_meta:{viewer_id:live.data.viewer_id,pending:[],published:[],withdrawn:[]}};
    return live.action(name,args);
  },{host:{webmcp:true,scriptOnly:true,capabilities:{message:{}}}});
  const items=[
    {id:"a1",title:"特别推导",reason:"个人论证",group:"pick",date:"2026-01-02"},
    {id:"b2",title:"暂缓卡片",reason:"复习卡",group:"skip"},
  ];
  assert.equal((await show({view:"selection",items:[{...items[0],checked:true}]})).isError,true);
  assert.equal((await show({view:"selection",items:[{...items[0],date:"2026-02-30"}]})).isError,true);
  assert.equal((await show({view:"selection",items})).isError,false);
  await frame.getByLabel("选择 特别推导").waitFor();
  assert(await frame.getByLabel("选择 特别推导").isChecked());
  assert(!await frame.getByLabel("选择 暂缓卡片").isChecked());
  await frame.getByRole("checkbox",{name:"全选",exact:true}).click();
  assert.equal(await frame.getByLabel("暂缓卡片 学习日期").inputValue(),new Date().toISOString().slice(0,10));
  await frame.getByLabel("选择 暂缓卡片").uncheck();
  assert.equal((await show({view:"global"})).isError,true);
  await button("开始整理 1 篇").click();
  await frame.getByRole("main",{name:"我的笔记"}).waitFor();
  await frame.getByRole("button",{name:"待确认", pressed:true}).waitFor();
  const message=ui.find(r=>r.method==="ui/message");
  assert.match(message.params.content[0].text,/特别推导/);
  assert.doesNotMatch(message.params.content[0].text,/暂缓卡片/);
  assert.doesNotMatch(JSON.stringify(calls),/特别推导|暂缓卡片/);
});

test("Ask about selected Wiki text only after an explicit click",async t=>{
  const live=liveHost();
  const {frame,button,ui,embedded}=await workspace(t,{...note(potential),revision:initialClock},live.action,
    {host:{capabilities:{message:{}}}});
  await frame.locator(".note-body h2").first().waitFor();
  await embedded.evaluate(async ()=>{
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    const el=document.querySelector(".note-body h2");
    el.closest(".note-body").focus();
    const selection=window.getSelection();
    const range=document.createRange();
    range.selectNodeContents(el);
    selection.removeAllRanges();
    selection.addRange(range);
  });
  await button("解释选段").waitFor();
  assert(!ui.some(x=>x.method==="ui/message"));
  await button("解释选段").click();
  await frame.getByText("已发给当前对话",{exact:true}).waitFor();
  await button("解释选段").waitFor({state:"hidden"});
  const msg=ui.find(x=>x.method==="ui/message").params.content[0].text;
  assert.match(msg,/定义/);
  assert.match(msg,/wiki\/potential.md/);
  assert.doesNotMatch(msg,/极限情形/);
});

test(
  "A resumed tab retries a failed initial read on its own bridge and accepts a late host result",
  { timeout: 15000 },
  async (t) => {
    for (const entry of ["dashboard", "explore"]) {
      let reads = 0;
      let finish, retried;
      const pending = new Promise((resolve) => {
        finish = resolve;
      });
      const reading = new Promise((resolve) => {
        retried = resolve;
      });
      const { frame, button, calls, ui, notify, page } = await workspace(
        t,
        null,
        () => {
          if (++reads === 1) return error("offline");
          retried();
          return pending;
        },
        {
          host: {
            context: { toolInfo: { tool: { name: entry, inputSchema: { type: "object" } } } },
          },
        },
      );
      await button("重试").click();
      await frame.getByRole("status").filter({ hasText: "正在读取" }).waitFor();
      await reading;
      if (entry === "explore") await notify(note(gauss));
      finish({ ...data, mode: entry === "explore" ? "global" : "overview" });
      if (entry === "explore") {
        await frame.getByRole("heading", { name: "高斯定律", exact: true }).waitFor();
        await page.waitForTimeout(85);
        assert.equal(await frame.locator(".graph-card").count(), 0);
      } else {
        await button("概念 · 电势").waitFor();
      }
      assert.deepEqual(
        calls.map((c) => c.name),
        [entry, entry],
      );
      assert.ok(calls.every((c) => !c.arguments.update_focus));
      assert.equal(ui.filter((m) => m.method === "ui/initialize").length, 1);
    }
  },
);

test("Wiki search, outline, lazy raw cache, history and narrow layout", async (t) => {
  let attempts = 0;
  const { page, frame, button, calls } = await workspace(t, data, (name, args) => {
    if (name === "dashboard") return note(args.path === gauss.path ? gauss : potential);
    if (name === "app_raw_note") {
      if (++attempts === 1) return error("原稿暂不可用");
      const source = sources.find((s) => s.path === args.path);
      return { ...source, markdown: "# " + source.member_id + " 的演算" };
    }
  });
  const tab = (name) => frame.getByRole("tab", { name });
  const search = frame.getByLabel("查找图谱节点");
  await search.fill("potential");
  await search.press("Enter");
  await frame.locator("math").waitFor();
  await frame.getByLabel("跳转到章节").waitFor();
  assert.equal(calls[0].arguments.update_focus, false);
  assert.equal(attempts, 0);
  assert.equal(await frame.getByLabel("跳转到章节").locator("option").count(), 4);
  await button("并排对照").click();
  await frame.getByText("原稿暂不可用").waitFor();
  await button("重试").click();
  await frame.getByText("xavier 的演算").waitFor();
  await tab("润色笔记").click();
  await button("并排对照").click();
  await frame.getByText("xavier 的演算").waitFor();
  assert.equal(attempts, 2);
  await frame.locator(".reading-body").getByRole("button", { name: "高斯定律" }).click();
  await frame.getByRole("heading", { name: "高斯定律" }).first().waitFor();
  await button("返回").click();
  await button("并排对照").click();
  await page.setViewportSize({ width: 340, height: 700 });
  await button("并排对照").waitFor({ state: "detached" });
  assert.equal(await frame.locator("body").evaluate((el) => el.scrollWidth), 340);
});

test("Chinese title links jump to a rendered heading and Back restores the original paragraph", async (t) => {
  const text = Array.from({ length: 35 }, (_, i) => "这是一段用于定位的演算过程 " + i + "。").join(
    "\n\n",
  );
  const { frame, button, calls } = await workspace(t, data, (name, args) => {
    if (name !== "dashboard") return;
    const root = args.path === potential.path;
    const res = note(root ? potential : gauss);
    res.related = root ? [gauss] : [potential];
    res.polished.markdown = root
      ? "# 电势\n\n[[#出发点|跳到出发点]]\n\n" +
        text +
        "\n\n## 出发点\n\n[[高斯定律#应用|沿链接读应用]]\n\n" +
        text
      : "# 高斯定律\n\n" + text + "\n\n## 应用\n\n" + text;
    return res;
  });
  await button("概念 · 电势").click();
  const body = frame.locator(".reading-body");
  await button("跳到出发点").click();
  const offset = await body.evaluate((el) => el.scrollTop);
  assert.ok(offset > 500);
  assert.equal(calls.length, 1);
  await button("沿链接读应用").click();
  await frame.getByRole("heading", { name: "应用", exact: true }).waitFor();
  assert.equal(calls.length, 2);
  assert.deepEqual(calls[1].arguments, { view: "note", path: gauss.path, update_focus: false });
  const top = await body.evaluate(
    (el) => el.querySelector("h2").getBoundingClientRect().top - el.getBoundingClientRect().top,
  );
  assert.ok(Math.abs(top - 12) < 1.5, "scrolled to heading, not article start: " + top);
  await button("返回").click();
  await button("沿链接读应用").waitFor();
  assert.ok(Math.abs(offset - (await body.evaluate((el) => el.scrollTop))) < 1);
  assert.equal(calls.length, 2);
});

test("Gap drafts survive errors and only an administrator can confirm a revert", async (t) => {
  let tries = 0;
  const { frame, button, calls, notify } = await workspace(t, data, (name, args) => {
    if (name === "app_open_bounty") {
      if (++tries === 1) return error("模拟发布失败");
      return {
        bounty_id: "Q-001",
        dashboard: {
          ...data,
          bounties: [
            {
              title: args.title,
              id: "Q-001",
              author_id: "xavier",
              created_at: data.today,
              status: "open",
            },
          ],
        },
      };
    }
    if (name === "app_revert")
      return {
        dashboard: {
          ...data,
          can_revert: true,
          latest_receipt: { ...data.latest_receipt, reverted: true },
        },
      };
  });
  await button("缺口 · 边界条件").click();
  const draft = frame.getByLabel("悬赏问题描述");
  await draft.fill("如何确定边界条件？");
  await button("咖啡").click();
  await button("前两名获采纳者").click();
  await button("发布悬赏").click();
  await frame.getByText("模拟发布失败").waitFor();
  assert.equal(await draft.inputValue(), "如何确定边界条件？");
  assert.equal(await button("咖啡").getAttribute("aria-pressed"), "true");
  await button("发布悬赏").click();
  await frame.getByText("如何确定边界条件？").waitFor();
  assert.equal(calls[1].arguments.gap_slug, gap.slug);
  assert.equal(calls[1].arguments.reward, "coffee");
  assert.equal(calls[1].arguments.reward_scope, "first_two");
  assert.equal(await button("回滚").count(), 0);
  await notify({ ...data, can_revert: true });
  await button("回滚").click();
  await button("取消").click();
  assert.equal(calls.length, 2);
  await button("回滚").click();
  await button("确认回滚").click();
  await frame.getByText(/已回滚 ·/).waitFor();
  assert.equal(calls[2].arguments.target, data.latest_receipt.commit_hash);
  assert.equal(await button("回滚").count(), 0);
});

test("Small sidebar can open later books and reuse PDF slices after zooming", async (t) => {
  const { page, frame, button, calls } = await workspace(
    t,
    { ...data, mode: "overview" },
    async (name, args) => {
      if (name === "dashboard")
        return {
          mode: "pdf",
          book_slug: args.book_slug,
          title: "教材第六册",
          page: 1,
          total_pages: 2,
          chapters: [],
          members,
        };
      if (name === "app_pdf_page")
        return { page: args.page, pdf_base64: args.page === 2 ? longPdf : pdf };
    },
    { host: { scriptOnly: true } },
  );
  const sheet = await browser.newPage();
  await sheet.setContent("<h1>CoLib</h1>");
  const pdf = (await sheet.pdf()).toString("base64");
  // An unusually tall scan must stay scrollable without an oversized bitmap.
  const longPdf = (await sheet.pdf({ width: "80px", height: "3360px", pageRanges: "1" })).toString(
    "base64",
  );
  await sheet.close();
  await page.setViewportSize({ width: 340, height: 740 });
  await button("更多书籍").click();
  assert.equal(await frame.getByRole("button", { name: /^预览《/ }).count(), 7);
  const find = frame.getByLabel("查找馆藏");
  await find.fill("第6册");
  await find.press("Enter");
  const canvas = frame.locator('[data-pdf-page][aria-current="page"] canvas');
  await canvas.waitFor();
  assert.equal(calls[0].arguments.book_slug, "book-5");
  const width = await canvas.evaluate((el) => el.width);
  await button("放大").click();
  const embedded = page.frames().find((f) => f.url() === origin + "panel");
  await embedded.waitForFunction(
    (previous) =>
      document.querySelector('[data-pdf-page][aria-current="page"] canvas').width > previous,
    width,
  );
  await button("恢复适合页宽").click();
  await embedded.waitForFunction(
    (previous) =>
      document.querySelector('[data-pdf-page][aria-current="page"] canvas').width === previous,
    width,
  );
  const number = frame.getByLabel("页码", { exact: true });
  await number.fill("2.1");
  await number.press("Enter");
  assert.equal(await number.inputValue(), "1");
  await number.fill("2");
  await number.press("Escape");
  assert.equal(await number.inputValue(), "1");
  const region = frame.getByRole("region", { name: /方向键翻页/ });
  await region.press("ArrowRight");
  await frame.locator('[data-pdf-page="2"][aria-current="page"]').waitFor();
  assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "2");
  await canvas.waitFor();
  await embedded.waitForFunction(
    () => document.querySelector('[data-pdf-page][aria-current="page"] canvas').clientHeight > 8192,
  );
  assert.ok(await canvas.evaluate((el) => el.height <= 8192 && el.width * el.height <= 8_388_608));
  await region.evaluate((el) => {
    el.scrollTop = 8000;
  });
  assert.equal(await region.evaluate((el) => el.scrollTop), 8000);
  await button("上一页").click();
  await frame.locator('[data-pdf-page="1"][aria-current="page"]').waitFor();
  assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "1");
  await canvas.waitFor();
  assert.equal(await region.evaluate((el) => el.scrollTop), 0);
  await number.fill("２");
  await number.press("Enter");
  await frame.locator('[data-pdf-page="2"][aria-current="page"]').waitFor();
  assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "2");
  await region.press("ArrowLeft");
  await frame.locator('[data-pdf-page="1"][aria-current="page"]').waitFor();
  assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "1");
  await canvas.waitFor();
  assert.deepEqual(
    calls.filter((c) => c.name === "app_pdf_page").map((c) => c.arguments.page),
    [1, 2],
  );
});

test("Read-only Pages supports map keyboard navigation without a host", async (t) => {
  const page = await browser.newPage({ reducedMotion: "reduce" });
  t.after(() => page.close());
  page.setDefaultTimeout(5000);
  const html = pages.replace(
    'type="application/json">{}</script>',
    'type="application/json">' + JSON.stringify(data) + "</script>",
  );
  await page.route("**/*", (route) =>
    route.request().url() === origin
      ? route.fulfill({ contentType: "text/html", body: html })
      : route.abort(),
  );
  await page.goto(origin);
  await page.getByRole("button", { name: "探索" }).click();
  const canvas = page.locator("canvas");
  await canvas.press("ArrowRight");
  await canvas.press("Enter");
  await page.getByLabel("地标详情").waitFor();
  await page.keyboard.press("Escape");
  await page.getByLabel("地标详情").waitFor({ state: "detached" });
  await page.getByRole("button", { name: "切回看板" }).click();
  await page.getByRole("button", { name: "概念 · 电势" }).waitFor();
});

test("A standalone panel and an unfilled Pages template never display demonstration data", async (t) => {
  for (const html of [panel, pages]) {
    const page = await browser.newPage({ reducedMotion: "reduce" });
    t.after(() => page.close());
    await page.route("**/*", (route) =>
      route.request().url() === origin
        ? route.fulfill({ contentType: "text/html", body: html })
        : route.abort(),
    );
    await page.goto(origin);
    await page
      .getByText(html === pages ? "未能加载看板数据，请刷新页面重试。" : "还没有 Wiki 页面")
      .waitFor({ timeout: 4000 });
    assert.equal(
      await page.locator("[data-node-id], .bounty-tile, [data-library-launcher]").count(),
      0,
    );
  }
});

function mapFixture(count = 8) {
  const nodes = Array.from({ length: count }, (_, i) => ({
    ...node("wiki-" + i, "示例 " + i, i === count - 1 ? "gap" : "concept"),
    contributors: [i % 2 ? "conway" : "xavier"],
    citation: "演示文献 §" + i,
    created_at: new Date(Date.UTC(2026, 11, 15 - i)).toISOString().slice(0, 10),
  }));
  const edges = nodes.slice(3).map((n, i) => ({
    source: nodes[i].id,
    target: n.id,
    kind: n.kind === "gap" ? "gap" : i % 2 ? "section" : "wikilink",
  }));
  edges.push({ source: nodes[0].id, target: nodes[5].id, kind: "wikilink" });
  return { ...data, graph: { nodes, edges } };
}

function freezeMapAnimations() {
  // Freeze Web Animations at the precise handoff, not a wall-clock delay.
  const animate = Element.prototype.animate;
  window.moves = [];
  Element.prototype.animate = function (...args) {
    const animation = animate.apply(this, args);
    if (this.closest(".world-root")) {
      animation.pause();
      animation.currentTime = 0;
      window.moves.push(animation);
    }
    return animation;
  };
}

test("Older study dates remain reachable past the rolling calendar and activity limits", async (t) => {
  const earlier_days = ["2018-01-02", "2020-02-29"].map((date) => ({
    date,
    entries: [{ member_id: "xavier", summary: "旧笔记 " + date }],
  }));
  const { frame, button, calls } = await workspace(
    t,
    {
      ...data,
      earlier_days,
      activities: [{ date: data.today, member_id: "xavier", summary: "最新记录" }],
    },
    () => null,
  );
  const previous = button("查看更早的共学记录");
  await previous.click();
  await frame.getByText("旧笔记 2020-02-29", { exact: true }).waitFor();
  const grid = frame.locator(".study-calendar");
  assert.equal(
    await grid
      .locator('[aria-pressed="true"]')
      .getAttribute("aria-label")
      .then((x) => x.startsWith("2020-02-29")),
    true,
  );
  await previous.click();
  await frame.getByText("旧笔记 2018-01-02", { exact: true }).waitFor();
  assert.equal(await previous.isDisabled(), true);
  await button("查看更新的共学记录").click();
  await frame.getByText("旧笔记 2020-02-29", { exact: true }).waitFor();
  await button("回到今天").click();
  await frame.getByText("最新记录", { exact: true }).waitFor();
  assert.equal(calls.filter((c) => c.name === "commit").length, 0);
});

test("Latest Wiki changes outrank old sources, same-day edits and undated gaps on both surfaces", async (t) => {
  const nodes = [
    { ...node("unknown", "未标日期", "gap"), created_at: null, meta: "被 8 篇引用" },
    { ...node("second", "较早整理"), updated_at: data.today, revision: 1 },
    { ...node("older", "旧页"), meta: "2026-01-05", created_at: "2025-01-01" },
    { ...node("first", "刚刚修改"), created_at: "2001-01-02", updated_at: data.today, revision: 2 },
    { ...node("ref", "新缺口", "gap"), updated_at: data.today, revision: 2 },
    { ...node("legacy", "旧版缺口", "gap"), active_dates: ["2023-12-11", "2026-12-10"] },
  ];
  const { frame, button } = await workspace(
    t,
    { ...data, graph: { nodes, edges: [] } },
    () => null,
  );
  const order = [
    "concept:first",
    "gap:ref",
    "concept:second",
    "gap:legacy",
    "concept:older",
    "gap:unknown",
  ];
  await frame.locator("[data-node-id]").first().waitFor();
  assert.deepEqual(
    await frame.locator("[data-node-id]").evaluateAll((els) => els.map((el) => el.dataset.nodeId)),
    order,
  );
  await button("探索").click();
  await frame.locator("[data-world-id]").first().waitFor();
  assert.deepEqual(
    await frame
      .locator("[data-world-id]")
      .evaluateAll((els) =>
        els.sort((a, b) => a.offsetTop - b.offsetTop).map((el) => el.dataset.worldId),
      ),
    order,
  );
});

test("The graph stays at the latest row until the user scrolls, then offers a quiet shortcut home", async (t) => {
  const live = liveHost({ ...liveBoard, graph: mapFixture(105).graph });
  const { frame, button, wake } = await workspace(t, live.data, live.action);
  const graph = frame.locator(".graph-canvas");
  const insert = (slug) =>
    live.update({
      graph: {
        ...live.data.graph,
        nodes: [
          { ...node(slug, slug), updated_at: "2026-12-20", revision: live.data.revision.graph },
          ...live.data.graph.nodes,
        ],
      },
    });
  insert("newest");
  await wake();
  await graph.locator('[data-node-id="concept:newest"][data-row="0"]').waitFor();
  assert.equal(await graph.evaluate((el) => el.scrollTop), 0);
  assert.equal(await button("回到最新").count(), 0);
  await graph.locator('[data-row="0"]').press("End");
  await graph.locator('[data-row="105"]:focus').waitFor();
  await button("回到最新").click();
  await graph.locator('[data-row="0"]').waitFor();
  assert.equal(await graph.evaluate((el) => el.scrollTop), 0);
  assert.equal(await button("回到最新").count(), 0);
  await button("探索").click();
  insert("latest-again");
  await wake();
  await frame.locator('[data-world-id="concept:latest-again"]').waitFor();
  await button("切回看板").click();
  assert.equal(await graph.evaluate((el) => el.scrollTop), 0);
});

test("Map and graph share landmarks and connections, including the animated handoff", async (t) => {
  const fixture = mapFixture();
  const [start, , , , , , end] = fixture.graph.nodes;
  fixture.graph.edges.push({ source: start.id, target: end.id, kind: "wikilink" });
  const { page, frame, button, calls } = await workspace(t, fixture, () => null, {
    reducedMotion: "no-preference",
  });
  const body = frame.locator("body");
  await button("探索").waitFor();
  await body.evaluate(freezeMapAnimations);
  const graph = await body.evaluate(() => {
    const center = (el) => {
      const box = el.getBoundingClientRect();
      return [box.x + box.width / 2, box.y + box.height / 2];
    };
    const nodes = Object.fromEntries(
      [...document.querySelectorAll("[data-node-id]")].map((el) => [el.dataset.nodeId, center(el)]),
    );
    const { width, height } = document.querySelector(".graph-stage svg").viewBox.baseVal;
    const anchors = Object.fromEntries(
      Array.from(document.querySelectorAll("[data-node-id]"), (el) => [
        el.dataset.nodeId,
        [
          Math.round((parseFloat(el.style.left) * width) / 100),
          Math.round((parseFloat(el.style.top) * height) / 100),
        ],
      ]),
    );
    const paths = Array.from(document.querySelectorAll(".graph-canvas path"), (p) =>
      p.getAttribute("d"),
    );
    // Inspect the actual road strokes. The path can bend around the relief
    // between the two gates, independently of the SVG in the board.
    const lines = new WeakMap();
    const gates = new Set(Object.values(anchors).map(([x, y]) => x + "/" + (y + 10)));
    const captured = new WeakSet();
    window.roads = [];
    for (const name of ["moveTo", "lineTo"]) {
      const original = Path2D.prototype[name];
      Path2D.prototype[name] = function (x, y) {
        if (!lines.has(this)) lines.set(this, []);
        lines.get(this).push([x, y]);
        return original.call(this, x, y);
      };
    }
    const stroke = CanvasRenderingContext2D.prototype.stroke;
    CanvasRenderingContext2D.prototype.stroke = function (path) {
      // Road widths vary. Capture actual door-to-door strokes once, ignoring
      // the shorter paths used for individual stairs, snow and bridge planks.
      const line = lines.get(path);
      if (line && !captured.has(path) && gates.has(line[0].join("/")) && gates.has(line.at(-1).join("/"))) {
        captured.add(path);
        window.roads.push(line);
      }
      return stroke.apply(this, arguments);
    };
    return { nodes, paths, anchors };
  });
  assert.equal(Object.keys(graph.nodes).length, 8);
  assert.ok(graph.paths.some((p) => p.includes(" C ")));
  assert.ok(graph.paths.some((p) => p.includes(" V ")));
  assert.ok(
    graph.paths.some((p) => p.includes(" Q ")),
    "a direct link bypasses an intervening chip",
  );
  await button("探索").click();
  await frame.locator('[data-phase="opening"]').waitFor();
  const initial = await body.evaluate(() => {
    const labels = Object.fromEntries(
      Array.from(document.querySelectorAll("[data-world-label]"), (el) => {
        const b = el.getBoundingClientRect();
        return [el.dataset.worldLabel, [b.x + b.width / 2, b.y + b.height / 2]];
      }),
    );
    return { labels, paths: [...window.roads], moves: window.moves.length };
  });
  assert.ok(initial.moves >= 8);
  for (const [id, [x, y]] of Object.entries(graph.nodes)) {
    const label = initial.labels[id];
    assert.ok(
      Math.abs(label[0] - x) < 1 && Math.abs(label[1] - y) < 1,
      id + " starts on the graph chip",
    );
  }
  const offsets = await body.evaluate(() => {
    window.moves.forEach((a) => (a.currentTime = a.effect.getTiming().duration / 2));
    const matrix = new DOMMatrix(
      getComputedStyle(document.querySelector("[data-world-surface]")).transform,
    );
    return Array.from(document.querySelectorAll("[data-world-id]"), (el) => {
      const b = el.getBoundingClientRect();
      const art = matrix.transformPoint({ x: el.offsetLeft, y: el.offsetTop });
      return Math.hypot(b.left + b.width / 2 - art.x, b.top + b.height / 2 - art.y);
    });
  });
  assert.ok(Math.max(...offsets) < 1, "buildings keep their hit targets while moving");
  await body.evaluate(() => {
    window.moves.forEach((a) => a.finish());
    window.moves = [];
  });
  await frame.locator('[data-phase="open"]').waitFor();
  await page.emulateMedia({ reducedMotion: "reduce" });
  const positions = () =>
    frame
      .locator("[data-world-id]")
      .evaluateAll((els) =>
        Object.fromEntries(els.map((el) => [el.dataset.worldId, [el.offsetLeft, el.offsetTop]])),
      );
  const placed = await positions();
  assert.equal(Object.keys(placed).length, 8);
  const gate = ([x, y]) => [x, y + 10];
  const endpoints = (points) => JSON.stringify([points[0], points.at(-1)]);
  const expected = fixture.graph.edges
    .filter((edge) => edge.kind !== "gap")
    .map(({ source, target }) =>
      [gate(graph.anchors[source]), gate(graph.anchors[target])].sort((a, b) => a[1] - b[1]),
    )
    .map(endpoints);
  assert.deepEqual([...new Set(initial.paths.map(endpoints))].sort(), expected.sort());
  assert.ok(initial.paths.every((path) => path.length > 2 && path.flat().every(Number.isFinite)));
  for (const [id, [x, y]] of Object.entries(graph.nodes)) {
    for (const [other, [otherX, otherY]] of Object.entries(graph.nodes)) {
      assert.equal(Math.sign(placed[id][1] - placed[other][1]), Math.sign(y - otherY));
      assert.equal(Math.sign(placed[id][0] - placed[other][0]), Math.sign(x - otherX));
    }
  }
  await button("conway").click();
  assert.deepEqual(await positions(), placed);
  await button("xavier").click();
  assert.equal(await button("conway").getAttribute("aria-pressed"), "false");
  await button("conway").click();
  assert.deepEqual(await positions(), placed);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await button("切回看板").click();
  await frame.locator('[data-phase="closing"]').waitFor();
  const returned = await body.evaluate(() => {
    window.moves.forEach((a) => (a.currentTime = a.effect.getTiming().duration));
    return Object.fromEntries(
      Array.from(document.querySelectorAll("[data-world-label]"), (el) => {
        const b = el.getBoundingClientRect();
        return [el.dataset.worldLabel, [b.x + b.width / 2, b.y + b.height / 2]];
      }),
    );
  });
  for (const [id, [x, y]] of Object.entries(graph.nodes)) {
    assert.ok(
      Math.hypot(returned[id][0] - x, returned[id][1] - y) < 1,
      id + " returns to its graph chip",
    );
  }
  await body.evaluate(() => window.moves.forEach((a) => a.finish()));
  await frame.getByLabel("查找图谱节点").waitFor();
  assert.equal(await button("conway").getAttribute("aria-pressed"), "true");
  assert.equal(calls.length, 0);
});

test("Fullscreen fills the host, resizes both columns and keeps the sidebar compact", async (t) => {
  const model = {
    ...tickets(),
    bounties: Array.from({ length: 4 }, (_, i) => ({ ...sharedBounty, id: "Q-" + i })),
    books: Array.from({ length: 36 }, (_, i) => ({ ...data.books[0], id: "vol-" + i })),
  };
  const { frame, page, button } = await workspace(t, model, () => null);
  await button("探索").waitFor();
  const graph = frame.locator(".graph-canvas");
  const sizes = [];
  for (const [width, height] of [
    [1366, 768],
    [1536, 864],
    [1920, 1080],
    [2560, 1440],
  ]) {
    await page.setViewportSize({ width, height });
    const geometry = await graph.evaluate(async (el) => {
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const rect = (selector) => document.querySelector(selector).getBoundingClientRect();
      const view = el.getBoundingClientRect();
      const stage = rect(".graph-stage");
      const last = rect(".shelf-preview li:last-child");
      return {
        width: document.documentElement.scrollWidth,
        height: document.documentElement.scrollHeight,
        left: rect(".global-grid").left,
        right: innerWidth - rect(".global-grid").right,
        bottom: innerHeight - rect(".study-card").bottom,
        delta: stage.top + stage.bottom - view.top - view.bottom,
        graph: view.height,
        shelf: document.querySelectorAll(".shelf-preview li").length,
        row: last.height,
        gap: rect("[data-library-launcher]").top - last.bottom,
      };
    });
    const context = JSON.stringify({ width, height, geometry });
    assert.equal(geometry.width, width, context);
    assert.ok(geometry.height <= height + 1, context);
    assert.ok(
      [geometry.left, geometry.right, geometry.bottom].every((v) => v >= 15 && v <= 25),
      context,
    );
    assert.ok(Math.abs(geometry.delta) < 2, context);
    assert.ok(geometry.row >= 46 && geometry.gap >= -1, context);
    sizes.push(geometry);
  }
  assert.ok(sizes.at(-1).graph > 2 * sizes[0].graph);
  assert.ok(sizes.at(-1).shelf > sizes[0].shelf);
  await page.setViewportSize({ width: 380, height: 740 });
  await frame.locator(".shelf-preview li:nth-child(3)").waitFor();
  assert.equal(await frame.locator(".shelf-preview li").count(), 3);
  assert.equal(await frame.locator("html").evaluate((el) => el.scrollWidth), 380);
});

test("Fullscreen collections keep the graph, scroll position and activity card stationary", async (t) => {
  const model = {
    ...tickets(),
    graph: mapFixture(180).graph,
    bounties: Array.from({ length: 7 }, (_, i) => ({ ...sharedBounty, id: "Q-" + i })),
    books: Array.from({ length: 36 }, (_, i) => ({ ...data.books[0], id: "vol-" + i })),
  };
  const { frame, page, button } = await workspace(t, model, () => null, {
    reducedMotion: "no-preference",
  });
  const geometry = () =>
    frame.locator(".global-grid").evaluate(async (grid) => {
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const bounds = (selector) => {
        const { x, y, width, height } = grid.querySelector(selector).getBoundingClientRect();
        return [x, y, width, height];
      };
      return {
        graph: bounds(".graph-card"),
        scroll: grid.querySelector(".graph-canvas").scrollTop,
        activity: bounds(".study-card"),
      };
    });
  for (const [width, height] of [
    [1024, 700],
    [1280, 800],
    [1536, 864],
    [1920, 1080],
  ]) {
    await page.setViewportSize({ width, height });
    await button("更多书籍").waitFor();
    await frame.locator(".graph-canvas").evaluate((el) => {
      el.scrollTop = 312;
    });
    const home = await geometry();
    assert.ok(home.scroll > 0);
    for (const [mode, open, back] of [
      ["bounties", "更多悬赏", "返回"],
      ["library", "更多书籍", "返回看板"],
    ]) {
      await button(open).click();
      const pane = frame.locator(`[data-collection-pane="${mode}"]`);
      await pane.waitFor();
      assert.deepEqual(await geometry(), home, `${width}px → ${mode}`);
      assert.equal(await pane.evaluate((el) => el.scrollWidth - el.clientWidth), 0);
      await pane.getByRole("button", { name: back, exact: true }).click();
      await button("更多书籍").waitFor();
      assert.deepEqual(await geometry(), home, `${width}px ← ${mode}`);
    }
  }
});

test("A tall display never exposes missing rows when the graph window resizes", async (t) => {
  const { frame, page } = await workspace(t, mapFixture(500), () => null);
  const graph = frame.locator(".graph-canvas");
  await graph.waitFor();
  await graph.evaluate((el) => {
    el.scrollTop = 49 * 44;
  });
  await page.setViewportSize({ width: 2160, height: 3200 });
  await graph.locator('[data-row="114"]').waitFor();
  const result = await graph.evaluate((el) => {
    const rows = [...el.querySelectorAll("[data-row]")].map((node) => Number(node.dataset.row));
    const start = Math.ceil(el.scrollTop / 44);
    const end = Math.floor((el.scrollTop + el.clientHeight - 24) / 44);
    return { start, end, rows };
  });
  for (let i = result.start; i <= result.end; i++) assert.ok(result.rows.includes(i));
  assert.ok(result.rows.length < 110);
});

test("A quick M or Escape reverses entry in place, even before the first frame", async (t) => {
  const { page, frame, button } = await workspace(t, mapFixture(), () => null, {
    reducedMotion: "no-preference",
  });
  const body = frame.locator("body");
  await button("探索").waitFor();
  await body.evaluate(freezeMapAnimations);
  await button("探索").click();
  await frame.locator('[data-phase="opening"]').waitFor();
  const state = await body.evaluate(() => {
    for (const a of window.moves) a.currentTime = 127;
    const sample = () => {
      const root = document.querySelector(".world-root");
      const label = root.querySelector("[data-world-label]").getBoundingClientRect();
      return [window.moves.length, getComputedStyle(root).clipPath, label.x, label.y];
    };
    const before = sample();
    document
      .querySelector("[data-world-canvas]")
      .dispatchEvent(new KeyboardEvent("keydown", { key: "m", bubbles: true }));
    return { before, after: sample() };
  });
  assert.deepEqual(state.after, state.before);
  await frame.locator(".world-root").waitFor({ state: "detached" });
  await button("探索").click();
  await frame.locator('[data-phase="opening"]').waitFor();
  await page.keyboard.press("Escape");
  await frame.locator(".world-root").waitFor({ state: "detached" });
  await button("探索").waitFor();
});

test("A focused outer column never exposes the bitmap edge while switching", async (t) => {
  const { page, frame, button } = await workspace(t, mapFixture(), () => null, {
    reducedMotion: "no-preference",
    viewport: { width: 410, height: 780 },
  });
  const body = frame.locator("body");
  await button("探索").waitFor();
  await body.evaluate(freezeMapAnimations);
  await frame.locator("[data-node-id]").nth(1).press("m");
  await frame.locator('[data-phase="opening"]').waitFor();
  const checkCoverage = async () => {
    const gaps = await body.evaluate(() => {
      return [0, 0.25, 0.5, 0.75, 1].map((progress) => {
        window.moves.forEach((a) => (a.currentTime = a.effect.getTiming().duration * progress));
        const root = document.querySelector(".world-root");
        const path = getComputedStyle(root).clipPath;
        const [top, right = top, bottom = top, left = right] = path
          .split("round")[0]
          .match(/[\d.]+px/g)
          .map(parseFloat);
        const surface = root.querySelector("canvas").getBoundingClientRect();
        return Math.max(
          surface.left - left,
          surface.top - top,
          innerWidth - right - surface.right,
          innerHeight - bottom - surface.bottom,
        );
      });
    });
    assert.ok(Math.max(...gaps) < 1, "uncovered pixels at each frame: " + gaps);
    await body.evaluate(() => {
      window.moves.forEach((a) => a.finish());
      window.moves = [];
    });
  };
  await checkCoverage();
  await frame.locator('[data-phase="open"]').waitFor();
  await page.emulateMedia({ reducedMotion: "reduce" });
  const ratio = frame.locator(".world-ratio");
  const before = await ratio.innerText();
  const canvas = frame.locator("[data-world-canvas]");
  const bitmap = () =>
    canvas.evaluate((el) => [el.width, el.height, getComputedStyle(el).imageRendering]);
  const origin = await bitmap();
  assert.equal(origin[2], "pixelated");
  await canvas.press("+");
  await ratio.filter({ hasNotText: before }).waitFor();
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await button("切回看板").click();
  await frame.locator('[data-phase="closing"]').waitFor();
  // Zooming within the gutter reuses the exact same pixel grid. There
  // should be no deferred higher-resolution paint during the transition.
  assert.deepEqual(await bitmap(), origin);
  await checkCoverage();
  await frame.locator(".world-root").waitFor({ state: "detached" });
});

test("Map legend works with mouse and Chinese input, and returns focus without leaving the map", async (t) => {
  const { page, frame, button } = await workspace(t, mapFixture(), () => null, {
    viewport: { width: 320, height: 390 },
  });
  await button("探索").click();
  const guide = frame.getByRole("dialog", { name: "地图指南", exact: true });
  await button("地图指南").click();
  await guide.getByText("石板路").waitFor();
  assert.ok(
    await guide.evaluate(
      (el) => el.scrollWidth <= el.clientWidth && el.clientHeight <= innerHeight,
    ),
  );
  await page.keyboard.press("Escape");
  await frame.locator(".world-root dialog").waitFor({ state: "detached" });
  assert.ok(await button("地图指南").evaluate((el) => document.activeElement === el));
  await page.keyboard.press("Shift+Slash");
  await button("关闭地图指南").click();
  await frame.locator(".world-root dialog").waitFor({ state: "detached" });
  await frame
    .locator("[data-world-canvas]")
    .evaluate((canvas) =>
      canvas.dispatchEvent(new KeyboardEvent("keydown", { key: "？", bubbles: true })),
    );
  await guide.waitFor();
  await page.keyboard.press("Shift+Slash");
  await frame.locator(".world-root dialog").waitFor({ state: "detached" });
  await page.keyboard.press("/");
  await page.keyboard.type("?");
  await frame.getByRole("listbox").waitFor();
  assert.equal(await guide.count(), 0);
  await page.keyboard.press("Escape");
  await button("切回看板").click();
  await frame.getByLabel("查找图谱节点").waitFor();
});

test("Following a link from a building moves the selection, reuses the reader and opens a gap draft", async (t) => {
  const { frame, button, calls } = await workspace(t, data, (name, args) => {
    if (name === "dashboard")
      return { ...note(args.path === gauss.path ? gauss : potential), related: [gap] };
    if (name === "app_raw_note") return { ...sources[0], markdown: "# 演算\n\n原始内容" };
    if (name === "app_open_bounty") return { bounty_id: "Q-009", dashboard: data };
  });
  await button("概念 · 电势").click();
  await frame.locator("math").waitFor();
  await button("探索").click();
  const dialog = frame.getByRole("dialog");
  const drawer = dialog.getByLabel("地标详情");
  await dialog.getByRole("button", { name: "概念 · 电势" }).click();
  await drawer.locator("math").waitFor();
  assert.equal(await drawer.getByRole("heading", { name: "电势", exact: true }).count(), 1);
  await drawer.getByRole("button", { name: "高斯定律", exact: true }).click();
  await drawer.getByRole("heading", { name: "高斯定律", exact: true }).waitFor();
  assert.equal(await button("概念 · 高斯定律").getAttribute("aria-pressed"), "true");
  await drawer.getByRole("button", { name: "返回", exact: true }).click();
  await drawer.getByRole("heading", { name: "电势" }).waitFor();
  assert.equal(await button("概念 · 电势").getAttribute("aria-pressed"), "true");
  await button("展开阅读器").click();
  await drawer.getByRole("button", { name: "并排对照" }).click();
  await drawer.getByText("原始内容").waitFor();
  assert.equal(calls.filter((c) => c.name === "dashboard").length, 2);
  assert.ok(
    calls.filter((c) => c.name === "dashboard").every((c) => c.arguments.update_focus === false),
  );
  await button("收起阅读器").click();
  await drawer.getByRole("button", { name: "笔记详情与操作" }).click();
  await frame
    .getByLabel("笔记详情", { exact: true })
    .getByRole("button", { name: "边界条件", exact: true })
    .click();
  const title = drawer.getByLabel("悬赏问题描述");
  await title.waitFor();
  assert.ok((await title.inputValue()).includes("边界条件"));
  assert.equal(calls.filter((c) => c.name === "app_open_bounty").length, 0);
  await drawer.getByRole("button", { name: "发布悬赏" }).click();
  await drawer.waitFor({ state: "detached" });
  assert.equal(calls.find((c) => c.name === "app_open_bounty")?.arguments.gap_slug, "boundary");
  assert.equal(
    calls.filter((c) => c.name === "dashboard").length,
    2,
    "a bounty should not reload the hidden note",
  );
  await button("切回看板").click();
  await frame.getByLabel("查找图谱节点").waitFor();
  assert.equal(await button("缺口 · 边界条件").getAttribute("aria-pressed"), "true");
  await frame.locator(".global-grid math").waitFor();
});

test("A large graph windows rows without losing faraway selections, filters or shortcuts", async (t) => {
  const { page, frame, button, calls } = await workspace(t, mapFixture(311), () => null);
  const viewport = frame.locator(".graph-canvas");
  const input = frame.getByLabel("查找图谱节点");
  await input.waitFor();
  assert.ok((await viewport.locator("[data-node-id]").count()) <= 40);
  await viewport.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
  });
  const target = button("概念 · 示例 309");
  await target.waitFor();
  await button("conway").click();
  await target.press("m");
  const canvas = frame.locator("[data-world-canvas]");
  await canvas.waitFor();
  const map = frame.getByRole("dialog");
  await map.getByRole("button", { name: "概念 · 示例 309" }).waitFor();
  assert.ok((await map.locator("[data-world-id]").count()) < 24);
  assert.equal(
    await map.getByRole("button", { name: "conway" }).getAttribute("aria-pressed"),
    "true",
  );
  const navigator = map.getByLabel("地图纵向导航");
  await navigator.press("Home");
  await map.locator('[aria-label="地图纵向导航"][aria-valuenow="1"]').waitFor();
  await navigator.press("ArrowDown");
  await navigator.locator("[data-selected-marker]").waitFor();
  await map.locator('[aria-label="地图纵向导航"][aria-valuenow="2"]').waitFor();
  await navigator.hover();
  await navigator.getByText(/\/ 311/).waitFor();
  await navigator.press("Home");
  await map.getByRole("button", { name: "概念 · 示例 0", exact: true }).waitFor();
  await canvas.press("/");
  const search = map.getByLabel("搜索地标");
  await search.fill("wiki-178");
  await search.press("Enter");
  const selected = map.getByRole("button", { name: "概念 · 示例 178", exact: true });
  await selected.waitFor();
  assert.equal(await selected.getAttribute("aria-pressed"), "true");
  await page.keyboard.press("m");
  await map.waitFor({ state: "detached" });
  const picked = viewport.locator('[data-row="178"]');
  await picked.waitFor();
  assert.ok(
    await picked.evaluate((el) => {
      const y = el.getBoundingClientRect().y;
      const box = el.closest(".graph-canvas").getBoundingClientRect();
      return (
        y >= box.y &&
        y + el.offsetHeight <= box.bottom &&
        el.getAttribute("aria-pressed") === "true"
      );
    }),
  );
  await page.keyboard.press("/");
  await input.fill("示例");
  await input.press("ArrowUp");
  await frame.locator('[role="option"][aria-selected="true"]').waitFor();
  assert.ok(
    (await frame.locator('[role="option"][aria-selected="true"]').textContent()).includes("310"),
  );
  await input.press("Escape");
  await picked.waitFor();
  assert.equal(calls.length, 0);
});

test("Animated wheel bursts accumulate and keep the pointer fixed through the zoom", async (t) => {
  const { frame, calls } = await workspace(t, { ...mapFixture(30), mode: "explore" }, () => null, {
    reducedMotion: "no-preference",
  });
  const map = frame.locator('.world-root[data-phase="open"]');
  await map.waitFor();
  const target = map.locator('[data-world-id="concept:wiki-2"]');
  const result = await target.evaluate(async (el) => {
    const mid = () => {
      const box = el.getBoundingClientRect();
      return { clientX: box.x + box.width / 2, clientY: box.y + box.height / 2 };
    };
    const start = mid();
    const ratio = () => parseInt(document.querySelector(".world-zoom span").textContent, 10);
    for (let i = 0; i < 3; i++) {
      el.dispatchEvent(
        new WheelEvent("wheel", { ...start, deltaY: -100, bubbles: true, cancelable: true }),
      );
    }
    const samples = [];
    const end = performance.now() + 600;
    while (performance.now() < end && ratio() < 167) {
      await new Promise(requestAnimationFrame);
      const { clientX, clientY } = mid();
      samples.push(Math.hypot(clientX - start.clientX, clientY - start.clientY));
    }
    return { delta: Math.max(...samples), zoom: ratio() };
  });
  assert.equal(result.zoom, Math.round(Math.exp(0.51) * 100));
  assert.ok(result.delta < 2, "cursor anchor moved by " + result.delta);
  assert.equal(calls.length, 0);
});

test("Drag, anchored zoom and two-finger pinch do not open notes or displace the anchor", async (t) => {
  const { page, frame, button, calls } = await workspace(
    t,
    { ...mapFixture(), mode: "explore" },
    () => null,
    {
      hasTouch: true,
      deviceScaleFactor: 2,
      viewport: { width: 376, height: 780 },
    },
  );
  const map = frame.getByRole("dialog");
  const target = map.locator("[data-world-id]").nth(3);
  await target.waitFor();
  const center = async () => {
    const box = await target.boundingBox();
    return [box.x + box.width / 2, box.y + box.height / 2];
  };
  const [x, y] = await center();
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 36, y + 26, { steps: 8 });
  await page.mouse.up();
  await page.waitForFunction(
    ([x, y]) => {
      const el = document
        .querySelector("iframe")
        .contentDocument.querySelectorAll("[data-world-id]")[3];
      return Math.abs(el.offsetLeft - x - 36) < 2 && Math.abs(el.offsetTop - y - 26) < 2;
    },
    [x, y],
  );
  const [px, py] = await center();
  const zoom = map.locator(".world-zoom span");
  await page.mouse.wheel(0, -110);
  await zoom.filter({ hasNotText: "100%" }).waitFor();
  const [zx, zy] = await center();
  assert.ok(Math.abs(zx - px) < 2 && Math.abs(zy - py) < 2);
  await button("还原为 100% 缩放").click();
  await map.getByText("100%", { exact: true }).waitFor();
  await button("重置视角").click();
  const session = await page.context().newCDPSession(page);
  const touch = (type, touchPoints) =>
    session.send("Input.dispatchTouchEvent", { type, touchPoints });
  const pinch = (r) => [
    { x: 188 - r, y: 360, id: 1 },
    { x: 188 + r, y: 360, id: 2 },
  ];
  await touch("touchStart", pinch(38));
  await touch("touchMove", pinch(69));
  await touch("touchEnd", []);
  await zoom.filter({ hasNotText: "100%" }).waitFor();
  assert.ok(parseInt(await zoom.innerText(), 10) > 150);
  assert.equal(await map.locator("aside").count(), 0);
  assert.equal(calls.length, 0);
  await button("重置视角").click();
  await button("缺口 · 示例 7").tap();
  const drawer = map.getByLabel("地标详情");
  await drawer.waitFor();
  assert.equal(
    await drawer.evaluate((el) => el.scrollWidth),
    await drawer.evaluate((el) => el.clientWidth),
  );
  await page.keyboard.press("Escape");
  await drawer.waitFor({ state: "detached" });
  await page.keyboard.press("Escape");
  await map.waitFor({ state: "detached" });
  assert.equal(calls.filter((c) => c.name === "app_open_bounty").length, 0);
});

test("Empty map and reduced-motion mode work without bitmap decoding", async (t) => {
  const { frame, button, calls } = await workspace(
    t,
    { ...data, graph: { nodes: [], edges: [] } },
    () => null,
  );
  await button("探索").waitFor();
  await frame.locator("body").evaluate(() => {
    window.createImageBitmap = undefined;
  });
  await button("探索").click();
  await frame.getByText("首篇 Wiki 将在这里落成。").waitFor();
  assert.equal(
    await frame.locator("[data-world-canvas]").evaluate((c) => c.getAnimations().length),
    0,
  );
  await button("切回看板").click();
  await frame.getByText("还没有 Wiki 页面").waitFor();
  assert.equal(calls.length, 0);
});

test("Reopening the map restores the camera and lets you follow a road without a server call", async (t) => {
  const { frame, button, calls } = await workspace(t, mapFixture(), () => null);
  const map = frame.getByRole("dialog");
  const selected = map.locator("[aria-pressed=true][data-world-id]");
  await frame.locator("body").evaluate(() => {
    const decode = window.createImageBitmap;
    window.decodedFrames = [];
    window.createImageBitmap = async function (...args) {
      const bitmap = await decode.apply(this, args);
      window.decodedFrames.push([bitmap.width, bitmap.height]);
      return bitmap;
    };
  });
  await button("探索").click();
  const canvas = map.locator("canvas");
  await canvas.press("ArrowDown");
  await selected.waitFor();
  assert.equal(await selected.getAttribute("data-world-id"), "concept:wiki-0");
  const related = map.getByLabel("定位关联地标");
  assert.equal(await related.locator("option").count(), 3);
  await related.selectOption("concept:wiki-5");
  await map.locator('[data-world-id="concept:wiki-5"][aria-pressed=true]').waitFor();
  const amount = button("还原为 100% 缩放");
  const before = await amount.innerText();
  await button("放大").click();
  await amount.filter({ hasNotText: before }).waitFor();
  await button("地标名称").click();
  const zoom = await amount.innerText();
  const coords = () => selected.evaluate((el) => [el.offsetLeft, el.offsetTop, el.offsetWidth]);
  const location = await coords();
  await button("切回看板").click();
  await map.waitFor({ state: "detached" });
  assert.equal(await button("概念 · 示例 5").getAttribute("aria-pressed"), "true");
  await button("探索").click();
  await selected.waitFor();
  assert.equal(await amount.innerText(), zoom);
  assert.deepEqual(await coords(), location);
  assert.equal(await button("地标名称").getAttribute("aria-pressed"), "false");
  assert.equal(
    await frame.locator("body").evaluate(() => window.decodedFrames.length),
    1,
    "the two visits share one sprite decode",
  );
  assert.equal(calls.length, 0);
});

test("Map search reaches all matches by page keys and touch in the narrowest pane", async (t) => {
  const { frame, button, calls } = await workspace(
    t,
    { ...mapFixture(311), mode: "explore" },
    () => null,
    {
      hasTouch: true,
      viewport: { width: 320, height: 624 },
    },
  );
  const search = frame.getByLabel("搜索地标");
  await search.fill("演示文献");
  const results = frame.getByRole("listbox", { name: "地标匹配结果" });
  const option = results.locator('[aria-selected="true"]');
  await option.waitFor();
  assert.equal(await option.getAttribute("aria-setsize"), "311");
  assert.ok((await results.getByRole("option").count()) <= 40);
  await search.press("PageDown");
  assert.equal(await option.getAttribute("aria-posinset"), "9");
  await search.press("PageUp");
  await search.press("ArrowUp");
  assert.equal(await option.getAttribute("aria-posinset"), "311");
  assert.equal(await search.getAttribute("aria-activedescendant"), await option.getAttribute("id"));
  assert.ok(
    await option.evaluate((el) => {
      const rect = el.getBoundingClientRect(),
        list = el.closest('[role="listbox"]').getBoundingClientRect();
      return rect.top >= list.top && rect.bottom <= list.bottom && list.right <= innerWidth;
    }),
  );
  await option.tap();
  const chosen = button("缺口 · 示例 310");
  await chosen.waitFor();
  assert.equal(await chosen.getAttribute("aria-pressed"), "true");
  assert.equal(await frame.getByLabel("地标详情").count(), 0);
  await search.fill("不匹配");
  await results.getByRole("status").waitFor();
  await search.press("Escape");
  await results.waitFor({ state: "detached" });
  await chosen.waitFor();
  assert.equal(calls.length, 0);
});

test("The gap editor shares an in-memory draft across both surfaces and clears it on publication", async (t) => {
  const { frame, button, calls } = await workspace(t, data, (name) => {
    if (name === "app_open_bounty") return { bounty_id: "Q-015", dashboard: data };
  });
  const form = frame.getByRole("textbox", { name: "悬赏问题描述" });
  const citation = frame.getByRole("textbox", { name: "参考出处" });
  await button("缺口 · 边界条件").click();
  await form.fill("圆柱的边界如何处理？");
  await citation.fill("自习讲义 §3");
  await button("探索").click();
  await button("缺口 · 边界条件").click();
  await form.waitFor();
  assert.equal(await form.inputValue(), "圆柱的边界如何处理？");
  assert.equal(await citation.inputValue(), "自习讲义 §3");
  await form.fill("比较两种圆柱边界条件");
  await button("关闭抽屉").click();
  await button("切回看板").click();
  await form.waitFor();
  assert.equal(await form.inputValue(), "比较两种圆柱边界条件");
  await button("关闭悬赏编辑").click();
  await button("缺口 · 边界条件").click();
  assert.equal(await form.inputValue(), "比较两种圆柱边界条件");
  assert.deepEqual(calls, []);
  await button("发布悬赏").click();
  await form.waitFor({ state: "detached" });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].arguments.citation, "自习讲义 §3");
  await button("缺口 · 边界条件").click();
  assert.equal(await form.inputValue(), "补充概念页：边界条件");
  assert.equal(await citation.inputValue(), "");
});

test("A second host navigation replaces stale drawer state and respects the requested focus", async (t) => {
  const next = mapFixture(220);
  const { frame, button, notify, calls } = await workspace(
    t,
    { ...data, mode: "explore", focus_slug: gap.slug },
    () => null,
  );
  const ruin = button("缺口 · 边界条件");
  await ruin.waitFor();
  assert.equal(await ruin.getAttribute("aria-pressed"), "true");
  await ruin.click();
  await frame.getByLabel("地标详情").waitFor();
  await notify({ ...next, mode: "explore", focus_slug: "wiki/wiki-178.md" });
  await frame.getByLabel("地标详情").waitFor({ state: "detached" });
  const selected = button("概念 · 示例 178");
  await selected.waitFor();
  assert.equal(await selected.getAttribute("aria-pressed"), "true");
  await notify({ ...next, mode: "explore", focus_slug: "gap:wiki-219" });
  await button("缺口 · 示例 219").waitFor();
  assert.equal(await button("缺口 · 示例 219").getAttribute("aria-pressed"), "true");
  assert.equal(calls.length, 0);
});

test("Map search and off-screen Wiki links retain the target in a tablet reader", async (t) => {
  const fixture = mapFixture(260);
  const { frame, button, calls, page } = await workspace(
    t,
    { ...fixture, mode: "explore" },
    (name, args) => {
      if (name === "dashboard") {
        const { nodes } = fixture.graph;
        const source = nodes.find((n) => n.path === args.path);
        const payload = note(source);
        payload.polished.markdown = "# " + source.label + "\n\n参见 [[wiki-233|跳到远处的笔记]]";
        return payload;
      }
    },
    { viewport: { width: 740, height: 512 } },
  );
  const input = frame.getByLabel("搜索地标");
  await input.fill("wiki-259");
  await input.press("Enter");
  await button("缺口 · 示例 259").waitFor();
  await input.fill("wiki-110");
  await input.press("Enter");
  const mid = button("概念 · 示例 110");
  await mid.waitFor();
  assert.equal(await mid.getAttribute("aria-pressed"), "true");
  await mid.click();
  const reader = frame.getByLabel("地标详情");
  await reader.getByRole("button", { name: "跳到远处的笔记" }).click();
  await reader.getByRole("heading", { name: "示例 233" }).waitFor();
  assert.equal(
    await reader.evaluate((el) => el.scrollWidth),
    await reader.evaluate((el) => el.clientWidth),
  );
  await page.keyboard.press("Escape");
  await reader.waitFor({ state: "detached" });
  const last = button("概念 · 示例 233");
  await last.waitFor();
  assert.equal(await last.getAttribute("aria-pressed"), "true");
  assert.ok(
    await last.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return r.left >= 0 && r.right <= innerWidth && r.top >= 64 && r.bottom <= innerHeight - 80;
    }),
  );
  assert.equal(calls.length, 2);
});

test("Dark exploration tints each small foliage frame off the terrain canvas", async (t) => {
  const { frame, button } = await workspace(t, mapFixture(90), () => null, {
    colorScheme: "dark",
    host: { context: { theme: "dark" } },
  });
  await button("探索").waitFor();
  await frame.locator("body").evaluate(() => {
    const proto = CanvasRenderingContext2D.prototype;
    const filter = Object.getOwnPropertyDescriptor(proto, "filter");
    window.tinted = [];
    Object.defineProperty(proto, "filter", {
      ...filter,
      set(value) {
        if (value.includes("hue-rotate")) window.tinted.push([this.canvas.width, this.canvas.height]);
        filter.set.call(this, value);
      },
    });
  });
  await button("探索").click();
  await frame.locator("[data-world-id]").first().waitFor();
  const tinted = await frame.locator("body").evaluate(() => window.tinted);
  assert.ok(tinted.length > 0 && tinted.length < 60);
  assert.ok(tinted.every(([w, h]) => w <= 64 && h <= 32));
});

test("The map reuses short pans and does not leave holes in the viewport", async (t) => {
  const { page, frame, button } = await workspace(t, mapFixture(300), () => null, {
    deviceScaleFactor: 2,
  });
  await button("探索").click();
  const canvas = frame.locator("[data-world-canvas]");
  await canvas.waitFor();
  await page.mouse.move(512, 690);
  const bounds = async () =>
    canvas.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return (
        r.left <= 0.5 &&
        r.top <= 0.5 &&
        r.right >= innerWidth - 0.5 &&
        r.bottom >= innerHeight - 0.5
      );
    });
  await canvas.evaluate((el) => {
    const original = el.getContext.bind(el);
    window.repaints = 0;
    el.getContext = (...args) => {
      window.repaints++;
      return original(...args);
    };
  });
  await page.mouse.down();
  for (let i = 1; i <= 20; i++) {
    await page.mouse.move(512, 690 - i * 21);
    await canvas.evaluate(() => new Promise(requestAnimationFrame));
    assert.ok(await bounds());
  }
  await page.mouse.up();
  const count = await canvas.evaluate(() => window.repaints);
  assert.ok(count > 0 && count < 6, "420 px of panning uses " + count + " full repaints");
  await canvas.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
  assert.equal(await canvas.evaluate(() => window.repaints), count);
  await button("放大").click();
  await frame.locator(".world-ratio").filter({ hasNotText: "100%" }).waitFor();
  assert.ok(await bounds());
});

test("Four direct member buttons stay at the bottom without a timeline or dropdown, including touch and the reading pane", async (t) => {
  const team = ["Conway", "Xavier", "Yukawa", "Zermelo"].map((name, i) => ({
    ...members[i % 2],
    id: name.toLowerCase(),
    display_name: name,
  }));
  const fixture = { ...mapFixture(), members: team, mode: "explore" };
  const { frame, page, button, calls } = await workspace(
    t,
    fixture,
    (name) => (name === "dashboard" ? note(fixture.graph.nodes[0]) : null),
    { hasTouch: true, host: { context: { theme: "dark" } } },
  );
  const map = frame.locator(".world-root");
  const group = map.getByRole("group", { name: "筛选成员" });
  await group.waitFor();
  assert.deepEqual(
    await group.getByRole("button").allTextContents(),
    team.map((m) => m.display_name),
  );
  assert.equal(
    await map.locator('input[type="range"],.world-replay,select[aria-label="筛选成员"]').count(),
    0,
  );
  assert.equal(await map.getByText("全部", { exact: true }).count(), 0);
  const check = async () => {
    const measured = await group.evaluate((g) => {
      const bounds = g.getBoundingClientRect();
      const zoom = g
        .closest(".world-controls")
        .querySelector(".world-zoom")
        .getBoundingClientRect();
      return {
        inset: innerHeight - bounds.bottom,
        clipped: [...g.querySelectorAll("button")].some((b) => {
          const r = b.getBoundingClientRect();
          const label = b.lastElementChild;
          return (
            r.left < 0 ||
            r.right > innerWidth ||
            r.width < 50 ||
            r.height < 30 ||
            label.scrollWidth > label.clientWidth
          );
        }),
        overlap: zoom.left < bounds.right && zoom.top < bounds.bottom && zoom.bottom > bounds.top,
      };
    });
    assert.ok(measured.inset >= 0 && measured.inset <= 22);
    assert.equal(measured.clipped, false, JSON.stringify(page.viewportSize()));
    assert.equal(measured.overlap, false, JSON.stringify(page.viewportSize()));
  };
  for (const [width, height] of [
    [1280, 840],
    [1024, 768],
    [984, 768],
    [700, 405],
    [640, 460],
    [610, 440],
    [375, 790],
    [320, 390],
  ]) {
    await page.setViewportSize({ width, height });
    await check();
  }
  const pressed = () => group.locator("[aria-pressed=true]").allTextContents();
  assert.deepEqual(await pressed(), []);
  await button("Conway").tap();
  assert.deepEqual(await pressed(), ["Conway"]);
  await button("Xavier").tap();
  assert.deepEqual(await pressed(), ["Xavier"]);
  await button("Xavier").tap();
  assert.deepEqual(await pressed(), []);
  await button("Yukawa").press("Space");
  assert.deepEqual(await pressed(), ["Yukawa"]);
  assert.equal(calls.length, 0);
  await page.setViewportSize({ width: 1040, height: 780 });
  await button("概念 · 示例 0").click();
  await frame.getByLabel("地标详情").waitFor();
  await check();
  await button("Zermelo").click();
  assert.deepEqual(await pressed(), ["Zermelo"]);
  await frame.getByLabel("地标详情").waitFor();
  assert.equal(calls.length, 1);
});

test("On short and narrow screens, controls leave space for labels and tooltip citations", async (t) => {
  const { page, frame, button } = await workspace(
    t,
    { ...mapFixture(), mode: "explore" },
    () => null,
  );
  const map = frame.getByRole("dialog");
  for (const [width, height] of [
    [684, 465],
    [625, 350],
    [375, 800],
    [320, 390],
  ]) {
    await page.setViewportSize({ width, height });
    await button("重置视角").click();
    const first = button("概念 · 示例 0");
    await first.hover();
    await map.locator(".world-tip").waitFor();
    const clipped = await map.evaluate((el) => {
      const rect = (e) => e.getBoundingClientRect();
      const hud = Array.from(el.querySelectorAll(".world-glass"), rect).filter((r) => r.width);
      return Array.from(el.querySelectorAll(".world-label,.world-tip"))
        .filter((node) => {
          const r = rect(node);
          return (
            r.left < 0 ||
            r.top < 0 ||
            r.right > innerWidth ||
            r.bottom > innerHeight ||
            hud.some(
              (h) => r.left < h.right && r.right > h.left && r.top < h.bottom && r.bottom > h.top,
            )
          );
        })
        .map((node) => node.textContent);
    });
    assert.deepEqual(clipped, [], width + " × " + height);
  }
});

test("Long maps keep captions clear of member buttons, zoom and navigation after panning", async (t) => {
  const { page, frame, button } = await workspace(
    t,
    { ...mapFixture(311), mode: "explore" },
    () => null,
  );
  const map = frame.locator('[data-phase="open"]');
  await map.waitFor();
  const check = async () => {
    const labels = await map.evaluate(async (el) => {
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const controls = [...el.querySelectorAll(".world-glass")].map((n) =>
        n.getBoundingClientRect(),
      );
      const nodes = [...el.querySelectorAll(".world-label")];
      return {
        count: nodes.length,
        clipped: nodes
          .filter((n) => {
            const r = n.getBoundingClientRect();
            return (
              r.left < 0 ||
              r.right > innerWidth ||
              r.top < 0 ||
              r.bottom > innerHeight ||
              controls.some(
                (c) => r.left < c.right && r.right > c.left && r.top < c.bottom && r.bottom > c.top,
              )
            );
          })
          .map((n) => n.innerText),
      };
    });
    assert.ok(labels.count >= 2, JSON.stringify(page.viewportSize()));
    assert.deepEqual(labels.clipped, [], JSON.stringify(page.viewportSize()));
  };
  for (const [width, height] of [
    [1140, 678],
    [354, 693],
    [320, 380],
  ]) {
    await page.setViewportSize({ width, height });
    await button("重置视角").click();
    await check();
    await page.mouse.move(width / 2, height * 0.54);
    await page.mouse.down();
    await page.mouse.move(width / 2 - 31, height * 0.27, { steps: 5 });
    await page.mouse.up();
    await page.mouse.move(2, 2);
    await check();
  }
});

test("Moving past a chip does not change the graph. Dwell, scroll and selection behave independently", async (t) => {
  const { page, frame, button } = await workspace(t, data, () => null);
  const paths = frame.locator(".graph-canvas path");
  const weights = () =>
    paths.evaluateAll((nodes) => nodes.map((n) => n.getAttribute("stroke-width")));
  const day = frame.getByRole("button", { name: /2026-12-14 · xavier/ });
  await paths.first().waitFor({ state: "attached" });
  const rest = await weights();
  assert.ok(rest.every((w) => w === "1.4"));
  await button("概念 · 电势").hover();
  await page.mouse.move(1, 1);
  await page.waitForTimeout(290);
  assert.deepEqual(await weights(), rest);
  await day.hover();
  await page.mouse.move(1, 1);
  await page.waitForTimeout(280);
  assert.equal(await frame.getByRole("tooltip").count(), 0);
  await day.hover();
  await frame.getByRole("tooltip").waitFor();
  await day.dispatchEvent("wheel");
  await frame.getByRole("tooltip").waitFor({ state: "detached" });
  await button("概念 · 电势").hover();
  await paths.first().evaluate(
    (p) =>
      new Promise((resolve, reject) => {
        if (p.getAttribute("stroke-width") === "2") return resolve();
        const observer = new MutationObserver(() => {
          if (p.getAttribute("stroke-width") === "2") {
            observer.disconnect();
            resolve();
          }
        });
        observer.observe(p, { attributes: true });
        setTimeout(() => {
          observer.disconnect();
          reject(new Error("no hover preview"));
        }, 1200);
      }),
  );
  await button("缺口 · 边界条件").click();
  const pinned = await weights();
  await button("概念 · 高斯定律").hover();
  await page.waitForTimeout(290);
  assert.deepEqual(await weights(), pinned);
  assert.equal(await button("缺口 · 边界条件").getAttribute("aria-pressed"), "true");
  assert.equal(await frame.getByText(/人在学|像素探索/).count(), 0);
  assert.equal(await frame.getByText("CoLib", { exact: true }).count(), 1);
});

const sharedBounty = {
  id: "Q-012",
  title: "如何利用高斯定律确定电势？",
  status: "claimed",
  author_id: "yukawa",
  created_at: data.today,
  claimants: ["xavier"],
  reward: "milk_tea",
  citation: "《教材第1册》§1, p.1",
};
const tickets = (entry = sharedBounty) => ({
  ...data,
  viewer_id: "conway",
  can_manage_bounties: true,
  bounties: [entry],
});
function bountyHost(compact = false) {
  let entry = structuredClone(sharedBounty);
  return {
    tool: async (name, args) => {
      if (name === "dashboard") return tickets(entry);
      if (name !== "app_bounty" || args.bounty_id !== entry.id) return;
      if (args.action === "status") return { bounty: entry };
      if (!["claim", "release"].includes(args.action)) return;
      entry = { ...entry, claimants: args.action === "claim" ? ["xavier", "conway"] : ["xavier"] };
      return compact
        ? {
            bounty: entry,
            latest_receipt: {
              commit_hash: "a1b2c3d",
              member_id: "conway",
              text: "悬赏更新",
              reverted: false,
            },
          }
        : { dashboard: tickets(entry) };
    },
    solve: () => {
      entry = {
        ...entry,
        status: "solved",
        solved_at: "2026-12-15T14:38:00Z",
        solved_by: "conway",
        resolution: "已验证电势差与积分路径无关，见《教材第1册》§1, p.1",
        solution_slug: "potential",
      };
    },
  };
}

test("An explicit bounty note opens the unique Wiki and never a same-title PDF", async (t) => {
  const entry = { ...sharedBounty, title: "电势从何而来？", citation: "笔记《电势》" };
  const initial = { ...tickets(entry), books: [{ id: "book", title: "电势", pages: 20 }] };
  const { frame, button, calls } = await workspace(t, initial, (name, args) => {
    if (name === "app_bounty" && args.action === "status") return { bounty: entry };
    if (name === "dashboard") return note(potential);
  });
  await frame.locator('[data-bounty="Q-012"]').click();
  const dialog = frame.locator("dialog.bounty-dialog");
  await dialog.getByText("引用笔记").waitFor();
  await dialog.getByRole("button", { name: "电势", exact: true }).click();
  await button("笔记详情与操作").waitFor();
  assert.equal(calls.find((c) => c.name === "dashboard").arguments.path, potential.path);
  assert.equal(
    calls.some((c) => c.name === "app_pdf_page"),
    false,
  );
});

test("Ambiguous titles in a bounty remain plain text", async (t) => {
  const entry = { ...sharedBounty, title: "何为实在？", citation: "笔记《电势》" };
  const view = { ...tickets(entry), books: [{ id: "book", title: "电势", pages: 20 }] };
  view.graph = { nodes: [potential, node("other", "电势")], edges: [] };
  const { frame } = await workspace(t, view, () => ({ bounty: entry }));
  await frame.locator('[data-bounty="Q-012"]').click();
  const dialog = frame.locator("dialog.bounty-dialog");
  await dialog.getByText("电势", { exact: true }).waitFor();
  assert.equal(await dialog.getByRole("button", { name: "电势", exact: true }).count(), 0);
});

test("Only the detail can claim, another member stays after release, and context-only hosts offer a copyable review", async (t) => {
  const sim = bountyHost();
  const { page, frame, button, calls, ui, notify } = await workspace(t, tickets(), sim.tool, {
    host: { name: "Codex", capabilities: { updateModelContext: { text: {} } } },
    viewport: { width: 325, height: 720 },
  });
  const tile = frame.locator('[data-bounty="Q-012"]');
  await tile.click();
  const dialog = frame.getByRole("dialog", { name: "悬赏详情 Q-012" });
  await dialog.getByText("奶茶").waitFor();
  await dialog.getByText("1 人解答中").waitFor();
  assert.equal(await button("请 Agent 评阅").count(), 0);
  assert.ok(calls.every((c) => c.arguments.action === "status"));
  assert.equal(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth), true);
  await button("一起接榜").click();
  await dialog.getByText("2 人解答中").waitFor();
  await button("请 Agent 评阅").click();
  const text = await frame.getByLabel("Agent 指令").inputValue();
  assert.match(text, /Q-012.+讨论.+不查 PDF.+不提交、采纳或归档/);
  assert.equal(ui.filter((c) => c.method !== "ui/initialize").length, 0);
  await button("复制指令").click();
  await page.keyboard.press("Escape");
  await dialog.getByText("2 人解答中").waitFor();
  await notify({ commit: "abc", mode: "commit" });
  await button("退出接榜").click();
  await button("取消").click();
  assert.equal(calls.filter((c) => c.arguments.action === "release").length, 0);
  await button("退出接榜").click();
  await button("确认退出").click();
  await dialog.getByText("1 人解答中").waitFor();
  await dialog.getByText("xavier", { exact: true }).waitFor();
  await button("关闭悬赏详情").click();
  assert.ok(await tile.evaluate((el) => el === document.activeElement));
  assert.deepEqual(
    calls.filter((c) => c.arguments.action !== "status").map((c) => c.arguments.action),
    ["claim", "release"],
  );
  await button("更多悬赏").click();
  await tile.click();
  await button("一起接榜").waitFor();
});

test("Codex display negotiation, explicit message handoff, live review receipt and no confetti on history", async (t) => {
  const sim = bountyHost(true);
  const { page, frame, button, calls, ui, send } = await workspace(
    t,
    { ...tickets(), mode: "overview" },
    sim.tool,
    {
      reducedMotion: "no-preference",
      host: {
        name: "Codex",
        capabilities: { message: { text: {} } },
        context: {
          theme: "dark",
          displayMode: "inline",
          availableDisplayModes: ["inline", "fullscreen"],
        },
        respond: (method, params) =>
          method === "ui/request-display-mode" ? { mode: params.mode } : {},
      },
    },
  );
  await button("全屏查看").click();
  await button("退出全屏").waitFor();
  assert.deepEqual(ui[0].params.appCapabilities.availableDisplayModes, ["inline", "fullscreen"]);
  await frame.locator(".global-grid").waitFor();
  await frame.locator("html.dark").waitFor();
  await send({ method: "ui/notifications/host-context-changed", params: { theme: "light" } });
  await frame.locator("html:not(.dark)").waitFor();
  await frame.locator(".global-grid").waitFor();
  await button("更多书籍").click();
  await send({
    method: "ui/notifications/host-context-changed",
    params: { displayMode: "inline" },
  });
  await button("返回看板").click();
  await button("全屏查看").waitFor();
  assert.equal(await frame.locator(".global-grid").count(), 0);
  await send({
    method: "ui/notifications/host-context-changed",
    params: { displayMode: "fullscreen" },
  });
  await frame.locator(".global-grid").waitFor();
  const tile = frame.locator('[data-bounty="Q-012"]');
  await tile.click();
  await button("一起接榜").click();
  const stamp = frame.locator(".bounty-joined");
  await stamp.waitFor();
  assert.equal(await stamp.innerText(), "已接榜");
  assert.equal(calls.filter((c) => c.arguments.action === "status").length, 1);
  assert.equal(await stamp.evaluate((el) => getComputedStyle(el).animationName), "ticket-press");
  assert.equal(await stamp.locator(".stamp-ring i").count(), 10);
  await button("请 Agent 评阅").click();
  await frame.getByText("已发给当前对话").waitFor();
  const messages = ui.filter((c) => c.method === "ui/message");
  assert.equal(messages.length, 1);
  assert.match(messages[0].params.content[0].text, /Q-012.+最新一轮方案.+不提交、采纳或归档/);
  assert.ok(calls.every((c) => c.name === "app_bounty" && c.arguments.action !== "solve"));
  assert.equal(await frame.locator(".bounty-burst").count(), 0);
  sim.solve();
  const hosted = page.frames().find((f) => f.url() === origin + "panel");
  await hosted.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await frame.getByText("解答 · 电势").waitFor();
  assert.equal(await frame.locator(".bounty-burst").count(), 0);
  assert.equal(await stamp.count(), 0);
  assert.equal(await frame.locator(".bounty-stamp").innerText(), "已解决");
  await frame.getByText("解答 · 电势").waitFor();
  await button("关闭悬赏详情").click();
  await tile.click();
  await frame.getByText(/已验证电势差/).waitFor();
  assert.equal(await frame.locator(".bounty-burst").count(), 0);
  assert.equal(await button("请 Agent 评阅").count(), 0);
  await button("关闭悬赏详情").click();
  await button("退出全屏").click();
  await button("全屏查看").waitFor();
  assert.equal(await frame.locator(".global-grid").count(), 0);
  assert.equal(calls.filter((c) => c.name === "dashboard").length, 1);
});

test("Read-only Pages shows rewards in details but never claims, reviews or sends messages", async (t) => {
  const page = await browser.newPage({ viewport: { width: 420, height: 720 } });
  t.after(() => page.close());
  page.setDefaultTimeout(5000);
  await page.setContent(
    pages.replace(
      'type="application/json">{}</script>',
      'type="application/json">' + JSON.stringify(tickets()) + "</script>",
    ),
  );
  await page.locator('[data-bounty="Q-012"]').click();
  const detail = page.getByRole("dialog");
  await detail.getByText("奶茶").waitFor();
  assert.equal(await detail.getByRole("button", { name: /接榜|验收|讨论/ }).count(), 0);
  assert.equal(await page.getByRole("button", { name: /^下载《/ }).count(), 0);
  await page.keyboard.press("Escape");
  await detail.waitFor({ state: "detached" });
});

test("A linked gap on both graph and map leads to the existing ticket without publishing or claiming", async (t) => {
  const ticket = { ...sharedBounty, gap_slug: "boundary" };
  const { frame, page, button, calls } = await workspace(t, tickets(ticket), (name, args) =>
    name === "app_bounty" && args.action === "status" ? { bounty: ticket } : undefined,
  );
  const linked = frame.getByRole("region", { name: "相关悬赏" });
  const dialog = frame.getByRole("dialog", { name: "悬赏详情 Q-012" });
  await button("缺口 · 边界条件").click();
  await linked.getByText(ticket.title).click();
  await dialog.getByText("奶茶").waitFor();
  await button("关闭悬赏详情").click();
  await button("另提一个问题").click();
  await button("甜点").click();
  await button("关闭悬赏编辑").click();
  await button("探索").click();
  await button("缺口 · 边界条件").click();
  await linked.getByText(ticket.title).click();
  await button("一起接榜").waitFor();
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  await frame.getByLabel("地标详情").waitFor();
  await button("另提一个问题").click();
  assert.equal(await button("甜点").getAttribute("aria-pressed"), "true");
  assert.ok(calls.every((c) => c.arguments.action === "status"));
});

test("Large library keeps a bounded list, supports mixed filters, and restores the same place after reading", async (t) => {
  const books = Array.from({ length: 248 }, (_, i) => ({
    id: "class-" + (i + 1),
    title: ["电磁学教材", "相对论讲义", "综述论文", "期末资料"][i % 4] + " 第" + (i + 1) + "册",
    kind: ["book", "lecture", "paper", "other"][i % 4],
    pages: 3,
    updated: "2026-12-15",
    uploader_id: members[Math.floor(i / 4) % 2].id,
    readers: [],
  }));
  const sheet = await browser.newPage();
  await sheet.setContent("<h1>Test lecture</h1>");
  const pdf = (await sheet.pdf()).toString("base64");
  await sheet.close();
  const { page, frame, button, calls, notify } = await workspace(
    t,
    { ...data, viewer_id: "conway", books },
    (name, args) => {
      if (name === "dashboard")
        return {
          mode: "pdf",
          title: books.find((b) => b.id === args.book_slug).title,
          book_slug: args.book_slug,
          page: args.page || 1,
          total_pages: 3,
          chapters: [],
          updated: "2026-12-15",
          members,
        };
      if (name === "app_pdf_page") return { pdf_base64: pdf, page: args.page };
    },
    { viewport: { width: 345, height: 625 } },
  );
  await button("更多书籍").waitFor();
  assert.equal(await frame.locator("button[data-volume]").count(), 3);
  await button("更多书籍").click();
  const panel = page.frames().find((f) => f.url() === origin + "panel");
  await frame.getByText("248 本馆藏").waitFor();
  assert.equal(await frame.locator("button[data-volume]").count(), 10);
  await button("讲义").click();
  await frame.getByLabel("按上传者筛选").selectOption("conway");
  await frame.getByText("31 条结果").waitFor();
  assert.ok(await frame.locator("html").evaluate((el) => el.scrollWidth <= el.clientWidth));
  await button("下一组书籍").click();
  await frame.getByText("第 2 / 4 页").waitFor();
  const target = frame.locator("button[data-volume]").nth(7);
  await target.scrollIntoViewIfNeeded();
  const id = await target.getAttribute("data-volume");
  const before = await panel.evaluate(() => window.scrollY);
  assert.equal(calls.length, 0);
  await target.click();
  await frame.locator('[data-pdf-page][aria-current="page"] canvas:visible').waitFor();
  await button("下一页").click();
  await frame.locator('[data-pdf-page="2"][aria-current="page"]').waitFor();
  assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "2");
  await frame.locator('[data-pdf-page][aria-current="page"] canvas:visible').waitFor();
  await button("返回").click();
  await frame.getByText("第 2 / 4 页").waitFor();
  assert.equal(await target.getAttribute("data-volume"), id);
  assert.match(await target.getAttribute("aria-label"), /^续读.*第 2 页/);
  assert.equal(await target.evaluate((el) => el === document.activeElement), true);
  assert.ok(Math.abs(before - (await panel.evaluate(() => window.scrollY))) < 6);
  await button("清除筛选").click();
  await frame.getByLabel("查找馆藏").fill("ＣＬＡＳＳ－" + id.split("-")[1] + " @conway 课件");
  await frame.getByText("1 条结果").waitFor();
  await frame.getByLabel("查找馆藏").press("Enter");
  await frame.locator('[data-pdf-page="2"][aria-current="page"]').waitFor();
  assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "2");
  assert.equal(calls.filter((c) => c.name === "dashboard").at(-1).arguments.page, 2);
  await page.keyboard.press("Escape");
  await frame.getByText("1 条结果").waitFor();
  await page.keyboard.press("Escape");
  await button("最近阅读").click();
  await frame.getByText("1 条结果").waitFor();
  await button("返回看板").click();
  await button("更多书籍").waitFor();
  assert.ok(await button("更多书籍").evaluate((el) => el === document.activeElement));
  assert.equal(await frame.locator("button[data-volume]").first().getAttribute("data-volume"), id);
  const changed = books.map((book) => (book.id === id ? { ...book, updated: "2026-12-16" } : book));
  await notify({ ...data, viewer_id: "conway", books: changed });
  await frame.locator('button[data-volume="' + id + '"][aria-label^="预览"]').waitFor();
  await notify({ ...data, viewer_id: "xavier", books });
  await button("更多书籍").click();
  assert.equal(await button("最近阅读").count(), 0);
  assert.equal(await frame.getByRole("button", { name: /^续读《/ }).count(), 0);
});

test("Many archived bounties paginate locally, filter participants, and search the agent's conclusion", async (t) => {
  const bounties = Array.from({ length: 161 }, (_, i) => ({
    ...sharedBounty,
    id: "Q-" + (i + 101),
    title: "电磁学讨论 第" + i + "题",
    status: "solved",
    solved_by: "yukawa",
    resolution: "用高斯面检验，记录编号 R" + (900 + i),
    claimants: i % 2 ? ["xavier"] : ["conway"],
  }));
  const { frame, page, button, calls } = await workspace(
    t,
    { ...data, bounties },
    () => undefined,
    { viewport: { width: 340, height: 720 }, host: { scriptOnly: true } },
  );
  await button("更多悬赏").click();
  await frame.getByText("161 条悬赏").waitFor();
  const tiles = frame.locator("[data-bounty]");
  assert.equal(await tiles.count(), 12);
  await button("第 1 / 14 页").click();
  const jump = frame.getByLabel("输入页码");
  await jump.fill("15");
  await jump.press("Enter");
  assert.ok(await jump.isVisible(), "out-of-range pages must remain editable");
  await jump.fill("14");
  await jump.press("Enter");
  await button("第 14 / 14 页").waitFor();
  assert.equal(await tiles.count(), 5);
  await button("xavier").click();
  await frame.getByText("80 条结果").waitFor();
  await button("第 1 / 7 页").waitFor();
  await page.keyboard.press("/");
  const field = frame.getByLabel("查找悬赏");
  assert.ok(await field.evaluate((el) => el === document.activeElement));
  await field.fill("Ｒ９０１ 高斯面 @xavier 奶茶");
  await frame.getByText("1 条结果").waitFor();
  await field.evaluate((el) =>
    el.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true, isComposing: true }),
    ),
  );
  assert.equal(await frame.getByRole("dialog").count(), 0);
  await field.press("Enter");
  await frame.getByRole("dialog", { name: "悬赏详情 Q-102" }).waitFor();
  await page.keyboard.press("Escape");
  await frame.getByRole("dialog").waitFor({ state: "detached" });
  await page.keyboard.press("Escape");
  await frame.getByText("80 条结果").waitFor();
  await page.keyboard.press("Escape");
  await button("第 1 / 14 页").waitFor();
  await page.keyboard.press("Escape");
  await button("更多悬赏").waitFor();
  assert.equal(calls.length, 0);
});

test("Sidebar history shares the same links and restores host results without loading them again", async (t) => {
  const { frame, page, button, calls, notify } = await workspace(
    t,
    { ...data, mode: "overview" },
    (name, args) => {
      if (name === "dashboard") return note(args.path === gauss.path ? gauss : potential);
    },
    { viewport: { width: 375, height: 630 } },
  );
  await button("概念 · 电势").click();
  const wikiLink = frame.locator(".reading-body").getByRole("button", { name: "高斯定律" });
  await wikiLink.click();
  await frame.getByRole("heading", { name: "高斯定律" }).first().waitFor();
  await page.keyboard.press("Escape");
  await frame.getByRole("heading", { name: "电势" }).first().waitFor();
  await button("返回").click();
  await button("概念 · 电势").waitFor();
  assert.equal(calls.length, 2);
  assert.ok(await button("概念 · 电势").evaluate((el) => el === document.activeElement));
  const preset = note(potential);
  preset.polished.markdown += "\n\n宿主直接提供的正文。";
  await notify(preset);
  await frame.getByText("宿主直接提供的正文。").waitFor();
  await wikiLink.click();
  await frame.getByRole("heading", { name: "高斯定律" }).first().waitFor();
  await button("返回").click();
  await frame.getByText("宿主直接提供的正文。").waitFor();
  assert.equal(calls.length, 2);
  await notify({
    ...preset,
    polished: { ...preset.polished, markdown: "# 电势\n\n宿主更新后的文字。" },
  });
  await frame.getByText("宿主更新后的文字。").waitFor();
  assert.equal(calls.length, 2);
});

test("Preview from a scrolled dashboard returns to the same book on both sidebar and global layouts", async (t) => {
  const sheet = await browser.newPage();
  await sheet.setContent("<h1>Sample</h1>");
  const pdf = (await sheet.pdf()).toString("base64");
  await sheet.close();
  const { frame, page, button, calls, notify } = await workspace(
    t,
    { ...data, mode: "overview", viewer_id: "conway" },
    (name, args) => {
      if (name === "dashboard")
        return {
          mode: "pdf",
          title: "教材",
          book_slug: args.book_slug,
          page: args.page || 1,
          total_pages: 2,
          chapters: [],
          members,
        };
      if (name === "app_pdf_page") return { pdf_base64: pdf, page: args.page };
    },
    { viewport: { width: 345, height: 590 } },
  );
  const panel = page.frames().find((f) => f.url() === origin + "panel");
  for (const mode of ["overview", "global"]) {
    if (mode === "global") {
      await notify({ ...data, viewer_id: "conway" });
      await frame.locator(".global-grid").waitFor();
    }
    const book = frame.locator('button[data-volume="book-2"]');
    await book.scrollIntoViewIfNeeded();
    const before = await panel.evaluate(() => window.scrollY);
    assert.ok(before > 100);
    await book.click();
    await frame.locator('[data-pdf-page][aria-current="page"] canvas:visible').waitFor();
    assert.equal(await panel.evaluate(() => window.scrollY), 0);
    if (mode === "overview") await button("下一页").click();
    await frame.locator('[data-pdf-page="2"][aria-current="page"]').waitFor();
    assert.equal(await frame.getByLabel("页码", { exact: true }).inputValue(), "2");
    await frame.locator('[data-pdf-page][aria-current="page"] canvas:visible').waitFor();
    await button("返回").click();
    await book.waitFor();
    assert.ok(await book.evaluate((el) => el === document.activeElement));
    assert.ok(Math.abs(before - (await panel.evaluate(() => window.scrollY))) < 6);
  }
  assert.deepEqual(
    calls.filter((c) => c.name === "dashboard").map((c) => c.arguments.page),
    [undefined, 2],
  );
});

test("Pages catalogue never exposes private PDF actions or reading positions", async (t) => {
  const page = await browser.newPage({ viewport: { width: 320, height: 520 } });
  t.after(() => page.close());
  page.setDefaultTimeout(5000);
  const books = Array.from({ length: 115 }, (_, i) => ({
    ...data.books[0],
    id: "class-" + i,
    title: "期末讲义 " + i,
  }));
  await page.setContent(
    pages.replace(
      'type="application/json">{}</script>',
      'type="application/json">' + JSON.stringify({ ...data, books }) + "</script>",
    ),
  );
  await page.getByRole("button", { name: "更多书籍" }).click();
  await page.getByText("115 本馆藏").waitFor();
  await page.getByLabel("查找馆藏").fill("讲义 113");
  await page.getByText("期末讲义 113").waitFor();
  assert.equal(await page.getByRole("button", { name: /^下载|预览|续读|最近阅读/ }).count(), 0);
  assert.ok(await page.locator("html").evaluate((el) => el.scrollWidth <= el.clientWidth));
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "更多书籍" }).waitFor();
});

test("A host refusing a chat handoff leaves a manual instruction, and reduced motion skips the spray", async (t) => {
  const sim = bountyHost();
  const { frame, page, button, ui } = await workspace(t, tickets(), sim.tool, {
    host: {
      name: "Codex",
      capabilities: { message: { text: {} } },
      respond: (method) => (method === "ui/message" ? { isError: true } : {}),
    },
  });
  await frame.locator('[data-bounty="Q-012"]').click();
  await button("一起接榜").click();
  await button("请 Agent 评阅").click();
  await frame.getByLabel("Agent 指令").waitFor();
  assert.equal(await frame.getByText("已发给当前对话").count(), 0);
  assert.equal(ui.filter((c) => c.method === "ui/message").length, 1);
  await page.keyboard.press("Escape");
  sim.solve();
  await page
    .frames()
    .find((f) => f.url() === origin + "panel")
    .evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await frame.getByText("解答 · 电势").waitFor();
  assert.equal(await frame.locator(".bounty-burst > *").count(), 0);
});

test("Host can open a scoped catalogue and a specific question without a write or a second dashboard lookup", async (t) => {
  const sim = bountyHost();
  const initial = { ...tickets(), mode: "library", search_query: "教材 第6册" };
  const { frame, button, notify, calls } = await workspace(t, initial, sim.tool, {
    viewport: { width: 350, height: 625 },
  });
  const query = frame.getByLabel("查找馆藏");
  await query.waitFor();
  assert.equal(await query.inputValue(), "教材 第6册");
  await frame.locator('[data-volume="book-5"]').waitFor();
  assert.equal(await frame.locator("[data-volume]").count(), 1);
  await notify({ ...initial, search_query: "第4册" });
  await frame.locator('[data-volume="book-3"]').waitFor();
  assert.equal(await query.inputValue(), "第4册");
  await button("返回看板").click();
  await button("更多书籍").click();
  assert.equal(await query.inputValue(), "");
  await notify({ ...tickets(), mode: "bounties", focus_bounty_id: "Q-012" });
  const detail = frame.getByRole("dialog", { name: "悬赏详情 Q-012" });
  await detail.getByText("1 人解答中").waitFor();
  await button("关闭悬赏详情").click();
  await frame.getByRole("heading", { name: "悬赏大厅" }).waitFor();
  await button("返回").click();
  await button("更多悬赏").waitFor();
  assert.ok(calls.every((c) => c.name === "app_bounty" && c.arguments.action === "status"));
});

const longParagraphs = Array.from(
  { length: 75 },
  (_, i) => "在介质的分界面上，平行于表面的电场分量连续。第 " + (1 + i) + " 步。",
).join("\n\n");
const snapScroll = (where) => where.evaluate((el) => el.scrollTop);
const scrollTo = (where, y) =>
  where.evaluate((el, y) => {
    el.scrollTop = y;
    return new Promise((done) =>
      requestAnimationFrame(() => requestAnimationFrame(() => done(el.scrollTop))),
    );
  }, y);
async function swipe(page, target, dx, dy = 0) {
  const client = await page.context().newCDPSession(page);
  try {
    const box = await target.boundingBox();
    const dispatch = (type, t) =>
      client.send("Input.dispatchTouchEvent", {
        type,
        touchPoints:
          type === "touchEnd"
            ? []
            : [
                {
                  x: box.x + box.width / 2 + (t - 0.5) * dx,
                  y: box.y + box.height / 2 + (t - 0.5) * dy,
                  radiusX: 3,
                  radiusY: 3,
                  force: 0.7,
                },
              ],
      });
    await dispatch("touchStart", 0);
    for (let step = 1; step <= 5; step++) await dispatch("touchMove", step / 5);
    await dispatch("touchEnd", 1);
  } finally {
    await client.detach();
  }
}

test("Note versions show study and revision dates, keep the requested original and fetch only selected editions", async (t) => {
  const initial = sources[0];
  const edited = {
    ...initial,
    path: initial.path.replace(".md", "--v2.md"),
    revision: { previous: initial.path, root: initial.path, number: 2, revised_on: "2026-12-17" },
  };
  const payload = { ...note(potential), raw_sources: [edited, initial, sources[1]] };
  const { frame, calls, button } = await workspace(t, data, async (name, args) => {
    if (name === "dashboard") return payload;
    if (name === "app_raw_note") {
      const source = payload.raw_sources.find((s) => s.path === args.path);
      return { ...source, markdown: source === edited ? "修订后的推导" : "原来的推导" };
    }
  });
  await button("概念 · 电势").click();
  await frame.getByRole("tab", { name: "原始笔记" }).click();
  const picker = frame.getByLabel("选择原始笔记");
  await frame.getByText("修订后的推导").waitFor();
  assert.equal(await picker.inputValue(), edited.path);
  const options = await picker.locator("option").allTextContents();
  assert.match(options[0], /xavier · 第 2 版 · 2026-12-17/);
  assert.match(options[1], /xavier · 首稿 · 2026-12-14/);
  assert.doesNotMatch(options[2], /首稿|第 2 版/);
  await picker.selectOption(initial.path);
  await frame.getByText("原来的推导").waitFor();
  await frame.getByRole("tab", { name: "润色笔记" }).click();
  await frame.getByRole("tab", { name: "原始笔记" }).click();
  assert.equal(await picker.inputValue(), initial.path);
  assert.deepEqual(
    calls.filter((c) => c.name === "app_raw_note").map((c) => c.arguments.path),
    [edited.path, initial.path],
  );
});

test("Uncited versions are opt-in and never added to a downloaded Wiki", async (t) => {
  const original = sources[0];
  const extra = {
    ...original,
    path: original.path.replace(".md", "--v2.md"),
    revision: { previous: original.path, root: original.path, number: 2, revised_on: "2026-12-17" },
  };
  const payload = { ...note(potential), raw_sources: [original], raw_history: [extra] };
  const { page, frame, calls, button } = await workspace(t, data, async (name, args) => {
    if (name === "dashboard") return payload;
    if (name === "app_raw_note")
      return args.path === extra.path
        ? { ...extra, markdown: "后续推导" }
        : { ...original, markdown: "引用的推导" };
  });
  await button("概念 · 电势").click();
  await frame.getByRole("tab", { name: "原始笔记" }).click();
  await frame.getByText("引用的推导").waitFor();
  const picker = frame.getByLabel("选择原始笔记");
  assert.equal(await picker.inputValue(), original.path);
  assert.equal(await picker.locator("optgroup").getAttribute("label"), "其他版本（本页未引用）");
  assert.deepEqual(
    calls.filter((c) => c.name === "app_raw_note").map((c) => c.arguments.path),
    [original.path],
  );
  await picker.selectOption(extra.path);
  await frame.getByText("后续推导").waitFor();
  await frame.getByText(/第 2 版 · 未引用/).waitFor();
  await frame.getByRole("tab", { name: "润色笔记" }).click();
  await button("笔记详情与操作").click();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    button("下载润色笔记").click(),
  ]);
  const file = readFileSync(await download.path(), "utf8");
  assert.deepEqual(JSON.parse(/^sources: (.*)$/m.exec(file)[1]), [original.path]);
  assert.ok(!file.includes(extra.path));
});

test("The reader keeps all edges fixed and retains three independent positions when raw replies arrive out of order", async (t) => {
  let release;
  const first = new Promise((resolve) => {
    release = resolve;
  });
  const { frame, button, page, calls } = await workspace(
    t,
    data,
    async (name, args) => {
      if (name === "dashboard") {
        const root = args.path === potential.path;
        const result = note(root ? potential : gauss);
        result.polished.markdown += "\n\n" + longParagraphs;
        if (root) result.polished.citations = ["《教材第1册》 §1, p.2", "《找不到的书》 §7, p.4"];
        return result;
      }
      if (name === "app_raw_note") {
        const source = sources.find((s) => s.path === args.path);
        if (source === sources[0]) await first;
        return { ...source, markdown: "# " + source.member_id + " 的演算\n\n" + longParagraphs };
      }
    },
    { viewport: { width: 1360, height: 900 } },
  );
  const version = (name) => frame.getByRole("tab", { name, exact: true });
  const pixels = async () =>
    frame.locator(".note-reader").evaluate((el) => {
      const box = (sel) => {
        const bound = [...el.querySelectorAll(sel)]
          .find((e) => e.clientHeight)
          ?.getBoundingClientRect();
        return [bound.x, bound.y, bound.width, bound.height];
      };
      return ["h1", "[role=tablist]", ".note-paper", ".note-body"].map(box);
    });
  const body = frame.locator(".note-body:visible");
  const shelfWidth = await frame
    .locator(".board-side")
    .evaluate((el) => el.getBoundingClientRect().width);
  await button("概念 · 电势").click();
  await version("润色笔记").waitFor();
  const start = await pixels();
  assert.ok(Math.abs(start[2][2] - shelfWidth) < 3);
  assert.ok(start[2][1] + start[2][3] >= 900 - 96);
  assert.equal(await frame.getByText(/概念 · \d+ 缺口|^关联$/).count(), 0);
  assert.equal(await frame.getByRole("tab", { name: "并排对照" }).count(), 0);
  assert.equal(await frame.getByText(potential.path).count(), 0);
  assert.equal(await scrollTo(body, 313), 313);
  await version("原始笔记").click();
  await frame.getByRole("status").filter({ hasText: "原稿" }).waitFor();
  assert.deepEqual(await pixels(), start);
  const author = frame.getByLabel("选择原始笔记");
  await author.selectOption(sources[1].path);
  await body.getByText("conway 的演算").waitFor();
  assert.deepEqual(await pixels(), start);
  await scrollTo(body, 512);
  release();
  await author.selectOption(sources[0].path);
  await body.getByText("xavier 的演算").waitFor();
  await scrollTo(body, 713);
  await author.selectOption(sources[1].path);
  assert.equal(await snapScroll(body), 512);
  await version("润色笔记").click();
  assert.equal(await snapScroll(body), 313);
  await version("原始笔记").click();
  assert.equal(await snapScroll(body), 512);
  await author.selectOption(sources[0].path);
  assert.equal(await snapScroll(body), 713);
  assert.equal(calls.filter((c) => c.name === "app_raw_note").length, 2);
  await button("笔记详情与操作").click();
  const menu = frame.locator("[data-note-menu]");
  await menu.getByText(sources[0].path).waitFor();
  await menu.getByRole("button", { name: "高斯定律", exact: true }).click();
  await frame.getByRole("heading", { name: "高斯定律", exact: true }).waitFor();
  await button("返回").click();
  await body.getByText("xavier 的演算").waitFor();
  assert.equal(await snapScroll(body), 713);
  assert.equal(calls.length, 4);
  await button("并排对照").click();
  assert.equal(await body.count(), 2);
  assert.equal(await snapScroll(body.first()), 313);
  assert.equal(await snapScroll(body.last()), 713);
  await button("并排对照").click();
  await page.setViewportSize({ width: 375, height: 750 });
  await button("并排对照").waitFor({ state: "detached" });
  const narrow = await pixels();
  await version("润色笔记").click();
  assert.deepEqual(await pixels(), narrow);
  assert.equal(await frame.locator("html").evaluate((el) => el.scrollWidth), 375);
});

test("Version changes animate the indicator without moving the paper or reloading a source", async (t) => {
  const { frame, button, page, calls } = await workspace(
    t,
    data,
    (name) => (name === "dashboard" ? note(potential) : { ...sources[0], markdown: "# 原始演算" }),
    { viewport: { width: 1680, height: 1000 }, reducedMotion: "no-preference" },
  );
  await button("概念 · 电势").click();
  const tabs = frame.locator(".note-tabs");
  await tabs.waitFor();
  const surface = frame.locator(".note-paper:visible");
  await surface.evaluate((el) =>
    Promise.all(
      el
        .closest(".note-reader")
        .getAnimations({ subtree: true })
        .map((a) => a.finished),
    ),
  );
  const initial = await surface.boundingBox();
  const raw = frame.getByRole("tab", { name: "原始笔记" });
  const wiki = frame.getByRole("tab", { name: "润色笔记" });
  const indicator = () =>
    tabs.evaluate((el) => {
      const style = getComputedStyle(el, "::before");
      return [
        style.transitionDuration,
        new DOMMatrix(style.transform === "none" ? undefined : style.transform).m41,
        parseFloat(style.width),
      ];
    });
  assert.notEqual((await indicator())[0], "0s");
  await raw.click();
  await frame.getByText("原始演算", { exact: true }).first().waitFor();
  await wiki.click();
  await raw.click();
  await tabs.evaluate((el) =>
    Promise.all(el.getAnimations({ subtree: true }).map((a) => a.finished)),
  );
  const [, x, width] = await indicator();
  assert.ok(Math.abs(x - width) < 1 && width > 0);
  assert.deepEqual(await surface.boundingBox(), initial);
  assert.equal(calls.filter(({ name }) => name === "app_raw_note").length, 1);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await wiki.click();
  assert.deepEqual((await indicator()).slice(0, 2), ["0s", 0]);
  assert.equal(await surface.evaluate((el) => el.getAnimations({ subtree: true }).length), 0);
});

test("Touch, trackpad and reading keys navigate notes without intercepting code scrolling or diagonal strokes", async (t) => {
  const start = note(potential);
  start.polished.markdown =
    "# 电势\n\n~~~txt\n" + "0123456789".repeat(17) + "\n~~~\n\n" + longParagraphs;
  const { frame, page, button, calls } = await workspace(
    t,
    { ...data, mode: "overview" },
    (name) => {
      if (name === "dashboard") return start;
      if (name === "app_raw_note")
        return { ...sources[0], markdown: "# 原始推导\n\n" + longParagraphs };
    },
    {
      hasTouch: true,
      viewport: { width: 375, height: 758 },
      host: { name: "Antigravity", context: { theme: "dark" } },
    },
  );
  await button("概念 · 电势").tap();
  const wiki = frame.getByRole("region", { name: "润色笔记正文" });
  const raw = frame.getByRole("region", { name: "原始笔记正文" });
  await wiki.waitFor();
  const code = wiki.locator("pre");
  assert.ok(await code.evaluate((el) => el.scrollWidth > el.clientWidth));
  await swipe(page, code, -148);
  assert.equal(await wiki.isVisible(), true);
  await wiki.press("PageDown");
  const y = await snapScroll(wiki);
  assert.ok(y > 270);
  await wiki.press("PageUp");
  assert.equal(await snapScroll(wiki), 0);
  await wiki.press("Space");
  assert.equal(await snapScroll(wiki), y);
  await swipe(page, wiki, -134, -6);
  await raw.getByText("原始推导").waitFor();
  await swipe(page, raw, 145, 5);
  await wiki.waitFor();
  assert.equal(await snapScroll(wiki), y);
  await wiki.dispatchEvent("wheel", { deltaX: 75, deltaY: 68 });
  assert.ok(await wiki.isVisible());
  await wiki.hover();
  await page.mouse.wheel(102, 2);
  await raw.waitFor();
  await raw.press("ArrowLeft");
  await wiki.waitFor();
  await page.keyboard.press("ArrowRight");
  await raw.waitFor();
  await page.keyboard.press("PageDown");
  assert.ok((await snapScroll(raw)) > 250);
  assert.equal(calls.filter((c) => c.name === "app_raw_note").length, 1);
  assert.equal(await frame.locator("html").evaluate((el) => el.scrollWidth), 375);
});

async function samplePdf({ width = "450px", height = "640px" } = {}) {
  const sheet = await browser.newPage();
  try {
    await sheet.setContent("<h1>PDF</h1><p>Notes</p>");
    return (await sheet.pdf({ width, height, pageRanges: "1" })).toString("base64");
  } finally {
    await sheet.close();
  }
}

const pdfPayload = (total, page = 1) => ({
  mode: "pdf",
  book_slug: "book-0",
  title: "教材第1册",
  viewer_id: "conway",
  page,
  total_pages: total,
  members,
  chapters: [],
});
const pdfAt = (frame, n) =>
  frame.locator('[data-pdf-page="' + n + '"][aria-current="page"] canvas');

test("Continuous PDF scroll, real swipes and keys advance the bookmark only after the visible page succeeds", async (t) => {
  const pdf = await samplePdf();
  let fail = true;
  const { frame, page, button, calls } = await workspace(
    t,
    { ...data, mode: "overview", viewer_id: "conway", books: [{ ...data.books[0], pages: 820 }] },
    (name, args) => {
      if (name === "dashboard") return pdfPayload(820, args.page);
      if (name === "app_pdf_page") {
        if (args.page === 4 && fail) return error("请稍后再试");
        return { book_slug: args.book_slug, page: args.page, pdf_base64: pdf };
      }
    },
    { hasTouch: true, viewport: { width: 375, height: 775 } },
  );
  const slices = () => calls.filter((c) => c.name === "app_pdf_page").map((c) => c.arguments.page);
  const read = frame.locator(".pdf-viewport");
  const bookmark = () =>
    read.evaluate(
      () =>
        JSON.parse(localStorage.getItem(JSON.stringify(["colib.reading.v1", "conway"])) || "[]")[0]
          ?.page,
    );
  await button("预览《教材第1册》").click();
  await pdfAt(frame, 1).waitFor();
  await frame.locator('[data-pdf-page="2"] canvas').waitFor();
  assert.equal(await bookmark(), 1);
  assert.deepEqual(slices(), [1, 2]);
  await read.hover();
  await page.mouse.wheel(0, 390);
  await pdfAt(frame, 2).waitFor();
  assert.equal(await bookmark(), 2);
  await swipe(page, read, -166, 4);
  await pdfAt(frame, 3).waitFor();
  await swipe(page, read, 148, 4);
  await pdfAt(frame, 2).waitFor();
  await read.press("ArrowRight");
  await pdfAt(frame, 3).waitFor();
  const area = await read.boundingBox();
  await page.mouse.move(area.x + 80, area.y + 100);
  await page.mouse.wheel(93, 0);
  await page.mouse.wheel(85, 0);
  await frame.locator('[data-pdf-page="4"][aria-current="page"]').getByRole("alert").waitFor();
  assert.equal(await bookmark(), 3);
  fail = false;
  await button("重试").click();
  await pdfAt(frame, 4).waitFor();
  assert.equal(await bookmark(), 4);
  await button("放大").click();
  assert.ok(await read.evaluate((el) => el.scrollWidth > el.clientWidth));
  await swipe(page, read, -132);
  assert.equal(await pdfAt(frame, 4).count(), 1);
  await button("恢复适合页宽").click();
  await read.press("PageDown");
  await pdfAt(frame, 5).waitFor();
  await read.press("PageUp");
  await pdfAt(frame, 4).waitFor();
  const number = frame.getByLabel("页码", { exact: true });
  await number.fill("８０３");
  await number.press("Enter");
  await pdfAt(frame, 803).waitFor();
  assert.equal(await bookmark(), 803);
  assert.ok(slices().every((n) => n <= 8 || Math.abs(n - 803) <= 2));
  assert.ok((await frame.locator("[data-pdf-page]").count()) <= 5);
  await button("返回").click();
  await button("续读《教材第1册》第 803 页").waitFor();
  await button("续读《教材第1册》第 803 页").click();
  await pdfAt(frame, 803).waitFor();
  assert.equal(calls.filter((c) => c.name === "dashboard").at(-1).arguments.page, 803);
});

test("A delayed landscape sheet preserves the reading position, chapter jumps skip pages and stale slices are rejected", async (t) => {
  const [normal, landscape] = await Promise.all([
    samplePdf(),
    samplePdf({ width: "820px", height: "410px" }),
  ]);
  let resume;
  const earlier = new Promise((r) => {
    resume = r;
  });
  let wrong = true;
  const { page, frame, button, calls } = await workspace(
    t,
    {
      ...pdfPayload(2800, 300),
      chapters: [
        { num: 1, title: "上册", start_page: 1, end_page: 1600 },
        { num: 2, title: "下册", start_page: 1601, end_page: 2800 },
      ],
    },
    async (name, args) => {
      if (name !== "app_pdf_page") return;
      const n = args.page;
      if (n === 299) await earlier;
      if (n === 1601 && wrong) return { book_slug: "other-book", page: 1600, pdf_base64: normal };
      return { page: n, book_slug: args.book_slug, pdf_base64: n === 299 ? landscape : normal };
    },
    { viewport: { width: 850, height: 800 } },
  );
  const viewport = frame.locator(".pdf-viewport");
  const pos = () =>
    viewport.evaluate((el) => {
      const sheet = el.querySelector('[aria-current="page"]');
      return sheet.getBoundingClientRect().top - el.getBoundingClientRect().top;
    });
  await pdfAt(frame, 300).waitFor();
  const y = await snapScroll(viewport);
  await scrollTo(viewport, y + 74);
  const before = await pos();
  assert.equal(before, -65);
  resume();
  await frame.locator('[data-pdf-page="299"] canvas').waitFor();
  assert.ok((await snapScroll(viewport)) < y - 400);
  assert.ok(Math.abs((await pos()) - before) < 1);
  const ratio = async () =>
    viewport.evaluate((el) => {
      const box = el.querySelector('[aria-current="page"]').getBoundingClientRect();
      return (el.getBoundingClientRect().top - box.top + 9) / box.height;
    });
  const anchor = await ratio();
  await button("放大").click();
  assert.ok(Math.abs((await ratio()) - anchor) < 0.002);
  await page.setViewportSize({ width: 360, height: 680 });
  await frame
    .locator('[data-pdf-page="300"]')
    .evaluate(
      (el) => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r()))),
    );
  assert.ok(Math.abs((await ratio()) - anchor) < 0.004);
  await frame.getByRole("combobox", { name: "书签跳转" }).selectOption("2");
  await frame.getByRole("alert").filter({ hasText: "与请求不符" }).waitFor();
  assert.equal(await pdfAt(frame, 1601).count(), 0);
  wrong = false;
  await button("重试").click();
  await pdfAt(frame, 1601).waitFor();
  assert.ok(
    calls.every(
      (c) => Math.abs(c.arguments.page - 300) < 4 || Math.abs(c.arguments.page - 1601) < 4,
    ),
  );
  assert.equal(await frame.locator("html").evaluate((e) => e.scrollWidth), 360);
});

test("Neutral board and library stay compact. Member colors agree across surfaces and custom colors survive theme changes", async (t) => {
  const themeMembers = [
    ["conway", "#16a34a", "#4ade80", "#237f66", "#62be9f"],
    ["xavier", "#2563eb", "#60a5fa", "#486eb4", "#88abe8"],
    ["yukawa", "#ea580c", "#fb923c", "#b15b28", "#e89c65"],
    ["zermelo", "#7c3aed", "#a78bfa", "#8860ad", "#bd99e5"],
    ["custom", "#16a34a", "#c6b27f", "#16a34a", "#c6b27f"],
  ];
  const input = {
    ...tickets(),
    latest_receipt: null,
    members: themeMembers.map(([id, light_color, dark_color]) => ({
      id,
      display_name: id,
      role: "member",
      light_color,
      dark_color,
    })),
    heatmap: themeMembers.map(([member_id], i) => ({
      date: "2026-12-" + (11 + i),
      entries: [{ member_id, summary: member_id }],
    })),
    graph: {
      nodes: [{ ...potential, contributors: themeMembers.map((item) => item[0]) }, gap],
      edges: data.graph.edges,
    },
  };
  const { frame, button, send, calls } = await workspace(t, input, () => null);
  const dots = button("概念 · 电势").locator(".contributor-dots > span");
  await dots.first().waitFor();
  const books = frame.getByRole("region", { name: "馆藏书籍" });
  const shown = await books.locator("li").count();
  assert.ok(shown > 3 && shown <= input.books.length);
  assert.equal(await books.locator(".volume-icon").count(), shown);
  assert.equal(await books.getByText(/xavier|2 页/).count(), 0);
  const bottom = await books.locator("li").last().boundingBox();
  const more = await button("更多书籍").boundingBox();
  assert.ok(more.y >= bottom.y + bottom.height - 1 && more.width >= bottom.width - 2);
  assert.equal(await frame.getByText(/暂无提交回执|概念 · \d+ 缺口/).count(), 0);
  const explore = button("探索");
  const bg = await explore.evaluate((el) => getComputedStyle(el).backgroundColor);
  assert.equal(
    bg,
    await frame.locator("body").evaluate((el) => getComputedStyle(el).backgroundColor),
  );
  assert.equal(await explore.locator("kbd").count(), 0);
  assert.equal(await explore.getAttribute("aria-keyshortcuts"), "M");
  for (const dark of [false, true]) {
    if (dark) {
      await send({ method: "ui/notifications/host-context-changed", params: { theme: "dark" } });
      await frame.locator("html.dark").waitFor();
    }
    const expected = themeMembers.map((item) => item[dark ? 4 : 3]);
    const observed = await dots.evaluateAll((nodes) =>
      nodes.map((node) => getComputedStyle(node).backgroundColor),
    );
    const rgb = (hex) =>
      "rgb(" +
      hex
        .slice(1)
        .match(/../g)
        .map((v) => parseInt(v, 16))
        .join(", ") +
      ")";
    assert.deepEqual(observed, expected.map(rgb));
    for (let i = 0; i < expected.length; i++) {
      const author = themeMembers[i][0];
      assert.equal(
        await button(author)
          .locator("span")
          .first()
          .evaluate((el) => getComputedStyle(el).backgroundColor),
        observed[i],
      );
      assert.equal(
        await frame
          .locator('button[aria-label^="2026-12-' + (11 + i) + '"]')
          .evaluate((el) => getComputedStyle(el).backgroundColor),
        observed[i],
      );
    }
    const cover = await frame.locator("[data-bounty] svg pattern rect").getAttribute("fill");
    assert.ok(cover.includes(expected[2]));
  }
  assert.equal(calls.length, 0);
});

test("Menus preserve keyboard scope, resolve a PDF citation, keep ambiguous sources inert, and only attach context on request", async (t) => {
  const sheet = await samplePdf();
  const item = note(potential);
  const reference = "《教材第1册》§1, p.2";
  const ambiguous = "《讲义》§2, p.1";
  item.polished.citations = [reference, ambiguous];
  item.polished.tags = ["势函数", "边界", "静电场", "电动力学"];
  const { page, frame, button, calls, ui } = await workspace(
    t,
    {
      ...data,
      books: [...data.books, ...["a", "b"].map((id) => ({ ...data.books[0], id, title: "讲义" }))],
    },
    (name, args) => {
      if (name === "dashboard") return args.view === "pdf" ? pdfPayload(2, args.page) : item;
      if (name === "app_pdf_page") return { page: args.page, pdf_base64: sheet };
    },
    { host: { name: "Codex", capabilities: { updateModelContext: { text: {} } } } },
  );
  await button("概念 · 电势").click();
  const info = button("笔记详情与操作");
  await info.click();
  const menu = frame.locator("[data-note-menu]");
  await menu.getByText("#电动力学").waitFor();
  assert.equal(await menu.getByRole("button", { name: /查看教材/ }).count(), 1);
  await menu.getByText(ambiguous).waitFor();
  await page.keyboard.press("m");
  await page.keyboard.press("/");
  assert.equal(await frame.locator(".world-root").count(), 0);
  assert.equal(
    await frame.getByLabel("查找图谱节点").evaluate((el) => el === document.activeElement),
    false,
  );
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "detached" });
  await info.waitFor();
  assert.equal(ui.filter((c) => c.method === "ui/update-model-context").length, 0);
  await info.click();
  await button("加入 Agent 上下文").click();
  await frame.getByText(/已将「电势」加入/).waitFor();
  const context = ui.filter((c) => c.method === "ui/update-model-context");
  assert.equal(context.length, 1);
  assert.match(context[0].params.content[0].text, /wiki\/potential.md/);
  await button("查看教材 " + reference).click();
  await pdfAt(frame, 2).waitFor();
  assert.deepEqual(calls.filter((c) => c.name === "dashboard").at(-1).arguments, {
    view: "pdf",
    book_slug: "book-0",
    page: 2,
    update_focus: false,
  });
  await button("返回").click();
  await info.click();
  await menu.getByRole("button", { name: "边界条件" }).click();
  await frame.getByLabel("悬赏问题描述").waitFor();
  await button("将缺口加入 Agent 上下文").click();
  await frame.getByText(/已将「boundary」加入/).waitFor();
  assert.equal(ui.filter((c) => c.method === "ui/update-model-context").length, 2);
  assert.ok(calls.every((c) => ["dashboard", "app_pdf_page"].includes(c.name)));
});

test("A note menu stays inside the native bounty dialog and Escape closes one layer at a time", async (t) => {
  const { page, frame, button, calls } = await workspace(
    t,
    tickets(),
    (name, args) => {
      if (name === "dashboard") return note(potential);
      if (name === "app_bounty" && args.action === "status") return { bounty: sharedBounty };
    },
    {
      viewport: { width: 390, height: 665 },
      host: { name: "Codex", capabilities: { updateModelContext: { text: {} } } },
    },
  );
  await frame.locator('[data-bounty="Q-012"]').click();
  const dialog = frame.locator("dialog.bounty-dialog");
  await dialog.getByRole("button", { name: "电势", exact: true }).click();
  await button("笔记详情与操作").click();
  const menu = dialog.locator("[data-note-menu]");
  await menu.getByText(potential.path).waitFor();
  const bounds = await menu.boundingBox();
  assert.ok(
    bounds.x >= 0 &&
      bounds.x + bounds.width <= 390 &&
      bounds.y >= 0 &&
      bounds.y + bounds.height <= 665,
  );
  await page.keyboard.press("Escape");
  await menu.waitFor({ state: "detached" });
  await button("笔记详情与操作").waitFor();
  await page.keyboard.press("Escape");
  await button("一起接榜").waitFor();
  await page.keyboard.press("Escape");
  await dialog.waitFor({ state: "detached" });
  assert.ok(calls.every((c) => c.name === "dashboard" || c.arguments.action === "status"));
});

test("Fast jumps keep only two PDF requests in flight and skip queued intermediate pages", async (t) => {
  const bytes = await samplePdf();
  const starts = [];
  let pending = 0,
    peak = 0,
    unlock;
  const hold = new Promise((resolve) => {
    unlock = resolve;
  });
  const { frame, page } = await workspace(t, pdfPayload(4000), async (name, args) => {
    if (name !== "app_pdf_page") return;
    pending++;
    peak = Math.max(peak, pending);
    starts.push(args.page);
    if (starts.length <= 2) await hold;
    pending--;
    return { page: args.page, pdf_base64: bytes };
  });
  const input = frame.getByLabel("页码", { exact: true });
  const jump = async (n) => {
    await input.fill(String(n));
    await input.press("Enter");
    await frame.locator('[data-pdf-page="' + n + '"][aria-current="page"]').waitFor();
  };
  await frame.locator(".pdf-viewport").waitFor();
  await jump(111);
  await page.waitForTimeout(150);
  await jump(250);
  await jump(490);
  await jump(500);
  await jump(3150);
  assert.equal(starts.length, 2);
  unlock();
  await pdfAt(frame, 3150).waitFor();
  assert.equal(peak, 2);
  assert.ok(starts.slice(2).every((n) => Math.abs(n - 3150) <= 2));
  assert.ok((await frame.locator("canvas").count()) <= 4);
});

test("An original-only note and a single Wiki work without phantom tabs, controls or background reads", async (t) => {
  const raw = { ...sources[0], markdown: "# 演算原文\n\n$F = ma$" };
  const { frame, button, notify, calls } = await workspace(
    t,
    { mode: "note", members, raw_notes: [raw], related: [] },
    () => null,
  );
  await frame.locator(".note-body math").waitFor();
  assert.equal(await frame.getByRole("tab").count(), 0);
  assert.equal(await frame.getByLabel("选择原始笔记").count(), 0);
  assert.ok(await button("下载原稿").isEnabled());
  await button("笔记详情与操作").click();
  await frame.getByText(raw.path, { exact: true }).waitFor();
  assert.equal(await button("加入 Agent 上下文").count(), 0);
  const target = note(gauss);
  target.raw_sources = [];
  target.polished.markdown = "# 高斯定律\n\n只有简洁正文。";
  await notify(target);
  await frame.getByText("只有简洁正文。").waitFor();
  assert.equal(await frame.getByRole("tab").count(), 0);
  assert.equal(await frame.getByLabel("跳转到章节").count(), 0);
  assert.equal(await button("并排对照").count(), 0);
  assert.equal(await frame.locator("[data-note-menu]").count(), 0);
  assert.deepEqual(calls, []);
});

test("An admin invites privately and cancels only this link, ordinary members see no invite", async (t) => {
  const url = "https://colib.example.invalid/join#clj_new_user_" + "a".repeat(48);
  const { frame, button, calls, ui, notify } = await workspace(
    t,
    { ...data, can_invite: true },
    (name, args) => {
      if (name === "app_invite" && args.action === "list")
        return { content: [], _meta: { members: [], viewer_id: "conway", latest: "0.6.0" } };
      if (name === "app_invite")
        return args.action === "issue"
          ? { content: [], _meta: { invitation_url: url, cancel_id: "receipt" } }
          : { cancelled: true };
    },
    {
      viewport: { width: 338, height: 710 },
      host: {
        scriptOnly: true,
        name: "Codex",
        capabilities: { message: {}, updateModelContext: { text: {} } },
      },
    },
  );
  await button("成员管理").click();
  await button("邀请成员").click();
  const input = frame.getByLabel("新成员 ID");
  await input.fill("Alice 33");
  await button("生成邀请链接").click();
  await frame.getByRole("alert").waitFor();
  assert.ok(calls.every((c) => c.arguments.action === "list"));
  await input.fill("new_user");
  await input.press("Enter");
  const link = frame.getByLabel("私人邀请链接");
  await link.waitFor();
  assert.equal(await link.inputValue(), url);
  await link.evaluate(() => {
    Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true });
  });
  await button("复制链接").click();
  await frame.getByText("链接已选中，请用系统快捷键复制。").waitFor();
  assert.ok(await link.evaluate((el) => el.selectionEnd - el.selectionStart === el.value.length));
  assert.ok(await frame.getByRole("dialog").evaluate((el) => el.scrollWidth <= el.clientWidth));
  await button("取消邀请").click();
  await frame.getByText("已取消邀请。").waitFor();
  assert.deepEqual(
    calls.filter((c) => c.arguments.action !== "list").map((c) => c.arguments),
    [
      { action: "issue", member_id: "new_user" },
      { action: "cancel", member_id: "new_user", cancel_id: "receipt" },
    ],
  );
  assert.ok(!JSON.stringify(ui).includes(url));
  await button("关闭成员管理").click();
  await notify({ ...data, can_invite: false });
  await button("成员管理").waitFor({ state: "detached" });
});

const initialClock = { epoch: "test", day: data.today, board: 1, graph: 1, bounties: 1, books: 1 };
const liveBoard = { ...tickets(), revision: initialClock };
function liveHost(start = liveBoard) {
  let board = structuredClone(start);
  let notices = [];
  let count = 0;
  return {
    get data() {
      return board;
    },
    update(patch) {
      const revision = { ...board.revision, board: board.revision.board + 1 };
      for (const field of ["graph", "bounties", "books"]) if (patch[field]) revision[field]++;
      board = { ...board, ...patch, revision };
    },
    notices(items) {
      notices = items;
    },
    action(name, args) {
      if (!["app_sync", "app_seen"].includes(name)) return;
      if (name === "app_seen") {
        notices = notices.map((n) =>
          n.id === args.id || (args.through && n.id < args.id) ? { ...n, seen: true } : n,
        );
      }
      const unread = notices.filter((n) => !n.seen).length;
      const cursor = notices.length + "-" + unread;
      const inbox = { cursor, unread, ...(cursor === args.inbox_cursor ? {} : { items: notices }) };
      if (name === "app_seen") return inbox;
      const since = args.since;
      const full = args.force || since?.epoch !== board.revision.epoch;
      const changed = full || since?.board !== board.revision.board;
      const { mode, revision, graph, bounties, books, ...main } = board;
      const patch = changed ? { ...main } : undefined;
      if (changed) {
        for (const field of ["graph", "bounties", "books"]) {
          if (full || since?.[field] !== revision[field]) patch[field] = board[field];
        }
      }
      count++;
      return { revision, viewer_id: board.viewer_id, inbox, patch };
    },
    get polls() {
      return count;
    },
  };
}

test("Local Markdown import previews formulas without uploading and opens versioned details on demand", async (t) => {
  const live = liveHost();
  let ticket;
  let body;
  const { frame, button, calls, page, wake } = await workspace(t, live.data, (name, args) => {
    if (name === "app_open_bounty") {
      body = args.markdown_body;
      ticket = {
        ...sharedBounty,
        id: "Q-013",
        title: args.title,
        body_sha: "one",
        body_revision: 1,
        author_id: "conway",
        claimants: [],
        status: "open",
      };
      live.update({ bounties: [ticket] });
      return { bounty_id: ticket.id, dashboard: live.data };
    }
    if (name === "app_bounty" && args.action === "detail")
      return { bounty: { ...ticket, markdown_body: body } };
    if (name === "app_bounty" && args.action === "edit") {
      body = args.markdown_body;
      ticket = { ...ticket, body_sha: "two", body_revision: 2 };
      live.update({ bounties: [ticket] });
      return { bounty: ticket };
    }
    if (name === "dashboard") return note(potential);
    return live.action(name, args);
  });
  await button("更多悬赏").click();
  assert.equal(await button("添加题面").count(), 0);
  assert.equal(await frame.getByLabel("Markdown 题面").isVisible(), true);
  const input = frame.getByLabel("选择 Markdown 文件");
  const select = (buffer) =>
    input.setInputFiles({ name: "prompt.md", mimeType: "text/markdown", buffer });
  await select(Buffer.alloc(65537));
  await frame.getByText(/请选择不超过/).waitFor();
  await select(Buffer.from([255, 254, 0]));
  await frame.getByText(/确认文件采用 UTF-8/).waitFor();
  const description =
    "## 条件\n$E=0$ 与 [[potential|电势]]\n\n|列|值|\n|---|---|\n|场|零|\n\n![私图](https://blocked.invalid/test)\n<script>throw 1</script>";
  await select(Buffer.from("\ufeff---\r\nprivate: 1\r\n---\r\n# 电场的问题\r\n\r\n" + description));
  const field = frame.getByLabel("Markdown 题面");
  await field.waitFor();
  assert.equal(await frame.getByLabel("悬赏问题描述").inputValue(), "电场的问题");
  assert.equal(await field.inputValue(), description);
  await button("预览题面").click();
  const preview = frame.getByLabel("题面预览");
  await preview.locator("math").waitFor();
  assert.equal(await preview.locator("table").count(), 1);
  assert.equal(await preview.locator("img,script").count(), 0);
  assert.ok(calls.every((c) => c.name === "app_sync"));
  await button("发布悬赏").click();
  const tile = frame.locator('[data-bounty="Q-013"]');
  await tile.waitFor();
  assert.equal(body, description);
  assert.equal(calls.filter((c) => c.name === "app_bounty").length, 0);
  await tile.click();
  const bodyView = frame.getByLabel("悬赏题面");
  await bodyView.locator("math").waitFor();
  await bodyView.getByRole("button", { name: "电势" }).click();
  await frame.getByRole("dialog").getByText("电势", { exact: true }).first().waitFor();
  await page.keyboard.press("Escape");
  const existingBody = frame.getByLabel("修改已有题面");
  await button("编辑题面").click();
  await existingBody.fill("**修改后的条件**");
  await page.keyboard.press("Escape");
  assert.equal(await existingBody.inputValue(), "**修改后的条件**");
  await button("保存题面").click();
  await bodyView.getByText("修改后的条件").waitFor();
  await bodyView.getByText("题面第 2 版").waitFor();
  assert.equal(calls.find((c) => c.arguments.action === "edit").arguments.body_sha, "one");
  assert.equal(calls.filter((c) => c.arguments.action === "detail").length, 1);
  await button("编辑题面").click();
  await existingBody.fill("保留本机修改");
  body = "同伴在另一台设备上保存的版本";
  ticket = { ...ticket, body_sha: "three", body_revision: 3 };
  live.update({ bounties: [ticket] });
  await wake();
  await frame.getByText(/草稿仍保留/).waitFor();
  assert.equal(await existingBody.inputValue(), "保留本机修改");
  assert.ok(await button("保存题面").isDisabled());
  await button("取消编辑").click();
  await button("放弃修改").click();
  await bodyView.getByText(body).waitFor();
});

test("Old client notice stays compact, opens on demand and can be dismissed for this release", async (t) => {
  const live = liveHost();
  const { button, frame, wake } = await workspace(t, live.data, (name, args) => ({
    ...live.action(name, args),
    client_update: { version: "0.6.8", url: "https://files.test/join" },
  }));
  await wake();
  const update = button("查看更新 v0.6.8");
  await update.waitFor();
  assert.equal(await button("打开下载页").count(), 0);
  await update.click();
  await frame.getByText(/每 4 小时/).waitFor();
  await button("稍后").click();
  await wake();
  await update.waitFor({ state: "detached" });
});

test("A new vault epoch drops old documents and search state even when counters repeat", async (t) => {
  const before = liveHost();
  const after = liveHost({
    ...liveBoard,
    graph: { nodes: [], edges: [] },
    books: [],
    bounties: [],
    latest_receipt: null,
    heatmap: [],
    activities: [],
    revision: { ...initialClock, epoch: "fresh" },
  });
  let active = before;
  const { frame, button, wake } = await workspace(t, before.data, (name, args) =>
    name === "dashboard" ? note(potential) : active.action(name, args),
  );
  await button("概念 · 电势").click();
  await frame.locator(".note-body").first().waitFor();
  await frame.getByLabel("查找图谱节点").fill("电");
  active = after;
  await wake();
  await frame.getByText("还没有 Wiki 页面").waitFor();
  assert.equal(await frame.locator(".note-body, [data-node-id], #graph-results").count(), 0);
  await frame.getByText("暂无馆藏书籍").waitFor();
  await frame.getByText("暂无悬赏", { exact: false }).waitFor();
});

test("Live tab updates the library and events without dropping graph search, drafts or hidden-tab throttling", async (t) => {
  const live = liveHost();
  const { frame, button, calls, wake, embedded, show } = await workspace(
    t,
    live.data,
    live.action,
    {
      host: { name: "Codex", webmcp: true, context: { displayMode: "fullscreen" } },
      viewport: { width: 342, height: 680 },
    },
  );
  await button("我的通知").waitFor();
  await button("缺口 · 边界条件").click();
  const draft = frame.getByLabel("悬赏问题描述");
  await draft.fill("这是还没写完的题目");
  await frame.getByLabel("查找图谱节点").fill("高斯");
  live.update({ books: [{ ...data.books[0], title: "即时馆藏" }] });
  await wake();
  await frame.getByText("即时馆藏", { exact: true }).first().waitFor();
  assert.equal(await draft.inputValue(), "这是还没写完的题目");
  assert.equal(await frame.getByLabel("查找图谱节点").inputValue(), "高斯");
  assert.equal((await show({ view: "library" })).isError, true);
  assert.ok(calls.every((c) => c.name === "app_sync"));
  assert.equal(await frame.locator("body").evaluate((el) => el.scrollWidth), 342);
  await embedded.evaluate(() =>
    Object.defineProperty(document, "hidden", { configurable: true, value: true }),
  );
  const polls = live.polls;
  await wake();
  await embedded.evaluate(() => window.dispatchEvent(new Event("focus")));
  assert.equal(live.polls, polls);
  await embedded.evaluate(() => {
    delete document.hidden;
  });
  await wake();
  await button("刷新看板").click();
  await button("刷新看板").waitFor();
  assert.ok(calls.some((c) => c.arguments.force && c.arguments.since.books === 2));
});

test("Live reader retains the paragraph until a changed Wiki is explicitly accepted", async (t) => {
  const live = liveHost();
  let reads = 0,
    version = 1;
  const { frame, button, wake } = await workspace(t, live.data, (name, args) => {
    if (name !== "dashboard") return live.action(name, args);
    reads++;
    const page = note(potential);
    page.polished.markdown += "\n\n版本 " + version + "\n\n" + "一段补充推导。\n\n".repeat(65);
    return page;
  });
  await button("概念 · 电势").click();
  await frame.getByText("版本 1", { exact: true }).waitFor();
  const body = frame.locator(".reading-body").first();
  await body.evaluate((el) => {
    el.scrollTop = 440;
  });
  live.update({ books: [] });
  await wake();
  await button("刷新看板").click();
  await button("刷新看板").waitFor();
  assert.equal(reads, 1, "a catalogue update never fetches a note");
  version++;
  live.update({ graph: data.graph });
  await wake();
  await button("查看新版").waitFor();
  assert.equal(reads, 2);
  assert.equal(await frame.getByText("版本 2", { exact: true }).count(), 0);
  assert.equal(await body.evaluate((el) => el.scrollTop), 440);
  await button("查看新版").click();
  await frame.getByText("版本 2", { exact: true }).waitFor();
  assert.equal(await body.evaluate((el) => el.scrollTop), 440);
});

test("WebMCP opens the requested original, catalogue, pixel map and ticket in one live tab without writes", async (t) => {
  const live = liveHost();
  const { frame, show, calls } = await workspace(
    t,
    live.data,
    (name, args) => {
      if (name === "app_raw_note") return { ...sources[1], markdown: "# 指定的原稿" };
      if (name === "dashboard") {
        if (args.view === "note")
          return { ...note(potential), preferred_raw: args.target, revision: initialClock };
        return {
          ...live.data,
          mode: args.view,
          search_query: args.query,
          focus_bounty_id: args.bounty_id,
        };
      }
      if (name === "explore") return { ...live.data, mode: "explore", focus_slug: args.focus_slug };
      return live.action(name, args);
    },
    { host: { name: "Codex", webmcp: true } },
  );
  assert.equal((await show({ view: "raw", target: sources[1].path })).isError, false);
  await frame.getByText("指定的原稿").first().waitFor();
  assert.equal(calls.find((c) => c.name === "app_raw_note").arguments.path, sources[1].path);
  assert.equal(calls.find((c) => c.name === "dashboard").arguments.update_focus, false);
  assert.equal((await show({ view: "library", query: "第1册" })).isError, false);
  await frame.getByRole("heading", { name: "图书馆" }).waitFor();
  assert.equal(await frame.getByPlaceholder("查找书名、编号或上传者").inputValue(), "第1册");
  assert.equal((await show({ view: "pixel", focus_slug: gauss.slug })).isError, false);
  await frame.locator("canvas").first().waitFor({ state: "visible" });
  assert.equal((await show({ view: "bounties", bounty_id: sharedBounty.id })).isError, false);
  await frame.getByRole("dialog", { name: "悬赏详情 Q-012" }).waitFor();
  assert.equal((await show({ view: "overview" })).isError, true);
  assert.equal((await show({ view: "commit" })).isError, true);
  assert.ok(
    calls.every((c) => ["app_sync", "app_raw_note", "dashboard", "explore"].includes(c.name)),
  );
});

const assessment = {
  id: "review-id-1",
  verdict: "pass",
  feedback: "已核对边界与积分方向。",
  reviewer_id: "conway",
  solution_slug: "potential",
  solution_sha: "abc123",
  reviewed_at: "2026-12-16T00:02:00Z",
  stale: false,
};
const reviewedTicket = {
  ...sharedBounty,
  claimants: ["conway", "xavier"],
  status: "reviewed",
  assessment,
};
const archivedTicket = {
  ...reviewedTicket,
  status: "solved",
  solved_by: "conway",
  solved_at: "2026-12-16T01:00:00Z",
  resolution: assessment.feedback,
  solution_slug: "potential",
};
test("Agent reviews are advisory even when a saved solution passes, and a changed version invalidates the review", async (t) => {
  const live = liveHost({
    ...liveBoard,
    bounties: [{ ...sharedBounty, claimants: ["conway", "xavier"] }],
  });
  const { frame, button, calls, wake } = await workspace(t, live.data, live.action, {
    reducedMotion: "no-preference",
  });
  await frame.locator('[data-bounty="Q-012"]').click();
  await button("请 Agent 评阅").waitFor();
  assert.equal(await button("归档悬赏").count(), 0);
  live.update({ bounties: [reviewedTicket] });
  await wake();
  await frame.getByText("评阅通过", { exact: true }).waitFor();
  await button("提交方案").waitFor();
  assert.equal(await button("归档悬赏").count(), 0);
  assert.equal(await frame.locator(".bounty-burst").count(), 0);
  live.update({
    bounties: [
      { ...reviewedTicket, status: "claimed", assessment: { ...assessment, stale: true } },
    ],
  });
  await wake();
  await frame.getByText(/请重新评阅/).waitFor();
  assert.equal(await button("确认归档").count(), 0);
  assert.ok(calls.every((c) => c.name === "app_sync"));
});

test("More notices retries offline, preserves unread status and opens an older acceptance only on click", async (t) => {
  const live = liveHost({ ...liveBoard, viewer_id: "xavier" });
  const notice = {
    id: 7,
    actor_id: "yukawa",
    kind: "accept",
    title: sharedBounty.title,
    target: sharedBounty.id,
    seen: true,
    created_at: archivedTicket.solved_at,
  };
  live.notices(Array.from({ length: 40 }, (_, i) => ({
    ...notice, id: 47 - i, kind: "wiki", title: "新笔记 " + i,
  })));
  let pages = 0;
  const { button, calls, frame } = await workspace(t, live.data, (name, args) => {
    if (name === "notifications") {
      pages++;
      return pages === 1
        ? error("offline")
        : { cursor: "40-0", unread: 0, items: [notice] };
    }
    if (name === "app_bounty") return { bounty: sharedBounty, celebrate: true };
    const reply = live.action(name, args);
    if (reply?.inbox.items) reply.inbox.next = "1-8";
    return reply;
  }, { reducedMotion: "no-preference" });
  await button("我的通知").click();
  await button("查看更多通知").click();
  await button("加载失败，点击重试").click();
  await frame.getByText("新笔记 0", { exact: true }).waitFor({ state: "attached" });
  assert.equal(await button("查看更多通知").count(), 0);
  assert.deepEqual(calls.find((c) => c.name === "notifications").arguments,
    { after: "1-8", unread_only: false });
  assert.ok(!calls.some((c) => ["app_seen", "app_bounty"].includes(c.name)));
  await frame.getByText(/采纳了你的方案/).click();
  await frame.locator(".bounty-burst > *").first().waitFor({ state: "attached" });
  assert.equal(calls.find((c) => c.name === "app_bounty").arguments.notice_id, 7);
  assert.ok(!calls.some((c) => c.name === "app_seen"));
});

test("A remote archive stays quiet, marks no notices until read, and an inbox link opens the correct ticket", async (t) => {
  const live = liveHost({ ...liveBoard, viewer_id: "yukawa", bounties: [reviewedTicket] });
  const { frame, button, wake, calls } = await workspace(t, live.data, live.action, {
    reducedMotion: "no-preference",
  });
  await frame.locator('[data-bounty="Q-012"]').click();
  await frame.getByText("评阅通过", { exact: true }).waitFor();
  assert.equal(await button("归档悬赏").count(), 0);
  live.notices([
    {
      id: 3,
      actor_id: "conway",
      kind: "archive",
      title: sharedBounty.title,
      target: sharedBounty.id,
      seen: false,
      created_at: archivedTicket.solved_at,
    },
  ]);
  live.update({ bounties: [archivedTicket] });
  await wake();
  await frame.getByText("conway 已归档").waitFor();
  assert.equal(await frame.locator(".bounty-burst").count(), 0);
  await button("关闭悬赏详情").click();
  await button("我的通知，1 条未读").click();
  assert.ok(calls.every((c) => c.name === "app_sync"));
  await frame.getByText(/归档了你的悬赏/).click();
  await frame.getByRole("dialog", { name: "悬赏详情 Q-012" }).waitFor();
  assert.deepEqual(calls.find((c) => c.name === "app_seen").arguments, { id: 3, through: false });
  await button("关闭悬赏详情").click();
  await button("我的通知").waitFor();
});

test("Manual PDF queue uses direct multipart, keeps existing books, retries just the renamed row and can request a separate page", async (t) => {
  const live = liveHost({ ...liveBoard, mode: "library", books: [] });
  const uploads = [];
  let next = 0;
  const { frame, button, calls, ui } = await workspace(
    t,
    live.data,
    (name, args) => {
      if (name === "app_upload")
        return {
          content: [],
          structuredContent: { max_bytes: 1024 * 1024 },
          _meta: {
            upload_base: "https://files.test",
            upload_grant: (++next).toString().padStart(64, "0"),
          },
        };
      return live.action(name, args);
    },
    {
      host: {
        capabilities: { openLinks: {} },
        upload: async (route) => {
          const req = route.request();
          const headers = {
            "access-control-allow-origin": "*",
            "access-control-allow-headers": "*",
            "access-control-allow-methods": "POST,OPTIONS",
          };
          if (req.method() === "OPTIONS") return route.fulfill({ status: 204, headers });
          uploads.push({ headers: req.headers(), data: req.postDataBuffer().toString() });
          if (uploads.length === 1)
            return route.fulfill({ headers, status: 409, json: { error: "duplicate_book" } });
          live.update({ books: [{ ...data.books[0], title: "入馆讲义" }] });
          return route.fulfill({
            headers,
            status: 201,
            json: { status: "cataloged", page_count: 7 },
          });
        },
      },
      viewport: { width: 334, height: 730 },
    },
  );
  await button("上传 PDF").click();
  const dialog = frame.getByRole("dialog", { name: "上传 PDF" });
  await dialog.getByText(/选择文件或拖到这里/).evaluate((node) => {
    const files = new DataTransfer();
    files.items.add(new File(["%PDF-1.4\ntest-binary"], "A.pdf", { type: "application/pdf" }));
    files.items.add(new File(["%PDF-1.4\nsecond"], "讲义.pdf", { type: "application/pdf" }));
    files.items.add(new File(["no"], "private.txt", { type: "text/plain" }));
    node.dispatchEvent(new DragEvent("drop", { bubbles: true, dataTransfer: files }));
  });
  await dialog.getByText(/已跳过空文件/).waitFor();
  assert.equal(await frame.getByLabel("类别 讲义.pdf").inputValue(), "lecture");
  assert.equal(uploads.length, 0);
  assert.equal(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth), true);
  await button("确认上传 2 份").click();
  await dialog.getByText(/馆藏中已有同名资料/).waitFor();
  await dialog.getByText("已入馆 · 7 页").waitFor();
  await frame.getByLabel("书名 A.pdf").fill("A（第二版）");
  await frame.getByLabel("类别 A.pdf").selectOption("paper");
  await button("确认上传 1 份").click();
  await dialog.getByText(/已全部入馆/).waitFor();
  await button("完成").click();
  await frame.getByText("入馆讲义", { exact: true }).first().waitFor();
  assert.equal(uploads.length, 3);
  assert.equal(new Set(uploads.map((u) => u.headers["x-colib-grant"])).size, 3);
  assert.ok(
    uploads.every(
      (u) =>
        u.headers["content-type"].startsWith("multipart/form-data") && !u.headers.authorization,
    ),
  );
  assert.match(uploads[2].data, /A（第二版）/);
  assert.match(uploads[2].data, /paper/);
  assert.doesNotMatch(JSON.stringify(calls), /test-binary|private.txt|A.pdf/);
  await button("上传 PDF").click();
  await button("在独立页面上传").click();
  await button("关闭上传").click();
  assert.ok(calls.some((c) => c.name === "app_upload" && c.arguments.page === true));
  assert.match(
    ui.find((c) => c.method === "ui/open-link").params.url,
    /^https:\/\/files\.test\/upload#[a-f0-9]{64}$/,
  );
});

test("Independent PDF page consumes its fragment once, strips history and never needs MCP or cookies", async (t) => {
  const page = await browser.newPage();
  t.after(() => page.close());
  page.setDefaultTimeout(5000);
  const url = "https://files.test/study/upload";
  const requests = [];
  await page.route("**/*", (route) => {
    const req = route.request();
    if (req.url() === url)
      return route.fulfill({
        contentType: "text/html",
        body: panel,
        headers: {
          "Content-Security-Policy":
            "default-src 'none'; connect-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'",
        },
      });
    requests.push([req.url(), req.headers()["x-colib-grant"], req.headers()["cookie"]]);
    if (req.url().endsWith("/api/upload/grant"))
      return route.fulfill({
        json: { member: "xavier", max_bytes: 12000000, grants: ["b".repeat(64)] },
      });
    return route.fulfill({ status: 201, json: { status: "cataloged", page_count: 4 } });
  });
  await page.goto(url + "#" + "a".repeat(64));
  await page.getByText(/@xavier/).waitFor();
  assert.equal(page.url(), url);
  await page.getByLabel("选择 PDF 文件").setInputFiles({
    name: "test.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.from("%PDF-1.4\n"),
  });
  await page.getByText("确认上传 1 份").click();
  await page.getByText("已入馆 · 4 页").waitFor();
  assert.deepEqual(requests, [
    ["https://files.test/study/api/upload/grant", "a".repeat(64), undefined],
    ["https://files.test/study/api/upload/pdf", "b".repeat(64), undefined],
  ]);
  await page.reload();
  await page.getByText(/缺少一次性上传授权/).waitFor();
  assert.equal(requests.length, 2);
});

function denseFixture(count) {
  const model = mapFixture(count);
  const { nodes, edges } = model.graph;
  for (let i = 0; i < count - 3; ++i) {
    edges.push({
      source: nodes[i].id,
      target: nodes[(i + Math.min(64, count - 9)) % nodes.length].id,
      kind: "wikilink",
    });
  }
  assert.equal(edges.length, 2 * count - 5);
  return model;
}

// Keep real time measurements opt-in. CI asserts visibility and navigation,
// without assuming a monitor refresh rate or a particular GPU.
if (process.env.COLIB_MEASURE_UI === "1") {
  for (const count of [40, 1040]) {
    test("Map timing for " + count + " nodes", async (t) => {
      const results = [];
      const live = liveHost({ ...liveBoard, graph: denseFixture(count).graph });
      for (let run = 0; run < 3; ++run) {
        const { page, frame, button } = await workspace(t, live.data, live.action);
        const graph = frame.locator(".graph-canvas");
        await graph.locator("[data-node-id]").first().waitFor();
        const first = await graph.evaluate(() => performance.now());
        const visible = await graph.locator("[data-node-id]").count();
        const canvas = frame.locator("[data-world-canvas]");
        const start = performance.now();
        await button("探索").click();
        await canvas.waitFor();
        await frame.locator("[data-world-id]").first().waitFor();
        const opened = performance.now() - start;
        await page.mouse.move(512, 690);
        await page.mouse.down();
        const before = await canvas.evaluate((el) => {
          const frames = (window.panFrames = []);
          const tick = (t) => {
            frames.push(t);
            window.panAnimation = requestAnimationFrame(tick);
          };
          window.panAnimation = requestAnimationFrame(tick);
          return el.getBoundingClientRect().top;
        });
        await page.mouse.move(512, 165, { steps: 75 });
        await page.mouse.up();
        const stats = await canvas.evaluate((el) => {
          cancelAnimationFrame(window.panAnimation);
          const stamps = window.panFrames;
          const diffs = stamps
            .slice(1)
            .map((v, i) => v - stamps[i])
            .sort((a, b) => a - b);
          return {
            top: el.getBoundingClientRect().top,
            frames: stamps.length,
            fps: (1000 * (stamps.length - 1)) / (stamps.at(-1) - stamps[0]),
            p95: diffs[Math.floor(diffs.length * 0.95)],
          };
        });
        assert.ok(stats.frames >= 10 && Math.abs(stats.top - before) > 5);
        results.push({ first, opened, visible, fps: stats.fps, frame_p95: stats.p95 });
        await page.close();
      }
      const medians = Object.fromEntries(
        Object.keys(results[0]).map((k) => [
          k,
          Number(
            results
              .map((r) => r[k])
              .sort((a, b) => a - b)[1]
              .toFixed(2),
          ),
        ]),
      );
      t.diagnostic(JSON.stringify({ nodes: count, ...medians }));
    });
  }
}

test("At 1040 nodes and 2075 edges, insertions preserve the visible graph row and a zoomed map anchor", async (t) => {
  const model = denseFixture(1040);
  const live = liveHost({ ...liveBoard, graph: model.graph });
  const { frame, embedded, wake } = await workspace(t, live.data, live.action);
  const viewport = frame.locator(".graph-canvas");
  await viewport.evaluate((el) => {
    el.scrollTop = 520 * 44;
  });
  const point = viewport.locator('[data-node-id="concept:wiki-523"]');
  const distance = async () =>
    point.evaluate(
      (el) =>
        el.getBoundingClientRect().top - el.closest(".graph-canvas").getBoundingClientRect().top,
    );
  const y = await distance();
  const insert = async (id, title) => {
    const graph = live.data.graph;
    live.update({
      graph: {
        ...graph,
        nodes: [{ ...node(id, title), created_at: "2026-12-16" }, ...graph.nodes],
      },
    });
    await wake();
  };
  await insert("new-1", "刚提交的笔记");
  await viewport.locator('[data-node-id="concept:wiki-523"][data-row="524"]').waitFor();
  assert.ok(Math.abs(y - (await distance())) <= 1);
  assert.ok((await viewport.locator("[data-node-id]").count()) <= 40);
  await point.press("m");
  const map = frame.getByRole("dialog");
  const canvas = map.locator("[data-world-canvas]");
  await canvas.press("/");
  const search = map.getByLabel("搜索地标");
  await search.fill("wiki-523");
  await search.press("Enter");
  const chosen = map.locator('[data-world-id="concept:wiki-523"][aria-pressed="true"]');
  await chosen.waitFor();
  const ratio = map.locator(".world-ratio");
  const before = await ratio.innerText();
  await canvas.press("+");
  await ratio.filter({ hasNotText: before }).waitFor();
  const zoom = await ratio.innerText();
  const top = await chosen.evaluate((el) => el.getBoundingClientRect().top);
  await insert("new-2", "刚提交的第二份笔记");
  await embedded.waitForFunction(
    () => document.querySelector('[data-node-id="concept:wiki-523"]')?.dataset.row === "525",
  );
  assert.equal(await ratio.innerText(), zoom);
  assert.ok(Math.abs(top - (await chosen.evaluate((el) => el.getBoundingClientRect().top))) <= 2);
  assert.ok((await map.locator("[data-world-id]").count()) < 35);
  await canvas.press("m");
  await map.waitFor({ state: "detached" });
  await point.waitFor();
  assert.equal(await point.getAttribute("aria-pressed"), "true");
});

test("A host changing between the Codex tab and a narrow panel preserves the selected PDF files", async (t) => {
  const live = liveHost();
  const { frame, button, send, page, notify } = await workspace(t, live.data, live.action, {
    host: { context: { displayMode: "fullscreen" } },
  });
  await button("上传 PDF").click();
  await frame.getByLabel("选择 PDF 文件").setInputFiles({
    name: "x.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.from("%PDF-1.4\n"),
  });
  const title = frame.getByLabel("书名 x.pdf");
  await title.fill("保留这份讲义");
  await send({
    method: "ui/notifications/host-context-changed",
    params: { theme: "dark", displayMode: "inline" },
  });
  await page.setViewportSize({ width: 340, height: 720 });
  await frame.locator(".global-grid").waitFor({ state: "detached" });
  await notify({ ...live.data, mode: "bounties" });
  await button("确认上传 1 份").waitFor();
  assert.equal(await title.inputValue(), "保留这份讲义");
  await button("关闭上传").click();
  await button("刷新看板").waitFor();
});

test("After an interrupted request a live tab shows its stale state, retries and keeps the current view", async (t) => {
  const live = liveHost({ ...liveBoard, mode: "library" });
  let offline = true;
  const { button, frame, wake } = await workspace(t, live.data, (name, args) =>
    offline ? error("offline") : live.action(name, args),
  );
  await frame.getByRole("heading", { name: "图书馆" }).waitFor();
  const search = frame.getByPlaceholder("查找书名、编号或上传者");
  await search.fill("新讲义");
  await wake();
  await frame.getByText(/连接中断，当前内容/).waitFor();
  offline = false;
  live.update({ books: [{ ...data.books[0], title: "新讲义" }] });
  await button("重试").click();
  await frame.getByText("新讲义", { exact: true }).first().waitFor();
  assert.equal(await search.inputValue(), "新讲义");
  assert.equal(await frame.getByText(/连接中断，当前内容/).count(), 0);
});

test("Two originals and PDF pages 95 and 84 return to three saved reading positions without automatic PDF access", async (t) => {
  const sheet = await samplePdf();
  const pageNumbers = [95, 84];
  const article = note(potential);
  article.polished.markdown += "\n\n" + longParagraphs;
  article.polished.citations = pageNumbers.map((n) => "《教材第1册》§2, p." + n);
  const { frame, button, calls } = await workspace(
    t,
    { ...data, books: [{ ...data.books[0], pages: 120 }] },
    (name, args) => {
      if (name === "dashboard") return args.view === "pdf" ? pdfPayload(120, args.page) : article;
      if (name === "app_pdf_page") return { page: args.page, pdf_base64: sheet };
      if (name === "app_raw_note") {
        const source = sources.find((s) => s.path === args.path);
        return { ...source, markdown: "# " + source.member_id + " 的原稿\n\n" + longParagraphs };
      }
    },
    { viewport: { width: 1360, height: 900 } },
  );
  const tab = (name) => frame.getByRole("tab", { name, exact: true });
  const body = frame.locator(".note-body:visible");
  await button("概念 · 电势").click();
  await tab("润色笔记").waitFor();
  await scrollTo(body, 333);
  await tab("原始笔记").click();
  const author = frame.getByLabel("选择原始笔记");
  for (const [i, source] of sources.entries()) {
    await author.selectOption(source.path);
    await body.getByText(source.member_id + " 的原稿").waitFor();
    await scrollTo(body, 410 + i * 100);
  }
  await tab("润色笔记").click();
  assert.equal(await snapScroll(body), 333);
  assert.equal(
    calls.filter((c) => c.name === "app_pdf_page" || c.arguments.view === "pdf").length,
    0,
  );
  for (const [i, n] of pageNumbers.entries()) {
    await button("笔记详情与操作").click();
    await frame
      .locator("[data-note-menu]")
      .getByRole("button", { name: "查看教材 " + article.polished.citations[i], exact: true })
      .click();
    await pdfAt(frame, n).waitFor();
    assert.equal(calls.filter((c) => c.arguments.view === "pdf").at(-1).arguments.page, n);
    await button("返回").click();
    await tab("润色笔记").waitFor();
    assert.equal(await snapScroll(body), 333);
  }
  await tab("原始笔记").click();
  for (const [i, source] of sources.entries()) {
    await author.selectOption(source.path);
    await body.getByText(source.member_id + " 的原稿").waitFor();
    assert.equal(await snapScroll(body), 410 + i * 100);
  }
  assert.equal(calls.filter((c) => c.name === "app_raw_note").length, 2);
});

test("The full catalogue clips only its outer frame and keeps adjacent hits flush at every column count", async (t) => {
  const books = data.books.map((book, i) => ({
    ...book,
    title: i === 0 ? "电动力学讲义".repeat(14) : "教材 " + i,
    updated: "2026-12-" + String(18 - i),
  }));
  const { page, frame, button } = await workspace(
    t,
    { ...data, books },
    () => null,
    { viewport: { width: 1728, height: 924 }, deviceScaleFactor: 1.25 },
  );
  await button("更多书籍").click();
  const list = frame.locator(".library-full .volume-list");
  await list.waitFor();
  const verify = async (count, columns) => {
    const rows = list.locator(".volume-entry");
    assert.equal(await rows.count(), count);
    await rows.last().locator(".volume-hit").hover();
    const result = await list.evaluate((ul) => {
      const outer = ul.getBoundingClientRect();
      const edge = parseFloat(getComputedStyle(ul).borderLeftWidth);
      return {
        width: outer.width - 2 * edge,
        clipped: getComputedStyle(ul).overflowX,
        items: [...ul.children].map((li) => {
          const rect = li.getBoundingClientRect();
          const style = getComputedStyle(li);
          const hit = li.querySelector(".volume-hit").getBoundingClientRect();
          return {
            x: rect.left - outer.left - edge,
            y: rect.top - outer.top - edge,
            width: rect.width,
            height: rect.height,
            top: parseFloat(style.borderTopWidth),
            left: parseFloat(style.borderLeftWidth),
            radius: style.borderRadius,
            hit: hit.height,
          };
        }),
      };
    });
    assert.ok(["clip", "hidden"].includes(result.clipped));
    const near = (a, b) => assert.ok(Math.abs(a - b) < 0.05, a + " vs " + b);
    for (const [i, item] of result.items.entries()) {
      const right = i % columns === 1;
      const full = columns === 1 || (!right && i === count - 1);
      assert.equal(item.radius, "0px");
      assert.equal(item.left > 0, right);
      assert.equal(item.top > 0, i >= columns);
      near(item.hit + item.top, item.height);
      near(item.width, result.width / (full ? 1 : 2));
      near(item.x, right ? result.width / 2 : 0);
      if (right) {
        near(item.height, result.items[i - 1].height);
        near(item.y, result.items[i - 1].y);
      }
      if (i >= columns) {
        const prev = result.items[i - columns];
        near(item.y, prev.y + prev.height);
      }
    }
  };
  await verify(7, 2);
  await frame.getByRole("group", { name: "资料分类" }).getByText("书籍", { exact: true }).click();
  await verify(6, 2);
  // A wide host still has a narrow catalogue when the graph shares the screen.
  await page.setViewportSize({ width: 1330, height: 900 });
  await verify(6, 1);
  await page.setViewportSize({ width: 1920, height: 900 });
  await verify(6, 2);
  await frame.getByLabel("查找馆藏").fill("教材 2");
  await verify(1, 2);
});

test("The CoLib tab draws white ink on a dark host and follows live theme changes over OS settings", async (t) => {
  const { page, embedded, frame, send, button, calls } = await workspace(t, data, () => null, {
    colorScheme: "light",
    host: { name: "Codex", context: { theme: "dark" } },
  });
  const icon = async (dark) => {
    await frame.locator(dark ? "html.dark" : "html:not(.dark)").waitFor();
    const links = await embedded.evaluate(() =>
      [...document.querySelectorAll('link[rel="icon"]')].map((el) => el.href),
    );
    assert.equal(links.length, 1);
    assert.match(links[0], /^data:image\/svg\+xml/);
    const pixel = await page.evaluate(async (href) => {
      const img = new Image();
      img.src = href;
      await img.decode();
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 56;
      const ctx = canvas.getContext("2d");
      ctx.drawImage(img, 0, 0, 56, 56);
      // Midpoint of the spine and untouched transparent padding.
      return [[28, 24], [0, 0]].map(([x, y]) => [...ctx.getImageData(x, y, 1, 1).data]);
    }, links[0]);
    assert.deepEqual(pixel, [dark ? [255, 255, 255, 255] : [24, 24, 27, 255], [0, 0, 0, 0]]);
    return links[0];
  };
  await button("更多书籍").waitFor();
  const white = await icon(true);
  await button("更多书籍").click();
  await page.emulateMedia({ colorScheme: "dark" });
  await send({ method: "ui/notifications/host-context-changed", params: { theme: "light" } });
  assert.notEqual(await icon(false), white);
  await send({ method: "ui/notifications/host-context-changed", params: { theme: "dark" } });
  assert.equal(await icon(true), white);
  await frame.locator(".library-full").waitFor();
  assert.deepEqual(calls, []);
});

test("A full library keeps every pixel of the last action clickable at typical 100, 125 and 150 percent desktop sizes", async (t) => {
  const many = {
    ...tickets(),
    bounties: Array.from({ length: 5 }, (_, index) => ({
      ...sharedBounty,
      id: "Q-0" + index,
      title: "我们怎样理解不同边界条件下的场与唯一性定理？",
      citation: "《电动力学》第三章",
    })),
    books: Array.from({ length: 36 }, (_, index) => ({
      ...data.books[0],
      id: "vol-" + index,
      title: "经典电动力学 · 第" + (index + 1) + "卷",
    })),
  };
  const { page, button, embedded } = await workspace(t, many, () => null);
  await button("更多书籍").waitFor();
  for (const [width, height] of [
    [1280, 720],
    [1366, 768],
    [1440, 710],
    [1536, 864],
    [1024, 576],
    [1920, 1080],
    [1100, 488],
    [900, 502],
  ]) {
    await page.setViewportSize({ width, height });
    await button("更多书籍").scrollIntoViewIfNeeded();
    await button("更多书籍").click({ trial: true });
    const values = await embedded.evaluate(() => {
      const more = document.querySelector("[data-library-launcher]");
      const bounds = more.getBoundingClientRect();
      const hit = Array.from(
        { length: 40 },
        (_, i) =>
          document
            .elementFromPoint(bounds.left + bounds.width / 2, bounds.top + i + 0.5)
            ?.closest("[data-library-launcher]") === more,
      ).filter(Boolean).length;
      const rows = [...document.querySelectorAll(".volume-preview .volume-entry")].map((row) =>
        row.getBoundingClientRect(),
      );
      return [
        hit,
        rows.length,
        rows.every((row) => row.bottom <= bounds.top + 0.5 && row.height >= 44),
      ];
    });
    assert.deepEqual(
      [values[0], values[1] > 0, values[2]],
      [40, true, true],
      width + "×" + height + " " + values,
    );
  }
  await button("更多书籍").click();
  await button("返回看板").first().waitFor();
});

test("Only a ready Apple Silicon package changes the Mac download, with a visible ZIP alternative", async (t) => {
  const join = readFileSync(new URL("../dist/join.html", import.meta.url), "utf8");
  const page = await browser.newPage({ viewport: { width: 380, height: 740 } });
  t.after(() => page.close());
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "platform", { value: "MacIntel" }),
  );
  let mac = "";
  await page.route("**/*", (r) =>
    r.fulfill({
      contentType: "text/html",
      body: join.replace("<html ", '<html data-windows="1" data-macos="' + mac + '" '),
    }),
  );
  await page.goto(origin + "join");
  assert.equal(await page.locator("#download").getAttribute("download"), "CoLib.zip");
  mac = "d".repeat(64);
  await page.reload();
  assert.equal(await page.locator("#download").getAttribute("download"), "CoLib-Setup.pkg");
  assert.equal(await page.locator("#mac-digest").textContent(), mac);
  assert.ok(await page.getByText(/Apple Silicon/).isVisible());
  assert.ok(await page.getByText(/下载通用 ZIP/).isVisible());
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
});

test("Obsidian callouts, display equations, table and footnotes stay in the same reader", async (t) => {
  const doc = note(potential);
  doc.polished.markdown = [
    "# 电势",
    "",
    "> [!NOTE]",
    "> 连续的 $E=0$ 和 [[gauss-law|高斯定律]]",
    "",
    "> [!tip]- 检验步骤",
    "> 从边界出发",
    "",
    "> [!warning]+ 验算",
    "> 检查符号",
    "",
    "> 普通引文",
    "",
    "~~~md",
    "> [!NOTE]",
    "~~~",
    "",
    "$$",
    "\\begin{aligned}a&=b\\\\c&=d\\end{aligned}",
    "$$",
    "",
    "|位置|取值|",
    "|---|---|",
    "|边界|$0$|",
    "",
    "注释[^test]",
    "",
    "[^test]: 见课本第 2 页",
  ].join("\n");
  const { page, frame, embedded } = await workspace(t, doc, () => null, {
    viewport: { width: 370, height: 720 },
  });
  const box = frame.locator(".note-callout");
  await box.first().waitFor();
  assert.equal(await box.count(), 3);
  assert.ok(await box.first().getByText("笔记", { exact: true }).isVisible());
  assert.equal(await box.first().locator("math").count(), 1);
  assert.equal(await box.first().getByRole("button", { name: "高斯定律" }).count(), 1);
  assert.equal(await frame.locator("details.note-callout[open]").count(), 1);
  await frame.getByText("检验步骤").click();
  await frame.getByText("从边界出发").waitFor();
  assert.equal(await frame.locator("blockquote").count(), 1);
  assert.equal(await frame.locator("table math").count(), 1);
  assert.equal(await frame.locator("math[display=block]").count(), 1);
  const forward = frame.locator("sup a[href^='#colib-']");
  await forward.click();
  assert.match(await embedded.evaluate(() => document.activeElement.innerText), /见课本/);
  await frame.locator("section.footnotes a").click();
  assert.equal(
    await embedded.evaluate(() => document.activeElement.id),
    await forward.getAttribute("id"),
  );
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
});

test("Account devices require preview and approval, remove individually, and distinguish release history", async (t) => {
  const live = liveHost();
  const release = { version: "0.7.6", unseen: true, client: "0.6.9", updated: false };
  const devices = [
    { id: "one", platform: "Windows", current: true, version: "0.6.9", client: "Codex" },
    { id: "two", platform: "macOS", name: "MacBook", current: false },
  ];
  const actions = [];
  const { page, frame, button, wake, embedded } = await workspace(
    t,
    live.data,
    (name, args) => {
      if (name === "app_sync") return { ...live.action(name, args), release };
      if (name !== "app_devices") return;
      actions.push(args);
      if (args.action === "seen") {
        release.unseen = false;
        release.updated = false;
        return { content: [], _meta: { seen: true } };
      }
      if (args.action === "inspect")
        return {
          content: [],
          _meta: { request: { platform: "macOS", challenge: "a".repeat(64), expires: 2000000000 } },
        };
      if (args.action === "remove") devices.pop();
      if (args.action === "rename") devices[1].name = args.name;
      return { content: [], _meta: { viewer_id: live.data.viewer_id, devices } };
    },
    { viewport: { width: 352, height: 635 }, colorScheme: "dark", host: { scriptOnly: true } },
  );
  await frame.getByText("CoLib 看板已更新至 v0.7.6").waitFor();
  for (const label of ["一个看板就够了", "放心返回，随时续写", "回顾每次更新"]) {
    await frame.getByText(label, { exact: true }).waitFor();
  }
  const sheetHeight = () => embedded.evaluate(() => document.querySelector("dialog").offsetHeight);
  const height = await sheetHeight();
  await button("往期版本").click();
  await frame.getByText("v0.7.5", { exact: true }).waitFor();
  assert.equal(await sheetHeight(), height);
  await page.keyboard.press("Escape");
  await button("往期版本").waitFor();
  assert.equal(actions.filter((a) => a.action === "seen").length, 0);
  await button("知道了").click();
  await wake();
  await button("我的设备").click();
  await frame.getByText("MacBook", { exact: true }).waitFor();
  assert.equal(await button("移除 Windows 电脑").count(), 0);
  await button("重命名 MacBook").click();
  const rename = frame.getByLabel("设备名称");
  await rename.fill("笔记本");
  await rename.dispatchEvent("keydown", { key: "Enter", isComposing: true });
  assert.equal(actions.filter((a) => a.action === "rename").length, 0);
  await rename.press("Enter");
  await frame.getByText("已保存设备名称。").waitFor();
  assert.equal(actions.filter((a) => a.action === "rename").length, 1);
  await button("移除 笔记本").click();
  assert.ok(!actions.some((a) => a.action === "remove"));
  await button("确认移除").click();
  await frame.getByText("设备已移除。").waitFor();
  await button("添加设备").click();
  assert.ok(await button("核对设备").isDisabled());
  await frame.getByLabel("新设备配对码").fill("abcde-12345");
  await button("核对设备").click();
  await frame.getByText("macOS", { exact: true }).waitFor();
  assert.ok(!actions.some((a) => a.action === "approve"));
  await button("授权这台设备").click();
  await frame.getByText(/已授权/).waitFor();
  assert.deepEqual(
    actions.find((a) => a.action === "approve"),
    { action: "approve", code: "ABCDE12345", challenge: "a".repeat(64) },
  );
  await button("更新日志").click();
  await button("往期版本").click();
  await frame.getByText("v0.6.9", { exact: true }).waitFor();
  await frame.getByText("v0.6.8", { exact: true }).waitFor();
  assert.ok(
    await embedded.evaluate(
      () =>
        document.querySelector("dialog").scrollWidth <=
        document.querySelector("dialog").clientWidth,
    ),
  );
  await button("关闭账号窗口").click();
  assert.equal(actions.filter((a) => a.action === "seen").length, 1);
  release.client = "0.7.6";
  release.updated = true;
  await wake();
  await frame.getByText("本机插件已更新至 v0.7.6").waitFor();
  await button("知道了").click();
});

test("Reward scopes stay optional on a narrow form and custom rewards use the question body", async (t) => {
  const live = liveHost({ ...liveBoard, mode: "bounties" });
  const { frame, button, calls } = await workspace(
    t,
    live.data,
    (name, args) => {
      if (name === "app_open_bounty") return { bounty_id: "Q-020", dashboard: live.data };
      return live.action(name, args);
    },
    { viewport: { width: 323, height: 640 } },
  );
  const question = frame.getByLabel("悬赏问题描述");
  await question.fill("用不同方法证明");
  const scope = frame.getByRole("group", { name: "奖励范围" });
  assert.equal(await scope.count(), 0);
  await button("作者自定").click();
  assert.equal(await scope.locator("button").count(), 4);
  await button("所有提交者").click();
  assert.equal(await frame.locator("[data-composer] textarea").count(), 2);
  assert.ok(
    await frame.locator("[data-composer]").evaluate((el) => el.scrollWidth <= el.clientWidth),
  );
  await frame.getByLabel("Markdown 题面").fill("每人一张明信片。");
  await button("发布悬赏").click();
  await scope.waitFor({ state: "detached" });
  const saved = calls.filter((c) => c.name === "app_open_bounty");
  assert.equal(saved.length, 1);
  assert.equal(saved[0].arguments.reward, "custom");
  assert.equal(saved[0].arguments.reward_scope, "all_submitters");
  assert.equal(saved[0].arguments.markdown_body, "每人一张明信片。");
});

test("Reply drafts survive a remote change and a stale submission never replaces a newer version", async (t) => {
  const entry = { ...sharedBounty, claimants: ["conway"], body_sha: "v1", body_revision: 1 };
  const live = liveHost({ ...liveBoard, bounties: [entry] });
  const { frame, button, calls, page, wake } = await workspace(
    t,
    live.data,
    (name, args) => {
      if (name === "app_bounty" && args.action === "detail")
        return { bounty: { ...live.data.bounties[0], markdown_body: "题面条款" } };
      return live.action(name, args);
    },
    { viewport: { width: 340, height: 620 } },
  );
  await frame.locator('[data-bounty="Q-012"]').click();
  await button("提交方案").click();
  const field = frame.getByLabel("Markdown 方案");
  await field.fill("我想用反证法");
  await page.keyboard.press("Escape");
  await button("继续编辑").click();
  live.update({ bounties: [{ ...entry, body_sha: "v2", body_revision: 2 }] });
  await wake();
  await frame.getByText(/题面或方案已更新/).waitFor();
  assert.equal(await field.inputValue(), "我想用反证法");
  assert.ok(await button("确认提交").isDisabled());
  assert.equal(calls.filter((c) => c.arguments.action === "submit").length, 0);
  await button("取消").click();
  await button("放弃草稿").click();
  await button("提交方案").waitFor();
});

test("A new answer invalidates an open archive confirmation and preserves all earlier solutions", async (t) => {
  const solved = {
    member_id: "conway",
    submission_id: "a",
    round: 1,
    status: "accepted",
    rewarded: true,
  };
  const entry = {
    ...sharedBounty,
    claimants: ["conway", "xavier"],
    answers: { sha: "one", threads: [solved] },
  };
  const live = liveHost({ ...liveBoard, viewer_id: "yukawa", bounties: [entry] });
  let discussion = [
    {
      kind: "submit",
      actor_id: "conway",
      member_id: "conway",
      submission_id: "a",
      message: "第一份解答",
    },
  ];
  const { frame, button, calls, wake } = await workspace(t, live.data, (name, args) => {
    if (name === "app_bounty" && args.action === "detail")
      return { bounty: { ...live.data.bounties[0], discussion } };
    return live.action(name, args);
  });
  await frame.locator('[data-bounty="Q-012"]').click();
  await button("归档悬赏").click();
  await button("确认归档").waitFor();
  discussion = [
    ...discussion,
    {
      kind: "submit",
      actor_id: "xavier",
      member_id: "xavier",
      submission_id: "b",
      message: "另一份解答",
    },
  ];
  live.update({
    bounties: [
      {
        ...entry,
        answers: {
          sha: "two",
          threads: [
            solved,
            {
              member_id: "xavier",
              submission_id: "b",
              round: 1,
              status: "submitted",
              rewarded: false,
            },
          ],
        },
      },
    ],
  });
  await wake();
  await frame.getByText("另一份解答", { exact: true }).waitFor();
  assert.ok(await button("确认归档").isDisabled());
  await button("保持开放").click();
  await button("采纳方案").waitFor();
  await frame.getByText("第一份解答", { exact: true }).waitFor();
  assert.equal(calls.filter((c) => c.arguments.action === "archive").length, 0);
  assert.equal(calls.filter((c) => c.arguments.action === "detail").length, 2);
});

test("Private time is opt-in and hidden or paused boards stop sending visible intervals", async (t) => {
  const live = liveHost();
  let online = { enabled: false, total: 0, today: 0, week: 0 };
  const actions = [],
    pulses = [],
    stops = [];
  const { frame, button, embedded, wake, page } = await workspace(
    t,
    live.data,
    (name, args) => {
      if (name === "app_sync") {
        if (args.visible_tab) pulses.push(args.visible_tab);
        return { ...live.action(name, args), time_enabled: online.enabled };
      }
      if (name !== "app_devices") return live.action(name, args);
      actions.push(args.action);
      if (args.action === "time_enable") online = { ...online, enabled: true };
      if (args.action === "time_stop") {
        stops.push(args.visible_tab);
        online = { ...online, total: 3754, today: 42, week: 3700 };
      }
      if (args.action === "time_pause") online = { ...online, enabled: false };
      if (args.action === "time_clear") online = { enabled: false, total: 0, today: 0, week: 0 };
      return {
        content: [],
        _meta: {
          viewer_id: live.data.viewer_id,
          devices: [{ id: "mac", current: true, platform: "macOS" }],
          online,
        },
      };
    },
    { viewport: { width: 340, height: 582 }, colorScheme: "dark" },
  );
  const until = async (test) => {
    const end = Date.now() + 2500;
    while (!test() && Date.now() < end) await page.waitForTimeout(30);
    assert.ok(test());
  };
  await button("我的设备").click();
  await frame.getByRole("button", { name: /看板在线时长.*未开启/ }).click();
  await frame.getByText(/多个窗口同时打开只算一次/).waitFor();
  assert.equal(pulses.length, 0);
  await button("开启统计").click();
  await button("暂停统计").waitFor();
  await until(() => pulses.length === 1);
  assert.match(pulses[0], /^[0-9a-f]{32}$/);
  for (let i = 0; i < 3; i++) await wake();
  await embedded.evaluate(() =>
    Object.defineProperty(document, "hidden", { configurable: true, value: true }),
  );
  await wake();
  await until(() => stops.length === 1);
  await wake();
  assert.deepEqual(pulses, stops);
  await embedded.evaluate(() => {
    delete document.hidden;
  });
  await wake();
  await until(() => pulses.length === 2);
  assert.notEqual(pulses[0], pulses[1]);
  await button("暂停统计").click();
  await frame.getByText("1 小时 2 分", { exact: true }).waitFor();
  await frame.getByText("42 秒", { exact: true }).waitFor();
  await button("清除记录").click();
  assert.equal(actions.includes("time_clear"), false);
  await button("取消").click();
  await button("清除记录").click();
  await button("确认清除").click();
  await button("开启统计").waitFor();
  assert.equal(actions.filter((v) => v === "time_clear").length, 1);
  assert.equal(await button("清除记录").count(), 0);
  assert.ok(
    await embedded.evaluate(() => {
      const dialog = document.querySelector("dialog");
      return dialog.scrollWidth <= dialog.clientWidth;
    }),
  );
  await wake();
  await button("关闭账号窗口").click();
  assert.equal(pulses.length, 2);
});
