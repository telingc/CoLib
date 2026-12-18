// The signed kit has to fit the 2 Mi UTF-16 limit of already-installed
// Windows launchers. The Python MCP resource decodes static bytes before
// serving them, so no script loader or file/network origin is needed.
import { readFileSync, writeFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  BookOpen,
  BookOpenText,
  NotebookPen,
  Map,
  Settings2,
  Bell,
  Search,
  PanelsTopLeft,
  MessagesSquare,
} from "lucide-react";

const html = readFileSync("../target/workbench/workbench.html");
writeFileSync("dist/workbench.gz.b64", gzipSync(html, { level: 9 }).toString("base64"));
const icons = {
  server: BookOpen,
  read: BookOpenText,
  locate: Search,
  notes: NotebookPen,
  dashboard: PanelsTopLeft,
  explore: Map,
  admin: Settings2,
  notifications: Bell,
  commit: MessagesSquare,
};
const lines = {};
for (const [name, component] of Object.entries(icons)) {
  lines[name] = {};
  for (const [theme, color] of [
    ["light", "#525866"],
    ["dark", "#ACB4C0"],
  ]) {
    lines[name][theme] = renderToStaticMarkup(
      createElement(component, { size: 20, strokeWidth: 1.75, color }),
    );
  }
}
writeFileSync("dist/tool-icons.json", JSON.stringify(lines, null, 2) + "\n");
