import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { readFile, writeFile, mkdir, rename, unlink } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import test from "node:test";
import { chromium } from "playwright-core";
import { startXavierLab } from "../scripts/xavier-lab.mjs";

async function until(f, n = 200) {
  for (let i = 0; i < n; i++) {
    const result = await f();
    if (result) return result;
    await delay(100);
  }
  throw new Error("Timed out waiting for a local installer receipt.");
}

test(
  "Windows: re-invite through admin panel, real browser pairing, signed setup and next login",
  {
    skip: process.platform !== "win32",
    timeout: 150000,
  },
  async (t) => {
    const lab = await startXavierLab();
    t.after(() => lab.stop());
    const browser = await chromium.launch(
      process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" },
    );
    t.after(() => browser.close());
    const context = await browser.newContext({
      acceptDownloads: true,
      viewport: { width: 1260, height: 890 },
    });
    context.setDefaultTimeout(9500);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const snapshot = async (name, source = page) => {
      if (process.env.COLIB_PREVIEW_DIR)
        await source.screenshot({ path: join(process.env.COLIB_PREVIEW_DIR, name + ".png") });
    };
    await page.goto(lab.url);
    const frame = page.frameLocator("iframe");
    const button = (name) => frame.getByRole("button", { name, exact: true });
    await button("成员管理").click();
    await button("查看 @xavier 的详情").waitFor();
    await snapshot("admin");
    await button("查看 @xavier 的详情").click();
    await button("重新邀请").click();
    await frame.getByText(/新链接激活前/).waitFor();
    await button("生成邀请链接").click();
    await frame.getByLabel("私人邀请链接").waitFor();
    const signup = await Promise.all([
      page.waitForEvent("popup"),
      page.locator("#join").click(),
    ]).then((r) => r[0]);
    await signup.getByText("Welcome, @xavier").waitFor();
    await signup.getByText("CoLib-Setup.exe", { exact: true }).waitFor();
    await snapshot("join", signup);
    const [download] = await Promise.all([
      signup.waitForEvent("download"),
      signup.getByRole("button", { name: "Join now" }).click(),
    ]);
    assert.equal(download.suggestedFilename(), "CoLib-Setup.exe");
    const local = join(lab.home, "setup.exe");
    await download.saveAs(local);
    assert.ok((await readFile(local)).equals(await readFile(lab.setup)));
    assert.ok((await lab.status()).old);
    const challengeFile = join(lab.home, "challenge.txt");
    const install = lab.run(local, ["--exercise-pair"]).then(
      () => true,
      (e) => e,
    );
    const challenge = await until(
      async () => existsSync(challengeFile) && (await readFile(challengeFile, "utf8")),
    );
    const confirm = await context.newPage();
    await confirm.goto(lab.origin + "/join#pair_" + challenge);
    await confirm.locator("#approve").waitFor();
    assert.equal(
      await confirm.locator("#digits").textContent(),
      challenge
        .slice(0, 8)
        .toUpperCase()
        .replace(/^(.{4})/, "$1 "),
    );
    assert.equal(confirm.url(), lab.origin + "/join");
    await confirm.locator("#replace").waitFor();
    await snapshot("confirm", confirm);
    assert.ok((await lab.status()).old);
    await confirm.locator("#approve").click();
    await confirm.getByText(/配对已确认/).waitFor();
    const result = await install;
    if (result !== true) throw new Error("Windows installer failed: " + result.code);
    const state = await lab.status();
    assert.ok(!state.old && state.active && state.enabled);
    assert.equal(state.installed, "0.5.99");
    const privateFile = join(lab.state, "credentials.json");
    const privateBytes = await readFile(privateFile);
    const config = join(lab.home, ".codex", "config.toml");
    const saved = await readFile(config);
    const personal = join(lab.state, "AGENTS.md");
    await writeFile(personal, "user preference");
    const manifest = join(lab.release, "release.json");
    const good = JSON.parse(await readFile(manifest, "utf8"));
    await writeFile(manifest, JSON.stringify({ ...good, signature: "A".repeat(512) }));
    await lab.restart();
    await assert.rejects(lab.run(lab.updater, ["--verify-update"]));
    assert.ok(saved.equals(await readFile(config)));
    assert.equal((await lab.status()).installed, "0.5.99");
    await writeFile(manifest, JSON.stringify(good));
    await lab.restart();
    // Force a late write error, after at least one other managed file changed.
    const skill = join(
      lab.home,
      ".codex",
      "skills",
      "colib-librarian",
      "references",
      "agent-guide.md",
    );
    await rename(skill, skill + ".saved");
    await mkdir(skill);
    await assert.rejects(lab.run(lab.updater, ["--verify-update"]));
    assert.ok(saved.equals(await readFile(config)));
    assert.equal((await lab.status()).installed, "0.5.99");
    const { rmdir } = await import("node:fs/promises");
    await rmdir(skill);
    await rename(skill + ".saved", skill);
    await page.locator("#login").click();
    await page.getByText(/更新完成，已验证/).waitFor({ timeout: 30000 });
    const updated = await lab.status();
    assert.ok(!updated.old && updated.active);
    assert.equal(updated.installed, updated.latest);
    assert.equal(await readFile(personal, "utf8"), "user preference");
    assert.ok(privateBytes.equals(await readFile(privateFile)));
    const configText = await readFile(config, "utf8");
    assert.ok(configText.includes('X-CoLib-Version = "' + updated.latest + '"'));
    assert.equal((configText.match(/X-CoLib-Version/g) || []).length, 1);
    assert.equal(
      JSON.parse(
        await readFile(join(lab.home, ".gemini", "config/plugins/colib/mcp_config.json"), "utf8"),
      ).mcpServers.colib.headers["X-CoLib-Version"],
      updated.latest,
    );
    const check = join(lab.state, "updater", "last-check.txt");
    const last = await readFile(check, "utf8");
    assert.match(last, /updated$/);
    await lab.login();
    assert.equal(await readFile(check, "utf8"), last);
    await unlink(join(lab.state, "updater", "simulate-login.enabled"));
    await unlink(check);
    await lab.login();
    assert.ok(!existsSync(check));
    assert.deepEqual(errors, []);
    await page.locator("#finish").click();
    await lab.stopped;
    assert.ok(!existsSync(lab.home));
  },
);
