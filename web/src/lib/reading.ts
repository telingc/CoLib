import type { Element, Root, ElementContent } from "hast";

const kinds = {
  note: "笔记",
  info: "说明",
  tip: "提示",
  important: "重点",
  warning: "注意",
  caution: "警告",
  example: "示例",
  question: "问题",
  abstract: "摘要",
  success: "结论",
  quote: "引文",
  danger: "危险",
  todo: "待办",
};

// Operate on parsed quotations only. Literal [!NOTE] in code, headings,
// formulas, examples and unrelated Markdown never creates a disclosure.
function decorate(quote: Element) {
  const first = quote.children.find((c) => c.type === "element");
  const marker = first?.children[0];
  if (first?.tagName !== "p" || marker?.type !== "text") return;
  const match = /^\[!([a-z]+)\]([+-])?[ \t]*/i.exec(marker.value);
  const kind = match?.[1].toLowerCase();
  if (!match || !kind || !Object.hasOwn(kinds, kind)) return;
  marker.value = marker.value.slice(match[0].length);
  const title: ElementContent[] = [];
  while (first.children.length) {
    const child = first.children.shift()!;
    if (child.type === "element" && child.tagName === "br") break;
    if (child.type !== "text") {
      title.push(child);
      continue;
    }
    const line = child.value.indexOf("\n");
    const part = line < 0 ? child.value : child.value.slice(0, line);
    if (part.trim()) title.push({ type: "text", value: part });
    if (line !== -1) {
      if (child.value.length > line + 1)
        first.children.unshift({ type: "text", value: child.value.slice(line + 1) });
      break;
    }
  }
  if (!first.children.length) quote.children.splice(quote.children.indexOf(first), 1);
  const fold = match[2];
  quote.tagName = fold ? "details" : "aside";
  quote.properties = {
    className: ["note-callout"],
    dataCallout: kind,
    ...(fold === "+" ? { open: true } : {}),
  };
  quote.children.unshift({
    type: "element",
    tagName: fold ? "summary" : "div",
    properties: { className: ["callout-label"] },
    children: title.length ? title : [{ type: "text", value: kinds[kind as keyof typeof kinds] }],
  });
}

export function readingBlocks() {
  return (root: Root) => {
    const walk = (el: Root | Element) => {
      for (const child of el.children) {
        if (child.type !== "element") continue;
        if (child.tagName === "blockquote") decorate(child);
        if (!["pre", "code", "math"].includes(child.tagName)) walk(child);
      }
    };
    walk(root);
  };
}
