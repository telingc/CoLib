import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

const helper = fileURLToPath(new URL("../../src/client/review.py", import.meta.url));
const clean = new URL("../dist/review.html", import.meta.url);
const temp = mkdtempSync(join(tmpdir(), "colib-review-"));
const file = (name) => join(temp, name);
const draft = file("电势 · 草稿.md");
const pageOne = file("第 1 页 #.png");
const pageTwo = file("第 2 页.png");
const lines =
  "# 电势\n\n$V = q/r$\n\n> [!NOTE]\n> 请核对积分限。\n\n" +
  "![占位](https://blocked.example/one.png) [链接](https://blocked.example/)\n\n" +
  "</script><script>window.unexpected = 1</script>\n\n";
const mark = "⟦待核：第 2 页，正负号⟧";
const input = lines + "修正 " + mark + "\n";
const script = (...args) =>
  execFileSync(
    process.env.PYTHON || (process.platform === "win32" ? "python" : "python3"),
    [helper, "--state-dir", file("state"), "--draft", draft, ...args],
    { encoding: "utf8", stdio: "pipe" },
  );
let browser, seeded;
before(async () => {
  browser = await chromium.launch(
    process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" },
  );
  // Screenshots of synthetic test input. No real member originals are read.
  const original = await browser.newPage({ viewport: { width: 760, height: 970 } });
  for (const [index, path] of [pageOne, pageTwo].entries()) {
    await original.setContent(
      '<body style="padding:68px;font:28px/2 serif"><small>示例 · ' +
        (index + 1) +
        "</small><h3>电势与电场</h3><p>V = − ∫ E · dl</p><p>E = − ∇V</p><hr/><p>积分方向取从参考点到场点。</p></body>",
    );
    await original.screenshot({ path });
  }
  await original.pdf({ path: file("演算.pdf") });
  await original.close();
  writeFileSync(draft, input);
  seeded = JSON.parse(script("--source", pageOne, "--source", pageTwo)).review;
});
after(async () => {
  await browser?.close();
  rmSync(temp, { recursive: true, force: true });
});
async function open(t, url, width = 1120) {
  const page = await browser.newPage({
    viewport: { width, height: 800 },
    colorScheme: width < 600 ? "dark" : "light",
  });
  const issues = [];
  page.setDefaultTimeout(4200);
  page.on("request", (r) => {
    if (/^https?:/.test(r.url())) issues.push(r.url());
  });
  page.on("pageerror", (e) => issues.push(e.message));
  t.after(async () => {
    await page.close();
    assert.deepEqual(issues, []);
  });
  await page.goto(url.href);
  await page.getByRole("heading", { name: "手写核对" }).waitFor();
  return page;
}
async function capture(page, name) {
  if (process.env.COLIB_REVIEW_SHOTS)
    await page.screenshot({ path: join(process.env.COLIB_REVIEW_SHOTS, name + ".png") });
}
async function download(page, name) {
  const [item] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("button", { name }).click(),
  ]);
  return { name: item.suggestedFilename(), body: readFileSync(await item.path(), "utf8") };
}
test("Local seeded review jumps to the right photo, safely previews math, and saves the exact verified draft", async (t) => {
  const page = await open(t, pathToFileURL(seeded));
  const editor = page.getByLabel("编辑转写稿");
  const save = page.getByRole("button", { name: "保存已核稿" });
  assert.equal(await editor.inputValue(), input);
  assert.equal(await save.isEnabled(), false);
  assert.equal(await page.evaluate(() => window.unexpected), undefined);
  await page.getByRole("button", { name: "预览" }).click();
  await page.locator("math").first().waitFor();
  assert.equal(await page.locator("a").count(), 0);
  await page.getByRole("button", { name: /待核 1 处/ }).click();
  assert.equal(
    await editor.evaluate((el) => el.value.slice(el.selectionStart, el.selectionEnd)),
    mark,
  );
  const image = page.getByRole("img", { name: "第 2 页.png" });
  await image.waitFor();
  await page.waitForFunction(() => document.querySelector("img")?.naturalWidth > 0);
  const size = await image.boundingBox();
  assert.ok(size.width > 240 && size.height > size.width);
  await capture(page, "review-wide");
  await page.getByRole("button", { name: "放大" }).click();
  assert.ok((await image.boundingBox()).width > size.width);
  await page.getByRole("button", { name: "顺时针旋转" }).click();
  const turned = await image.boundingBox();
  assert.ok(turned.width > turned.height);
  await page.getByRole("button", { name: "适合窗口" }).click();
  const raw = await download(page, "另存草稿");
  assert.equal(raw.body, input);
  assert.match(raw.name, /-草稿\.md$/);
  const verified = input.replace(mark, "−");
  await editor.fill(verified);
  const check = page.getByLabel("我已逐页核对");
  await check.check();
  assert.ok(await save.isEnabled());
  await editor.fill(verified + "补记");
  assert.equal(await check.isChecked(), false);
  assert.equal(await save.isEnabled(), false);
  await check.check();
  const result = await download(page, "保存已核稿");
  assert.match(result.name, /-已核对\.md$/);
  assert.equal(result.body, verified + "补记");
  assert.equal(readFileSync(draft, "utf8"), input);
  assert.deepEqual(readdirSync(file("state/reviews")), [seeded.split(/[\\/]/).pop()]);
});
test("Standalone page works on narrow dark screens, handles mixed files and retains edits when replacement is cancelled", async (t) => {
  const page = await open(t, clean, 320);
  const editor = page.getByLabel("编辑转写稿");
  await page.getByLabel("转写文件").setInputFiles(draft);
  await page.getByLabel("原件文件").setInputFiles([pageTwo, pageOne]);
  await page.getByRole("img", { name: "第 1 页 #.png" }).waitFor();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await capture(page, "review-mobile");
  await editor.fill("自己的修改 ⟦待核：未闭合");
  await page.getByRole("button", { name: /待核 1 处/ }).waitFor();
  page.once("dialog", (d) => d.dismiss());
  await page.getByLabel("转写文件").setInputFiles(draft);
  assert.equal(await editor.inputValue(), "自己的修改 ⟦待核：未闭合");
  await page
    .getByLabel("原件文件")
    .setInputFiles({ name: "bad.html", mimeType: "text/html", buffer: Buffer.from("unsafe") });
  await page.getByText(/请选择一份 Markdown/).waitFor();
  await page.getByLabel("原件文件").setInputFiles(file("演算.pdf"));
  await page.locator("object[type='application/pdf']").waitFor({ state: "attached" });
  assert.equal(await editor.inputValue(), "自己的修改 ⟦待核：未闭合");
});
test("Invalid seeds, remote image paths, and unintended input types cannot be used", async (t) => {
  for (const location of [
    "https://blocked.example/n.png",
    "file://remote/share/n.png",
    "file:////remote/share/n.png",
  ]) {
    const seed = Buffer.from(
      JSON.stringify({ name: "notes.md", draft: input, sources: [location] }),
    ).toString("base64");
    const bad = file("invalid.html");
    writeFileSync(bad, readFileSync(clean, "utf8").replace("__COLIB_REVIEW__", seed));
    const page = await open(t, pathToFileURL(bad));
    await page.getByText(/无法读取本地核对页/).waitFor();
    assert.equal(await page.locator("img").count(), 0);
  }
  assert.throws(() => script("--source", draft));
  assert.throws(() => script("--source", "//remote/share/n.png"));
  assert.throws(() => script("--source", file("演算.pdf"), "--source", pageTwo));
  assert.throws(() => script("--source", file("missing.png")));
});
