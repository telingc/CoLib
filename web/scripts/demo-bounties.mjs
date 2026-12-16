// Run demo:bounties or demo:board after building the panel. Keep the fake host outside
// the released MCP application. No server, credentials or remote content.
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { resolve, dirname } from "node:path";

const source = new URL("../dist/panel.html", import.meta.url);
const board = process.argv[2] === "--board";
const template = board ? "board-demo.html" : "bounty-demo.html";
const filename = board ? "CoLib-board.html" : "CoLib-bounties.html";
const page = await readFile(new URL(template, import.meta.url), "utf8");
const panel = await readFile(source, "utf8");
const path = resolve(process.argv[board ? 3 : 2] || "../out/" + filename);
if (page.split('"__PANEL__"').length !== 2) throw new Error("Expected one panel placeholder");
await mkdir(dirname(path), { recursive: true });
await writeFile(
  path,
  page.replace('"__PANEL__"', () => JSON.stringify(panel).replaceAll("<", "\\u003c")),
);
console.log(path);
