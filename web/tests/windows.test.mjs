import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { copyFile, readFile, writeFile, mkdir, rename, unlink } from "node:fs/promises";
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
    const unix = await context.newPage();
    await unix.addInitScript(() =>
      Object.defineProperty(navigator, "platform", { value: "MacIntel" }),
    );
    await unix.goto(lab.origin + "/join");
    assert.equal(await unix.locator("#download").getAttribute("download"), "CoLib.zip");
    assert.equal(await unix.locator("[role=radiogroup]").count(), 0);
    await unix.close();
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
    assert.equal(await signup.locator("#setup, #steps, [role=radiogroup]").count(), 0);
    assert.doesNotMatch(await signup.locator("body").innerText(), /安装步骤|打开 CoLib 看板|macOS/);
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
    assert.equal(await confirm.locator("#approve").textContent(), "确认重新配对");
    assert.doesNotMatch(await confirm.locator("body").innerText(), /请核对|旧凭据|安装步骤/);
    await snapshot("confirm", confirm);
    assert.ok((await lab.status()).old);
    await confirm.locator("#approve").click();
    await confirm.getByText(/配对已确认/).waitFor();
    const gate = join(lab.home, "activation.txt");
    await until(() => existsSync(join(lab.home, "activation.png")));
    assert.ok((await lab.status()).old, "Browser pairing must leave the existing account usable");
    assert.ok(!existsSync(join(lab.state, "credentials.json")));
    assert.ok(!existsSync(join(lab.state, "updater", "resume.dat")));
    await writeFile(gate, "confirm");
    const result = await install;
    if (result !== true) throw new Error("Windows installer failed: " + result.code);
    for (const name of ["pairing.png", "activation.png", "installed.png"]) {
      const file = join(lab.home, name);
      assert.ok(existsSync(file));
      if (process.env.COLIB_PREVIEW_DIR)
        await copyFile(file, join(process.env.COLIB_PREVIEW_DIR, name));
    }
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
    const timer = join(lab.state, "updater", "simulate-periodic.task");
    const status = join(lab.state, "updater", "schedule.txt");
    assert.equal(await readFile(timer, "utf8"), "PT4H --periodic");
    await lab.run(lab.updater, ["--periodic"]);
    assert.match(await readFile(check, "utf8"), / current$/);
    assert.ok(privateBytes.equals(await readFile(privateFile)));
    // A restrictive Windows policy must leave the startup preference intact.
    const deny = join(lab.state, "updater", "simulate-policy.denied");
    await unlink(timer);
    await writeFile(deny, "");
    await assert.rejects(lab.run(lab.updater, ["--sync-schedule"]));
    assert.equal(await readFile(status, "utf8"), "login-only");
    assert.ok((await lab.status()).enabled);
    await unlink(deny);
    await lab.login();
    assert.equal(await readFile(status, "utf8"), "periodic");
    await unlink(join(lab.state, "updater", "simulate-login.enabled"));
    await unlink(check);
    await lab.run(lab.updater, ["--periodic"]);
    await lab.run(lab.updater, ["--sync-schedule"]);
    assert.equal(await readFile(status, "utf8"), "off");
    assert.ok(!existsSync(timer));
    await lab.login();
    assert.ok(!existsSync(check));
    assert.deepEqual(errors, []);
    await page.locator("#finish").click();
    await lab.stopped;
    assert.ok(!existsSync(lab.home));
  },
);

const windows = { skip: process.platform !== "win32", timeout: 90000 };

test(
  "Windows: a returning admin can install with the current credential and no pairing",
  windows,
  async (t) => {
    const lab = await startXavierLab();
    t.after(() => lab.stop());
    await lab.prepareExistingAdmin();
    const account = join(lab.state, "credentials.json");
    const original = await readFile(account);
    await lab.run(lab.setup, ["--exercise-pair"]);
    assert.ok((await readFile(account)).equals(original));
    const status = await lab.status();
    assert.ok(status.active && status.enabled);
    assert.ok(!existsSync(join(lab.home, "challenge.txt")));
    assert.ok(!existsSync(join(lab.home, "activation.png")));
    // Use the previous, separately compiled launcher as the login target.
    // The replacement must come from the release pinned in the signed ZIP.
    const old = join(lab.home, "previous.exe");
    const current = await readFile(lab.setup);
    assert.ok(!(await readFile(old)).equals(current));
    await copyFile(old, lab.updater);
    const timer = join(lab.state, "updater", "simulate-periodic.task");
    await unlink(timer);
    await unlink(join(lab.state, "updater", "schedule.txt"));
    await lab.run(lab.updater, ["--auto"]);
    assert.ok((await readFile(lab.updater)).equals(current));
    assert.ok((await readFile(account)).equals(original));
    assert.equal(await readFile(timer, "utf8"), "PT4H --periodic");
    assert.equal((await lab.status()).installed, status.latest);
    for (const name of ["returning.png", "installed.png"]) {
      const source = join(lab.home, name);
      assert.ok(existsSync(source));
      if (process.env.COLIB_PREVIEW_DIR)
        await copyFile(source, join(process.env.COLIB_PREVIEW_DIR, "admin-" + name));
    }
  },
);

