// Run after cargo build. Only synthetic accounts, a new temporary vault, a
// loopback port and the HTML actually embedded in the binary are used.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, realpath, rm, readdir } from "node:fs/promises";
import { createServer } from "node:net";
import { createServer as httpServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { chromium } from "playwright-core";

const name = process.platform === "win32" ? "colib.exe" : "colib";
const binary = resolve(
  process.env.COLIB_TEST_BINARY ??
    fileURLToPath(new URL("../../target/debug/" + name, import.meta.url)),
);

async function laboratory() {
  const socket = createServer();
  socket.listen(0, "127.0.0.1");
  await once(socket, "listening");
  const port = socket.address().port;
  await new Promise((res) => socket.close(res));
  const host = "http://127.0.0.1:" + port;
  const parent = await realpath(tmpdir());
  const cwd = await mkdtemp(join(parent, "colib-workspace-"));
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !/^(COLIB_|GIT_)/i.test(key)),
  );
  Object.assign(env, {
    COLIB_HOST: "127.0.0.1",
    COLIB_PORT: String(port),
    COLIB_PUBLIC_URL: host,
    COLIB_GIT_REMOTE: "",
    COLIB_GIT_AUTO_PUSH: "false",
    COLIB_DATA_DIR: join(cwd, "store"),
    GIT_CONFIG_GLOBAL: join(cwd, ".gitconfig"),
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_TERMINAL_PROMPT: "0",
    GIT_AUTHOR_NAME: "test",
    GIT_AUTHOR_EMAIL: "test@localhost",
    GIT_COMMITTER_NAME: "test",
    GIT_COMMITTER_EMAIL: "test@localhost",
  });
  const options = { cwd, env, windowsHide: true };
  const member = (action, id) =>
    execFileSync(binary, ["member", action, id], {
      ...options,
      encoding: "utf8",
      timeout: 10000,
    });
  const invite = (id) => member("invite", id).trim().split("\n").at(-1);
  const identity = (id) => {
    const result = member("add", id);
    const token = result.match(/clb_[a-z0-9_-]+_[0-9a-f]{40,64}/)?.[0];
    if (!token) throw new Error("Failed to provision disposable member");
    return token;
  };
  let server;
  const start = async () => {
    server = spawn(binary, ["serve"], { ...options, stdio: "ignore" });
    const ready = Promise.race([
      once(server, "error").then(([error]) => {
        throw error;
      }),
      (async () => {
        for (let attempt = 0; attempt < 100; attempt++) {
          if (server.exitCode !== null) throw new Error("Lab server exited");
          try {
            const response = await fetch(host + "/health", { redirect: "error" });
            if (response.ok && (await response.json()).service === "colib") return;
          } catch {
            /* allow startup */
          }
          await delay(50);
        }
        throw new Error("Loopback server unavailable");
      })(),
    ]);
    await ready;
  };
  const stop = async () => {
    if (server?.pid && server.exitCode === null && !server.signalCode) {
      const done = once(server, "exit");
      server.kill();
      await done;
    }
    server = undefined;
  };
  const cleanup = async () => {
    await stop();
    const actual = await realpath(cwd);
    if (actual !== cwd || dirname(actual) !== parent) throw new Error("Unexpected temporary path");
    await rm(actual, { recursive: true, force: true, maxRetries: 4, retryDelay: 70 });
  };
  let seq = 0;
  const request = (token) => async (method, params) => {
    const id = ++seq;
    const response = await fetch(host + "/mcp", {
      method: "POST",
      redirect: "error",
      headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
      body: JSON.stringify({ jsonrpc: "2.0", id, method, params }),
      signal: AbortSignal.timeout(12000),
    });
    assert.equal(response.status, 200);
    const rpc = await response.json();
    assert.equal(rpc.id, id);
    assert.ok(!rpc.error);
    return rpc.result;
  };
  return { host, start, stop, cleanup, request, identity, invite, cwd };
}

function launchBrowser() {
  return chromium.launch(
    process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" },
  );
}

