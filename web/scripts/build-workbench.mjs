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
  Settings2,
  Bell,
  Search,
  MessagesSquare,
} from "lucide-react";

const html = readFileSync("../target/workbench/workbench.html");
writeFileSync("dist/workbench.gz.b64", gzipSync(html, { level: 9 }).toString("base64"));
const icons = {
  server: BookOpen,
  read: BookOpenText,
  locate: Search,
  notes: NotebookPen,
  dashboard: BookOpen,
  explore: BookOpen,
  admin: Settings2,
  notifications: Bell,
  commit: MessagesSquare,
};
const lines = {};
for (const [name, component] of Object.entries(icons)) {
  lines[name] = {};
  // Match the contrast of host controls at their actual placement.
  const entry = name === "dashboard" || name === "explore";
  const light = name === "explore" ? "#474849" : entry ? "#797B7D" : "#8E8F90";
  for (const [theme, color] of [
    ["light", light],
    ["dark", entry ? "#D0D0D0" : "#A0A0A0"],
  ]) {
    lines[name][theme] = renderToStaticMarkup(
      createElement(component, { size: 20, strokeWidth: entry ? 1.7 : 1.55, color }),
    );
  }
}
writeFileSync("dist/tool-icons.json", JSON.stringify(lines, null, 2) + "\n");
