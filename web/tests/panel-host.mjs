import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { before, after } from "node:test";
import { chromium } from "playwright-core";

export const panel = readFileSync(new URL("../dist/panel.html", import.meta.url), "utf8");
export const pages = readFileSync(new URL("../dist/pages.html", import.meta.url), "utf8");
export const origin = "http://colib.test/";
export let browser;
before(async () => {
  browser = await chromium.launch(
    process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" },
  );
});
after(async () => browser?.close());

export async function workspace(t, initial, tool, options = {}) {
  const { host = {}, ...browserOptions } = options;
  const page = await browser.newPage({
    viewport: { width: 1280, height: 850 },
    reducedMotion: "reduce",
    ...browserOptions,
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  t.after(async () => {
    await page.close();
    assert.deepEqual(errors, []);
  });
  const calls = [];
  const ui = [];
  const send = (message) =>
    page.evaluate(
      (msg) =>
        document.querySelector("iframe").contentWindow.postMessage({ jsonrpc: "2.0", ...msg }, "*"),
      message,
    );
  const notify = (structuredContent) =>
    send({ method: "ui/notifications/tool-result", params: { content: [], structuredContent } });
  if (host.webmcp) {
    await page.addInitScript(() => {
      Object.defineProperty(document, "modelContext", {
        value: {
          registerTool: (tool) => {
            window[tool.name] = tool;
          },
          unregisterTool: (name) => {
            delete window[name];
          },
        },
      });
    });
  }
  await page.route("**/*", (route) => {
    const url = route.request().url();
    if (url === origin)
      return route.fulfill({
        contentType: "text/html",
        body: `<style>body{margin:0}iframe{border:0;width:100%;height:100%}</style><script>onmessage=e=>window.host(e.data)</script><iframe ${host.scriptOnly ? 'sandbox="allow-scripts"' : ""} src="/panel"></iframe>`,
      });
    if (url === origin + "panel")
      return route.fulfill({
        contentType: "text/html",
        body: host.html ?? panel,
        headers: {
          "Content-Security-Policy":
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'" +
            (host.upload ? "; connect-src https://files.test" : ""),
        },
      });
    if (host.upload && url === "https://files.test/api/upload/pdf") return host.upload(route);
    return route.abort();
  });
  await page.exposeFunction("host", async ({ id, method, params }) => {
    if (method === "ui/initialize") {
      ui.push({ method, params });
      return send({
        id,
        result: {
          protocolVersion: params.protocolVersion,
          hostInfo: { name: host.name || "test", version: "1" },
          hostCapabilities: { serverTools: {}, ...host.capabilities },
          hostContext: { theme: "light", ...host.context },
        },
      });
    }
    if (method === "ui/notifications/initialized") {
      if (host.toolResult) return send({method:"ui/notifications/tool-result",params:host.toolResult});
      return initial ? notify(initial) : undefined;
    }
    if (id !== undefined && method?.startsWith("ui/")) {
      ui.push({ method, params });
      return send({ id, result: host.respond?.(method, params) || {} });
    }
    if (method !== "tools/call") return;
    const { name, arguments: args } = params;
    if (name === "app_focus")
      return send({ id, result: { content: [], structuredContent: { rev: 0, changed: false } } });
    calls.push(params);
    const payload = await tool(name, args);
    if (!payload) errors.push("Unexpected call to " + name);
    return send({
      id,
      result:
        payload?.isError || payload?._meta || (Array.isArray(payload?.content) && payload.structuredContent) ? payload : { content: [], structuredContent: payload },
    });
  });
  await page.goto(origin);
  const frame = page.frameLocator("iframe");
  const button = (name) => frame.getByRole("button", { name, exact: true });
  const embedded = page.frames().find((f) => f.url() === origin + "panel");
  const show = async (args) => {
    await embedded.waitForFunction(() => window.show_colib);
    return embedded.evaluate((args) => window.show_colib.execute(args), args);
  };
  const wake = () => embedded.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  return { page, frame, button, notify, calls, ui, send, show, wake, embedded };
}