test(
  "Windows: cancelling replacement preserves access, and first join omits that prompt",
  windows,
  async (t) => {
    const lab = await startXavierLab();
    t.after(() => lab.stop());
    const pair = (data, cookie) =>
      fetch(lab.origin + "/api/pair", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Origin: lab.origin,
          ...(cookie ? { Cookie: cookie } : {}),
        },
        body: JSON.stringify(data),
      });
    const challengeFile = join(lab.home, "challenge.txt");
    const gate = join(lab.home, "activation.txt");
    const activation = join(lab.home, "activation.png");
    for (const [action, member_id] of [
      ["reinvite", "xavier"],
      ["issue", "new_member"],
    ]) {
      const ticket = await lab.adminCall("app_invite", { action, member_id });
      const invite = new URL(ticket._meta.invitation_url).hash.slice(1);
      const remembered = await pair({ action: "remember", invite });
      assert.ok(remembered.ok);
      const cookie = remembered.headers.get("set-cookie").split(";")[0];
      const running = lab.run(lab.setup, ["--exercise-pair"]).then(
        () => 0,
        (e) => e.code || -1,
      );
      const challenge = await until(
        async () => existsSync(challengeFile) && (await readFile(challengeFile, "utf8")),
      );
      const approved = await pair({ action: "approve", challenge, member_id }, cookie);
      assert.ok(approved.ok);
      if (action === "reinvite") {
        await until(() => existsSync(activation));
        await writeFile(gate, "cancel");
        assert.equal(await running, 0);
        assert.ok(!existsSync(join(lab.state, "credentials.json")));
        assert.ok(!existsSync(join(lab.state, "updater", "resume.dat")));
        assert.ok((await lab.status()).old);
        assert.ok((await pair({ action: "remember", invite })).ok);
        for (const file of [activation, gate, challengeFile]) await unlink(file);
      } else {
        assert.equal(await running, 0);
        const status = await lab.status();
        assert.ok(status.active && status.old);
        assert.ok(!existsSync(activation));
        assert.ok(existsSync(join(lab.home, "installed.png")));
      }
    }
  },
);

test(
  "Windows: add a second device only after both confirmations and retain it across automatic updates",
  windows,
  async (t) => {
    const lab = await startXavierLab();
    t.after(() => lab.stop());
    const codeFile = join(lab.home, "device-code.txt");
    await writeFile(join(lab.home, "link-device.test"), "1");
    const running = lab.run(lab.setup, ["--exercise-pair"]).then(
      () => 0,
      (e) => e.code || -1,
    );
    const code = await until(
      async () => existsSync(codeFile) && (await readFile(codeFile, "utf8")),
    );
    assert.match(code, /^[0-9A-F]{10}$/);
    const devices = async (action = "list", extra = {}) =>
      (await lab.adminCall("app_devices", { action, ...extra }))._meta;
    const { request } = await devices("inspect", { code });
    assert.equal(request.platform, "Windows");
    assert.equal(
      (await devices("approve", { code, challenge: request.challenge })).devices.length,
      1,
    );
    await until(() => existsSync(join(lab.home, "link.png")));
    assert.equal((await devices()).devices.length, 1);
    assert.ok(!existsSync(join(lab.state, "credentials.json")));
    await writeFile(join(lab.home, "activation.txt"), "confirm");
    assert.equal(await running, 0);
    const fresh = await devices();
    assert.equal(fresh.devices.length, 2);
    const account = join(lab.state, "credentials.json");
    const before = await readFile(account);
    assert.ok((await lab.status()).active);
    await lab.login();
    assert.ok((await lab.status()).active);
    assert.ok(before.equals(await readFile(account)));
    assert.equal(
      (await devices("remove", { id: fresh.devices.find((d) => !d.current).id })).devices.length,
      1,
    );
    assert.equal((await lab.status()).active, false);
    if (process.env.COLIB_PREVIEW_DIR)
      for (const screen of ["device", "link", "welcome"])
        await copyFile(
          join(lab.home, screen + ".png"),
          join(process.env.COLIB_PREVIEW_DIR, screen + ".png"),
        );
  },
);
