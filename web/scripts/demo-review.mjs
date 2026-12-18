// Generate a portable practice page from synthetic notes. No member or server.
import { execFileSync } from "node:child_process";
import { copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const helper = fileURLToPath(new URL("../../src/client/review.py", import.meta.url));
const output = resolve(process.argv[2] || "../out/guides/CoLib-handwriting-example.html");
const sample = [
  [
    "先判断方向",
    "正点电荷在原点。取无穷远为零势点，考察径向电场。",
    "E<sub>r</sub> = kq / r²",
    "q > 0 时，电场沿半径向外。",
  ],
  [
    "从电场到电势",
    "沿半径从无穷远走到 r，积分方向与电场相反。",
    "V(r) = − <math><msubsup><mo>∫</mo><mi>∞</mi><mi>r</mi></msubsup></math> E<sub>r</sub> dr",
    "电势差定义中的负号不能丢。",
  ],
  [
    "微分验算",
    "令 k = 1 / (4πε₀)，计算得到 V(r) = kq / r。",
    "−dV / dr = kq / r²",
    "方向与幂次都和第 1 页一致。",
  ],
];
const notes = [
  "# 电势与电场",
  "",
  "> [!NOTE]",
  "> 这是一份模拟转写稿。点转写稿下方的「待核」，对照原件改好两处标记。",
  "",
  "## 1. 先判断方向",
  "取 $q>0$，电场沿半径向外，$E_r=kq/r^2$。",
  "",
  "## 2. 从电场到电势",
  "$$V(r)=⟦待核：第 2 页，积分前的正负号⟧\\int_{\\infty}^{r} E_r\\,dr$$",
  "",
  "## 3. 微分验算",
  "$$-\\frac{dV}{dr}=\\frac{kq}{r^{⟦待核：第 3 页，分母的幂次⟧}}$$",
  "",
].join("\n");

const folder = await mkdtemp(join(tmpdir(), "colib-paper-"));
let browser;
try {
  browser = await chromium.launch(
    process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" },
  );
  const page = await browser.newPage();
  await page.setContent(`<!doctype html><html lang="zh-CN"><meta charset="UTF-8">
    <style>
    @page{size:540px 620px;margin:0}*{box-sizing:border-box}body{margin:0;color:#273747;font:18px/1.9 "Microsoft YaHei",sans-serif}
    section{height:620px;padding:48px 46px;break-after:page;background:repeating-linear-gradient(#fbfbf9 0 33px,#e8edf0 33px 34px)}
    section:last-child{break-after:auto}small{color:#607280}b{float:right;color:#3b6d7c;font-variant-numeric:tabular-nums}
    h2{margin:36px 0 22px;font-size:27px}p{margin:0}div{margin:38px 0;padding:19px;background:#eaf0f3;border-radius:10px;
    font:italic 29px/1.5 Georgia,serif;text-align:center;color:#133d62}
    </style><body>${sample
      .map(
        ([title, lead, equation, check], i) =>
          `<section><small>静电学 · 模拟原件</small><b>0${i + 1} / 03</b><h2>${title}</h2><p>${lead}</p><div>${equation}</div><p>${check}</p></section>`,
      )
      .join("")}</body></html>`);
  const pdf = join(folder, "电势与电场 · 模拟原件.pdf");
  await page.pdf({ path: pdf, preferCSSPageSize: true, printBackground: true });
  const draft = join(folder, "电势与电场-草稿.md");
  await writeFile(draft, notes);
  const python = process.env.PYTHON || (process.platform === "win32" ? "python" : "python3");
  const { review } = JSON.parse(
    execFileSync(
      python,
      ["-B", helper, "--draft", draft, "--source", pdf, "--embed-pdf", "--state-dir", folder],
      { encoding: "utf8" },
    ),
  );
  await mkdir(dirname(output), { recursive: true });
  await copyFile(review, output);
  console.log(output);
} finally {
  await browser?.close();
  if (dirname(resolve(folder)) === resolve(tmpdir()))
    await rm(folder, { recursive: true, force: true });
}
