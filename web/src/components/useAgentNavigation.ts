import { useEffect, useLayoutEffect, useRef } from "react";

const views = [
  "overview",
  "global",
  "pixel",
  "library",
  "bounties",
  "note",
  "raw",
  "pdf",
  "notebook",
] as const;
export interface Destination {
  view: (typeof views)[number];
  target?: string;
  draft_id?: string;
  focus_slug?: string;
  book_slug?: string;
  bounty_id?: string;
  page?: number;
  query?: string;
}
const name = "show_colib";
const description =
  "按用户要求在当前 CoLib 标签页展示内容。可定位概念、切换地图、查看笔记或原稿、定位我的笔记或待确认的 draft_id、打开馆藏、指定 PDF 页或悬赏详情。只导航，不改变库或消息已读状态。";
const inputSchema = {
  type: "object",
  required: ["view"],
  additionalProperties: false,
  properties: {
    view: { type: "string", enum: views },
    target: { type: "string", description: "Wiki slug、Wiki 路径或 raw 原稿路径" },
    query: { type: "string", description: "馆藏或悬赏关键词" },
    draft_id: { type: "string", description: "仅用于 notebook 的本人待确认项" },
    focus_slug: { type: "string", description: "图谱或探索地图的节点 slug" },
    bounty_id: { type: "string" },
    book_slug: { type: "string" },
    page: { type: "integer", minimum: 1 },
  },
};
interface Registry {
  registerTool?: (
    tool: Record<string, unknown>,
    options?: { signal: AbortSignal },
  ) => void | Promise<void>;
  unregisterTool?: (name: string) => void;
}

export function hasOpenEditor() {
  return !!document.querySelector(
    "dialog[open], [data-colib-draft], [data-note-menu], [data-colib-pending]",
  );
}

// The registration is scoped to this expanded tab. No bearer tokens, write
// tools, private note bodies or inbox contents are exposed through WebMCP.
export function useAgentNavigation(
  enabled: boolean,
  show: (dest: Destination) => Promise<boolean>,
) {
  const route = useRef(show);
  useLayoutEffect(() => {
    route.current = show;
  });
  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    let registry: Registry | undefined;
    try {
      const doc = (document as Document & { modelContext?: Registry }).modelContext;
      const nav = (navigator as Navigator & { modelContext?: Registry }).modelContext;
      const legacy = doc?.registerTool ? doc : nav?.registerTool ? nav : undefined;
      registry = legacy ?? (window as Window & { toolManager?: Registry }).toolManager;
      if (!registry?.registerTool) return;
      const execute = async (dest: Destination) => {
        let text: string,
          ok = false;
        if (controller.signal.aborted || !views.includes(dest?.view)) text = "展示请求无效";
        else if (document.querySelector("[data-agent-paused]"))
          text = "成员已暂停跟随 Agent，请保留当前页面。";
        else if (hasOpenEditor()) text = "当前有编辑或确认窗口，请等成员完成操作后再展示。";
        else {
          try {
            ok = await route.current(dest);
          } catch {
            /* Do not forward internal errors into the conversation. */
          }
          text = ok ? "已在当前 CoLib 标签页展示" : "未切换页面，请核对目标或稍后重试";
        }
        return legacy ? { content: [{ type: "text", text }], isError: !ok } : { ok, text };
      };
      const tool = legacy
        ? { name, description, inputSchema, execute, annotations: { readOnlyHint: true } }
        : {
            name,
            execute,
            naturalLanguageProperties: {
              description,
              inputSchema,
              outputSchema: {
                type: "object",
                properties: { ok: { type: "boolean" }, text: { type: "string" } },
              },
            },
          };
      const registration = registry.registerTool(tool, { signal: controller.signal });
      void registration?.catch(() => {});
    } catch {
      // Hosts without the extension continue using dashboard and explore.
      return;
    }
    return () => {
      controller.abort();
      try {
        registry?.unregisterTool?.(name);
      } catch {
        /* signal already removed it */
      }
    };
  }, [enabled]);
}