async function render(browser, host, rpc, { savedUri, entry = "dashboard" } = {}) {
  const tools = (await rpc("tools/list", {})).tools;
  const dashboard = tools.find((t) => t.name === "dashboard");
  const global = tools.find((t) => t.name === "explore");
  assert.deepEqual(dashboard._meta["openai/ui"].entrypoints, [{ type: "thread" }]);
  assert.deepEqual(global._meta["openai/ui"].entrypoints, [{ type: "global" }]);
  assert.equal(dashboard._meta["com.google.antigravity/ui"].entrypoints[0].type, "aux_pane");
  const current = dashboard._meta.ui.resourceUri;
  assert.equal(current, global._meta.ui.resourceUri);
  const asset = (await rpc("resources/read", { uri: savedUri ?? current })).contents[0];
  assert.match(asset.uri, /^ui:\/\/colib\/v\d+\.\d+\.\d+\/panel\.html$/);
  assert.equal(asset.uri, savedUri ?? current);
  assert.deepEqual(
    (await rpc("resources/list", {})).resources.map((r) => r.uri),
    [current],
  );
  assert.deepEqual(asset._meta.ui.csp.connectDomains, [host]);
  assert.equal(asset._meta["openai/ui"].preferredDisplayMode, "fullscreen");
  assert.match(asset.text, /rel="icon".+data:image\/svg\+xml/);
  // A real loopback origin keeps Chrome's local-network checks active.
  // A synthetic route.fulfill origin has a different address space.
  const surface = httpServer((req, res) => {
    res.setHeader("Content-Type", "text/html; charset=utf-8");
    if (req.url === "/")
      return res.end(
        '<!doctype html><style>body{margin:0}iframe{width:100%;height:100%;position:fixed;border:0}</style><script>onmessage=e=>window.host(e.data)</script><iframe src="/app"></iframe>',
      );
    if (req.url === "/app") {
      res.setHeader(
        "Content-Security-Policy",
        "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; connect-src " +
          host,
      );
      return res.end(asset.text);
    }
    if (req.url === "/favicon.ico") return res.writeHead(204).end();
    res.writeHead(404).end();
  });
  surface.listen(0, "127.0.0.1");
  await once(surface, "listening");
  const origin = "http://127.0.0.1:" + surface.address().port + "/";
  const context = await browser.newContext({
    viewport: { width: 1250, height: 890 },
    reducedMotion: "no-preference",
  });
  context.setDefaultTimeout(10000);
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  const errors = [];
  if (process.env.COLIB_TRACE_UI) {
    page.on("console", (msg) => {
      if (msg.type() === "error") console.warn(msg.text().slice(0, 300));
    });
    page.on("response", (r) => console.warn(r.status(), new URL(r.url()).pathname));
    page.on("requestfailed", (r) => console.warn(new URL(r.url()).pathname, r.failure()));
  }
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("close", () => {
    surface.close();
    surface.closeAllConnections();
  });
  const send = (body) =>
    page.evaluate(
      (payload) =>
        document
          .querySelector("iframe")
          .contentWindow.postMessage({ jsonrpc: "2.0", ...payload }, "*"),
      body,
    );
  await page.exposeFunction("host", async ({ id, method, params }) => {
    if (process.env.COLIB_TRACE_UI) console.warn(method, params?.name ?? "");
    if (method === "ui/initialize")
      return send({
        id,
        result: {
          protocolVersion: params.protocolVersion,
          hostInfo: { name: "Codex", version: "fixture" },
          hostContext: {
            displayMode: savedUri ? "inline" : "fullscreen",
            theme: "light",
            toolInfo: { tool: entry === "explore" ? global : dashboard },
          },
          hostCapabilities: { serverTools: {}, openLinks: {} },
        },
      });
    if (method === "ui/open-link") {
      const url = new URL(params.url);
      if (url.origin !== host || url.pathname !== "/upload") throw new Error("Unexpected link");
      const upload = await page.context().newPage();
      await upload.goto(params.url);
      return send({ id, result: {} });
    }
    if (method === "ui/notifications/initialized") {
      const result = await rpc("tools/call", { name: entry, arguments: {} });
      return send({ method: "ui/notifications/tool-result", params: result });
    }
    if (method !== "tools/call") return;
    try {
      const result = await rpc(method, params);
      return await send({ id, result });
    } catch (error) {
      if (!page.isClosed())
        return send({ id, error: { code: -32000, message: "Cannot reach temporary service" } });
    }
  });
  await page.goto(origin);
  const frame = page.frameLocator("iframe");
  const button = (name) => frame.getByRole("button", { name, exact: true });
  const wake = () =>
    page
      .frames()
      .find((f) => f.url() === origin + "app")
      .evaluate(() => window.dispatchEvent(new Event("online")));
  await button("刷新看板").waitFor();
  return { page, frame, button, wake, errors };
}

