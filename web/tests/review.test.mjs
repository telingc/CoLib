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
  await original.setContent(
    [1, 2, 3]
      .map(
        (p) =>
          '<section style="page-break-after:always;padding:60px;font:28px Georgia"><h2>' +
          "Field · " +
          p +
          "</h2><p>V = − ∫ E · dl</p><p>E = − ∇V</p></section>",
      )
      .join(""),
  );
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
async function assertProofMarkSelected(page, editor) {
  // nextDoubt selects after the preview has switched back to edit mode on
  // the next animation frame. A completed Playwright click can precede it.
  await page.waitForFunction(() => {
    const el = document.activeElement;
    return el instanceof HTMLTextAreaElement && el.selectionEnd > el.selectionStart;
  });
  assert.equal(
    await editor.evaluate((el) => el.value.slice(el.selectionStart, el.selectionEnd)),
    mark,
  );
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
  await assertProofMarkSelected(page, editor);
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
  await page.getByRole("img", { name: "演算.pdf · 第 1 页" }).waitFor();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.equal(await editor.inputValue(), "自己的修改 ⟦待核：未闭合");
});
test("PDFs stay local and proof marks move the visible canvas without resetting zoom", async (t) => {
  const pdf = file("演算.pdf");
  const originalBytes = readFileSync(pdf);
  const selected = JSON.parse(script("--source", pdf));
  const embedded = JSON.parse(script("--source", pdf, "--embed-pdf"));
  assert.equal(selected.includes_pdf, false);
  assert.equal(embedded.includes_pdf, true);
  assert.equal(embedded.uploaded, false);
  assert.notEqual(selected.review, embedded.review);
  const contents = readFileSync(embedded.review, "utf8");
  const match = /name="colib-review"\s+content="([^"]+)"/.exec(contents);
  const seed = JSON.parse(Buffer.from(match[1], "base64").toString("utf8"));
  assert.deepEqual(seed.sources, []);
  assert.equal(seed.pdf.name, "演算.pdf");
  assert.deepEqual(Buffer.from(seed.pdf.data, "base64"), originalBytes);
  for (const { review, includes_pdf } of [selected, embedded]) {
    const page = await open(t, pathToFileURL(review));
    if (!includes_pdf) {
      await page.getByRole("button", { name: "选择本机 PDF" }).waitFor();
      assert.equal(await page.locator("canvas").count(), 0);
      await page.getByLabel("原件文件").setInputFiles(pdf);
    }
    const current = (number) =>
      page.locator('[data-pdf-page="' + number + '"][aria-current="page"] canvas').waitFor();
    await current(1);
    const editor = page.getByLabel("编辑转写稿");
    const select = page.getByRole("button", { name: /待核 1 处/ });
    await select.click();
    await current(2);
    await assertProofMarkSelected(page, editor);
    assert.equal(await page.getByLabel("页码", { exact: true }).inputValue(), "2");
    await capture(page, includes_pdf ? "review-embedded" : "review-manual");
    await page.getByRole("button", { name: "放大", exact: true }).click();
    const width = () => page.locator('[data-pdf-page="2"]').evaluate((e) => e.clientWidth);
    const zoomed = await width();
    await page.getByRole("button", { name: "下一页", exact: true }).click();
    await current(3);
    await select.click();
    await current(2);
    assert.equal(await width(), zoomed);
    await editor.fill("⟦待核：第 9 页，符号⟧");
    await select.click();
    await page.getByRole("alert").filter({ hasText: "原件共 3 页" }).waitFor();
    assert.equal(await page.evaluate(() => localStorage.length), 0);
    assert.equal(await page.locator("iframe,object,embed").count(), 0);
  }
  assert.deepEqual(readFileSync(pdf), originalBytes);
});

