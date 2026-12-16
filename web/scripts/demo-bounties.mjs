// npm run demo:bounties after building the panel. Keep the fake host outside
// the released MCP application. No server, credentials or remote content.
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { resolve, dirname } from "node:path";

const source = new URL("../dist/panel.html", import.meta.url);
const page = await readFile(new URL("bounty-demo.html", import.meta.url), "utf8");
const panel = await readFile(source, "utf8");
const path = resolve(process.argv[2] || "../out/CoLib-bounties.html");
await mkdir(dirname(path), { recursive: true });
await writeFile(
  path,
  page.replace('"__PANEL__"', () => JSON.stringify(panel).replaceAll("<", "\\u003c")),
);
console.log(path);