test("Saved Codex thread panels and fresh global tabs share the current bundle", async () => {
  const lab = await laboratory();
  let browser;
  try {
    const rpc = lab.request(lab.identity("reader"));
    await lab.start();
    const current = (await rpc("resources/list", {})).resources[0].uri;
    const [panel] = (await rpc("resources/read", { uri: current })).contents;
    const versions = [
      "0.5.0",
      "0.5.1",
      "0.6.0",
      "0.6.1",
      "0.6.2",
      "0.6.3",
      "0.6.4",
      "0.6.5",
      "0.6.6",
      "0.6.7",
      "0.6.8",
      "0.6.9",
      "0.7.0",
    ];
    for (const uri of [
      "ui://colib/panel.html",
      ...versions.map((v) => "ui://colib/v" + v + "/panel.html"),
    ]) {
      const [restored] = (await rpc("resources/read", { uri })).contents;
      assert.equal(restored.uri, uri);
      assert.equal(restored.text === panel.text, true);
      assert.deepEqual(restored._meta, panel._meta);
    }
    browser = await launchBrowser();
    const old = await render(browser, lab.host, rpc, { savedUri: "ui://colib/v0.6.2/panel.html" });
    const fresh = await render(browser, lab.host, rpc, { entry: "explore" });
    await fresh.frame.locator(".global-grid").waitFor();
    await old.button("刷新看板").click();
    await old.button("探索").waitFor();
    assert.deepEqual([...old.errors, ...fresh.errors], []);
  } finally {
    await browser?.close();
    await lab.cleanup();
  }
});