test("Large scans read only requested local file ranges and release them on replacement", async (t) => {
  // A real cross-reference table lets the reader skip an unrelated binary
  // stream. Whitespace padding gets tokenized and cannot prove lazy access.
  const pad = Buffer.alloc(8 << 20, 48);
  const large = file("整本笔记.pdf");
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] >>",
    ...Array(3).fill("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 570] /Contents 6 0 R >>"),
    "<< /Length 16 >>\nstream\n10 10 40 40 re f\nendstream",
    Buffer.concat([
      Buffer.from("<< /Type /EmbeddedFile /Length " + pad.length + " >>\nstream\n"),
      pad,
      Buffer.from("\nendstream"),
    ]),
  ];
  const chunks = [Buffer.from("%PDF-1.7\n")];
  const entries = ["0000000000 65535 f \n"];
  let offset = chunks[0].length;
  for (const [i, content] of objects.entries()) {
    entries.push(String(offset).padStart(10, "0") + " 00000 n \n");
    const next = Buffer.concat([
      Buffer.from(i + 1 + " 0 obj\n"),
      Buffer.from(content),
      Buffer.from("\nendobj\n"),
    ]);
    chunks.push(next);
    offset += next.length;
  }
  chunks.push(
    Buffer.from(
      "xref\n0 8\n" +
        entries.join("") +
        "trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n" +
        offset +
        "\n%%EOF\n",
    ),
  );
  writeFileSync(large, Buffer.concat(chunks));
  const page = await open(t, clean);
  await page.evaluate(() => {
    window.readSizes = [];
    const read = Blob.prototype.arrayBuffer;
    Blob.prototype.arrayBuffer = function () {
      window.readSizes.push(this.size);
      return read.call(this);
    };
  });
  await page.getByLabel("原件文件").setInputFiles(large);
  await page.getByRole("img", { name: "整本笔记.pdf · 第 1 页" }).waitFor();
  await page.getByLabel("页码", { exact: true }).fill("3");
  await page.getByLabel("页码", { exact: true }).press("Enter");
  await page.locator('[data-pdf-page="3"][aria-current="page"] canvas').waitFor();
  const sizes = await page.evaluate(() => window.readSizes);
  assert.ok(sizes.length >= 2 && sizes.reduce((a, b) => a + b, 0) < pad.length / 2, sizes.join());
  await page.getByLabel("原件文件").setInputFiles(pageOne);
  await page.getByRole("img", { name: "第 1 页 #.png" }).waitFor();
  assert.equal(await page.locator("canvas").count(), 0);
});
test("Bad PDF input leaves the draft untouched and local copies require explicit selection", async (t) => {
  const bad = file("broken.pdf");
  writeFileSync(bad, "not a PDF");
  const page = await open(t, clean);
  const editor = page.getByLabel("编辑转写稿");
  await editor.fill("保留这段手写内容。");
  await page.getByLabel("原件文件").setInputFiles(bad);
  await page.getByRole("alert").filter({ hasText: "无法读取这份 PDF" }).waitFor();
  assert.equal(await editor.inputValue(), "保留这段手写内容。");
  assert.throws(() => script("--source", bad, "--embed-pdf"));
  assert.throws(() => script("--source", pageOne, "--embed-pdf"));
  const huge = file("large.pdf");
  writeFileSync(huge, Buffer.concat([Buffer.from("%PDF-"), Buffer.alloc(16 << 20)]));
  assert.throws(() => script("--source", huge, "--embed-pdf"));
  assert.equal(JSON.parse(script("--source", huge)).includes_pdf, false);
});

test("Browsers without local decompression get a readable fallback and no remote requests", async (t) => {
  const page = await browser.newPage();
  t.after(() => page.close());
  const issues = [];
  page.on("request", (r) => {
    if (/^https?:/.test(r.url())) issues.push(r.url());
  });
  page.on("pageerror", (e) => issues.push(e.message));
  await page.addInitScript(() => {
    window.DecompressionStream = undefined;
  });
  await page.goto(pathToFileURL(seeded).href);
  await page.getByText(/无法展开本机核对页/).waitFor({ timeout: 4200 });
  assert.equal(await page.locator("img, canvas, textarea").count(), 0);
  assert.deepEqual(issues, []);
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
