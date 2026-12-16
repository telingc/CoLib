// Run after cargo build. Only synthetic accounts, a new temporary vault, a
// loopback port and the HTML actually embedded in the binary are used.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, realpath, rm, readdir } from "node:fs/promises";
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
  const identity = (id) => {
    const result = execFileSync(binary, ["member", "add", id], {
      ...options,
      encoding: "utf8",
      timeout: 10000,
    });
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
  return { host, start, stop, cleanup, request, identity, cwd };
}

async function render(browser, host, rpc) {
  const tools = (await rpc("tools/list", {})).tools;
  const dashboard = tools.find((t) => t.name === "dashboard");
  const global = tools.find((t) => t.name === "explore");
  assert.deepEqual(dashboard._meta["openai/ui"].entrypoints, [{ type: "thread" }]);
  assert.deepEqual(global._meta["openai/ui"].entrypoints, [{ type: "global" }]);
  assert.equal(dashboard._meta["com.google.antigravity/ui"].entrypoints[0].type, "aux_pane");
  const asset = (await rpc("resources/read", { uri: dashboard._meta.ui.resourceUri })).contents[0];
  assert.match(asset.uri, /^ui:\/\/colib\/v\d+\.\d+\.\d+\/panel\.html$/);
  assert.equal(asset.uri, dashboard._meta.ui.resourceUri);
  assert.equal((await rpc("resources/list", {})).resources[0].uri, asset.uri);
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
          hostContext: { displayMode: "fullscreen", theme: "light" },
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
      const entry = await rpc("tools/call", { name: "dashboard", arguments: {} });
      return send({ method: "ui/notifications/tool-result", params: entry });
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
      await call(peer, "commit", {
        request_id: "test-join",
        bounty: { action: "claim", bounty_id: id },
      });
      browser = await chromium.launch(
        process.env.CHROME_PATH
          ? { executablePath: process.env.CHROME_PATH }
          : { channel: "chrome" },
      );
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
      await student.button("请 Agent 验收").waitFor();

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
          bounty_id: id,
          verdict: "pass",
          resolution: "已核对零场条件和线积分。",
          solution_slug: "field",
          solution_sha: solution.base_sha,
        },
      });
      await student.wake();
      await student.button("确认归档").waitFor();
      assert.equal(await student.frame.locator(".bounty-burst").count(), 0);
      await student.button("确认归档").click();
      await student.frame.locator(".bounty-burst > *").first().waitFor({ state: "attached" });
      await student.frame.getByText("reviewer 已归档").waitFor();
      const unread = await call(owner, "notifications");
      assert.deepEqual(
        unread.items.map((n) => n.kind),
        ["archive", "claim"],
      );
      assert.equal((await call(owner, "notifications")).unread, 2);
      assert.equal((await call(peer, "notifications")).unread, 0);
      const author = await render(browser, lab.host, owner);
      await author.button("我的通知，2 条未读").click();
      await author.frame.getByText(/归档了你的悬赏/).click();
      await author.frame.getByText("reviewer 已归档").waitFor();
      assert.equal(await author.frame.locator(".bounty-burst").count(), 0);
      await author.button("关闭悬赏详情").click();
      await author.button("我的通知，1 条未读").waitFor();
      assert.equal((await call(owner, "notifications")).unread, 1);
      assert.deepEqual([...author.errors, ...student.errors], []);
    } finally {
      await browser?.close();
      await lab.cleanup();
    }
  },
);
