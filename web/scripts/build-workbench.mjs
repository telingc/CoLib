import { writeFileSync } from "node:fs";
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