test(
  "Embedded tab, real uploads, another member's review, restart and lost receipt",
  { timeout: 90000 },
  async () => {
    const lab = await laboratory();
    let browser;
    try {
      const owner = lab.request(lab.identity("author"));
      const peer = lab.request(lab.identity("reviewer"));
      await lab.start();
      const call = async (rpc, name, args = {}) => {
        const result = await rpc("tools/call", { name, arguments: args });
        assert.ok(!result.isError, result.content?.[0]?.text);
        return result.structuredContent;
      };
      const posted = await call(owner, "commit", {
        request_id: "test-open",
        bounty: { action: "open", title: "电场恒为零，电势差是多少？", reward: "coffee" },
      });
      const id = posted.bounty_id;
      const body = "## 条件\n只考虑连通区域内的路径，$E=0$。";
      const edited = await call(owner, "app_bounty", {
        action: "edit",
        bounty_id: id,
        body_sha: "",
        markdown_body: body,
      });
      const question = (await call(peer, "locate", { view: "bounties", queries: [id] }))
        .bounties[0];
      assert.equal(question.markdown_body, body);
      assert.equal(edited.bounty.body_sha, question.body_sha);
      assert.equal(edited.bounty.markdown_body, undefined);
      assert.equal(
        (await call(peer, "locate", { view: "bounties" })).bounties[0].markdown_body,
        undefined,
      );
      await call(peer, "commit", {
        request_id: "test-join",
        bounty: { action: "claim", bounty_id: id },
      });
      browser = await launchBrowser();
      const student = await render(browser, lab.host, peer);
      const prompt = await browser.newPage();
      await prompt.setContent("<h1>Sample lecture</h1><p>The gradient is zero.</p>");
      const pdf = await prompt.pdf({ width: "480px", height: "680px" });
      await prompt.close();
      await student.button("上传 PDF").click();
      await student.frame
        .getByLabel("选择 PDF 文件")
        .setInputFiles({ name: "Physics lecture.pdf", mimeType: "application/pdf", buffer: pdf });
      await student.button("确认上传 1 份").click();
      const uploaded = student.frame.getByText("已入馆 · 1 页");
      await uploaded.or(student.frame.getByRole("alert")).first().waitFor();
      assert.equal(await uploaded.count(), 1, await student.frame.getByRole("dialog").innerText());
      await student.button("完成").click();
      await student.frame.getByText("Physics lecture", { exact: true }).first().waitFor();
      await student.button("上传 PDF").click();
      const opening = student.page.context().waitForEvent("page");
      await student.button("在独立页面上传").click();
      const external = await opening;
      await external.getByText(/@reviewer/).waitFor();
      assert.equal(new URL(external.url()).hash, "");
      await external
        .getByLabel("选择 PDF 文件")
        .setInputFiles({ name: "Reference.pdf", mimeType: "application/pdf", buffer: pdf });
      await external.getByText("确认上传 1 份").click();
      await external.getByText("已入馆 · 1 页").waitFor();
      await external.close();
      await student.button("关闭上传").click();
      await student.wake();
      await student.frame.getByText("Reference", { exact: true }).first().waitFor();

      const draft = {
        request_id: "test-solution",
        raw: { title: "first", content: "E vanishes everywhere on the path." },
        wiki_updates: [
          {
            slug: "field",
            markdown_body: "# 恒零电场\n\n沿路径积分为零，因此电势差为零。{{colib:raw-citation}}",
            tags: ["场", "电场", "field", "potential"],
          },
        ],
      };
      // Deliberately discard the write response, as a reconnecting client would.
      await call(peer, "commit", draft);
      await student.wake();
      await student.button("概念 · 恒零电场").waitFor();
      await student.frame.locator('[data-bounty="' + id + '"]').click();
      await student.button("请 Agent 评阅").waitFor();
      await student.frame.getByRole("heading", { name: "条件" }).waitFor();
      assert.equal(await student.button("编辑题面").count(), 0);

      await lab.stop();
      await student.wake();
      await student.wake();
      await student.frame
        .getByRole("dialog")
        .getByText("电场恒为零，电势差是多少？")
        .first()
        .waitFor();
      await lab.start();
      const receipt = (
        await call(peer, "locate", { view: "receipt", request_id: draft.request_id })
      ).receipt;
      const repeat = await call(peer, "commit", draft);
      assert.deepEqual(receipt, repeat);
      const rawDir = dirname(join(lab.cwd, "store", "vault", receipt.raw_path));
      assert.equal((await readdir(rawDir)).filter((f) => f.endsWith(".md")).length, 1);
      assert.equal(
        (await call(owner, "locate", { view: "receipt", request_id: draft.request_id })).receipt,
        null,
      );

      const solution = (await call(peer, "read", { targets: ["field"] })).items[0];
      await call(peer, "commit", {
        request_id: "test-review",
        bounty: {
          action: "review",
          body_sha: question.body_sha,
          bounty_id: id,
          verdict: "pass",
          resolution: "已核对零场条件和线积分。",
          solution_slug: "field",
          solution_sha: solution.base_sha,
        },
      });
      await student.wake();
      await student.frame.getByText("评阅通过", { exact: true }).waitFor();
      assert.equal(await student.button("归档悬赏").count(), 0);
      await student.button("提交方案").click();
      await student.frame
        .getByLabel("Markdown 方案")
        .fill("沿任意路径积分。$\\Delta V=0$，详见 [[field]]。");
      await student.button("预览方案").click();
      await student.frame.getByLabel("方案预览").locator("math").waitFor();
      await student.button("确认提交").click();
      await student.frame.getByText("方案已送达发榜人").waitFor();
      assert.equal(await student.frame.locator(".bounty-burst").count(), 0);
      await student.frame.getByText("待回应", { exact: true }).waitFor();

      const unread = await call(owner, "notifications");
      assert.deepEqual(
        unread.items.map((n) => n.kind),
        ["submit", "claim"],
      );
      assert.equal((await call(peer, "notifications")).unread, 0);
      const author = await render(browser, lab.host, owner);
      await author.button("我的通知，2 条未读").click();
      await author.frame.getByText(/提交了方案/).click();
      await author.button("请求补充").click();
      await author.frame.getByLabel("补充要求").fill("请说明连通性为什么必要。");
      await author.button("发送请求").click();
      await author.frame.getByText("待补充", { exact: true }).waitFor();
      await student.wake();
      await student.frame.getByText("请说明连通性为什么必要。").waitFor();
      await student.button("补充方案").click();
      await student.frame
        .getByLabel("Markdown 方案")
        .fill("两点间存在完全位于区域内的分段光滑路径，积分为零。");
      await student.button("确认提交").click();
      await student.frame.getByText("第 2 轮", { exact: true }).waitFor();
      await author.wake();
      await author.frame.getByText(/两点间存在/).waitFor();
      await author.button("查看之前的讨论").click();
      await author.frame.getByText("请说明连通性为什么必要。").waitFor();
      await author.button("采纳方案").click();
      await author.frame.getByLabel("采纳理由").fill("关键条件补全了");
      await author.button("确认采纳").click();
      await author.button("保持开放").click();
      await author.button("归档悬赏").waitFor();
      assert.equal(await author.frame.locator(".bounty-burst").count(), 0);
      await student.wake();
      await student.frame.getByRole("article").getByText("已采纳", { exact: true }).waitFor();
      assert.equal(await student.frame.locator(".bounty-burst").count(), 0);
      await student.button("关闭悬赏详情").click();
      await author.button("归档悬赏").click();
      await author.button("确认归档").click();
      await author.frame.locator(".bounty-stamp").filter({ hasText: "已解决" }).waitFor();
      assert.equal(await author.frame.locator(".bounty-burst").count(), 0);
      await student.wake();
      await student.button("我的通知，2 条未读").click();
      await student.frame.getByText(/采纳了你的方案/).click();
      await student.frame.locator(".bounty-burst > *").first().waitFor({ state: "attached" });
      await student.frame.getByText("关键条件补全了").waitFor();
      await student.button("关闭悬赏详情").click();
      await student.button("我的通知，1 条未读").click();
      await student.frame.getByText(/采纳了你的方案/).click();
      await student.frame.getByText("关键条件补全了").waitFor();
      assert.equal(await student.frame.locator(".bounty-burst").count(), 0);
      assert.deepEqual(
        (await call(peer, "notifications")).items.map((n) => n.kind),
        ["request_changes"],
      );
      assert.deepEqual([...author.errors, ...student.errors], []);
    } finally {
      await browser?.close();
      await lab.cleanup();
    }
  },
);

async function downloadPage(t) {
  const lab = await laboratory();
  t.after(() => lab.cleanup());
  await lab.start();
  const browser = await launchBrowser();
  t.after(() => browser.close());
  const page = await browser.newPage({ acceptDownloads: true, reducedMotion: "reduce" });
  page.setDefaultTimeout(6000);
  const requests = [];
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.name));
  page.on("request", (r) => {
    const url = new URL(r.url());
    if (url.protocol === "blob:" || url.protocol === "data:") return;
    if (url.origin !== lab.host || url.search || url.hash || r.headers().referer)
      errors.push("unexpected request");
    requests.push(r.method() + " " + url.pathname);
  });
  await page.addInitScript(() => {
    window.addEventListener("securitypolicyviolation", () => {
      window.policyViolation = true;
    });
  });
  const download = async (button, privateKit) => {
    const [zip] = await Promise.all([button.page().waitForEvent("download"), button.click()]);
    assert.equal(zip.suggestedFilename(), privateKit ? "CoLib-invite.zip" : "CoLib.zip");
    const bytes = await readFile(await zip.path());
    // The installer scripts mention invitation.txt even in a public kit.
    // Inspect names from the ZIP central directory, not the file bodies.
    const end = bytes.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
    assert.ok(end > 0);
    const directory = bytes.subarray(bytes.readUInt32LE(end + 16), end);
    assert.ok(directory.includes("client.json"));
    assert.equal(directory.includes("invitation.txt"), privateKit);
  };
  const check = async () => {
    assert.deepEqual(errors, []);
    assert.ok(!(await page.evaluate(() => window.policyViolation)));
    assert.equal(page.url(), lab.host + "/join");
  };
  return { page, lab, requests, download, check };
}

test("The public installer keeps one Join now action, four tiles and an automatic fallback ZIP", async (t) => {
  const { page, lab, requests, download, check } = await downloadPage(t);
  const join = lab.host + "/join";
  await page.addInitScript(() => Object.defineProperty(navigator, "platform", { value: "Win32" }));
  const response = await page.goto(join);
  assert.match(response.headers()["cache-control"], /no-store/);
  assert.deepEqual(requests, ["GET /join"]);
  assert.equal(await page.locator('[data-slot="card"] .join-cover > g[color]').count(), 4);
  assert.equal(
    await page.locator("#version").textContent(),
    "v" + (await (await fetch(lab.host + "/health")).json()).client_version,
  );
  assert.equal(await page.locator("#setup, #steps, [role=radiogroup], [data-copy]").count(), 0);
  assert.doesNotMatch(await page.locator("body").innerText(), /安装步骤|macOS|打开 CoLib 看板/);
  assert.equal(await page.locator("button:visible, a:visible, input:visible").count(), 1);
  assert.equal(await page.locator("#heading").textContent(), "CoLib");
  assert.equal(await page.locator("#lead").textContent(), "by Fundamental Fysiks Group");
  assert.equal(await page.locator("summary:visible, [data-slot=card-footer], #privacy").count(), 0);
  assert.ok(await page.locator("#mac").isHidden());
  await page.emulateMedia({ colorScheme: "dark" });
  await page.locator("html.dark").waitFor();
  for (const width of [1080, 390, 320]) {
    await page.setViewportSize({ width, height: 720 });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  }
  await download(page.getByRole("link", { name: "Join now" }), false);
  await check();
  const basic = await page
    .context()
    .browser()
    .newPage({ javaScriptEnabled: false, acceptDownloads: true });
  basic.setDefaultTimeout(6000);
  await basic.goto(join);
  await download(basic.locator("#download"), false);
});

test("Private download strips the invitation, retries on failure, never activates and handles a replaced or malformed link", async (t) => {
  const { page, lab, requests, download, check } = await downloadPage(t);
  await page.setViewportSize({ width: 320, height: 600 });
  const id = "u".repeat(32);
  const link = lab.invite(id);
  await page.goto(link);
  await page.getByText("@" + id, { exact: false }).waitFor();
  assert.ok(!(await page.content()).includes(link.split("#")[1]));
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(requests, ["GET /join"]);
  await check();
  const personal = page.locator("#personal");
  assert.ok(!(await page.locator("#download").isVisible()));
  await page.route("**/install/CoLib.zip", (route) => route.abort(), { times: 1 });
  await personal.click();
  await page.getByText(/请检查网络后重试/).waitFor();
  await download(personal, true);
  await page.getByText(/私人邀请包仅供本人使用/).waitFor();
  assert.equal(requests.filter((r) => r === "POST /install/CoLib.zip").length, 2);
  assert.ok(!requests.includes("POST /api/join"));
  await check();
  const replacement = lab.invite(id); // would fail if download had activated it
  await personal.click();
  await page.getByRole("heading", { name: "邀请已失效" }).waitFor();
  assert.ok(!(await personal.isVisible()));
  await page.getByRole("link", { name: "返回下载页" }).click();
  await page.locator("#download").waitFor();
  await page.goto(lab.host + "/join#broken");
  await page.getByRole("heading", { name: "邀请链接不完整" }).waitFor();
  assert.ok(!(await personal.isVisible()) && !(await page.locator("#download").isVisible()));
  await check();
  await page.goto(replacement);
  await personal.waitFor();
  await download(personal, true);
  await check();
  assert.ok(!requests.includes("POST /api/join"));
});
