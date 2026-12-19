import type { App } from "@modelcontextprotocol/ext-apps";

export type Filter = "published" | "pending" | "withdrawn";
export type Operation = "publish" | "withdraw" | "restore";
export const labels = { published: "已发布", pending: "待确认", withdrawn: "已撤回" };
export const verbs = { publish: "发布", withdraw: "撤回", restore: "恢复发布" };

export interface Edition {
  root: string;
  title: string;
  path: string;
  version: number;
  kind: string;
  note_date: string;
  revised_on?: string;
  withdrawn_at?: string;
}

export interface Draft {
  id: string;
  title: string;
  status: string;
  operation: Operation;
  origin: "manual" | "agent";
  created: string;
  target: string;
  reason: string;
}

export type Publication = {
  id: string;
  state: "queued" | "writing" | "done" | "stopped";
  total: number;
  completed: number;
  message: string;
  pending: string[];
};

export function requestKey(prefix: string) {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return prefix + "-" + Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export interface Shelf {
  publication?: Publication | null;
  storage_scope?: string;
  published: Edition[];
  pending: Draft[];
  withdrawn: Edition[];
  max_bytes: number;
  today: string;
  clock: { rev: number; pending: number; available?: number };
}

export interface Page {
  slug: string;
  title: string;
  policy?: "keep" | "restore" | "hide" | "update" | "create";
  sources?: string[];
  contributors?: string[];
  reason?: string;
  backlinks?: string[];
}

export interface NoteDetail {
  latest: Edition;
  active: Edition;
  content: string;
  editions: Edition[];
  withdrawn: boolean;
  pages: Page[];
}

export interface RawInput {
  title: string;
  content: string;
  kind?: string;
  revision_of?: string;
  transcription_confirmed?: boolean;
  note_date?: string;
}

export interface WikiInput {
  slug: string;
  tags: string[];
  links: string[];
  sources: string[];
  citations: string[];
  base_sha?: string;
  allow_shrink?: boolean;
  markdown_body: string;
}

export interface Proposal {
  raw?: RawInput | null;
  wiki_updates?: WikiInput[];
}

export type Candidate = {
  id: string;
  title: string;
  reason: string;
  group: "pick" | "review" | "skip";
  date?: string;
};
export type NotebookEntry = {
  draft_id?: string;
  target?: string;
  edit?: Proposal;
  candidates?: Candidate[];
  pending?: boolean;
};

export function previewBody(wiki: WikiInput, impact: Review["impact"], viewer: string) {
  if (!impact.raw_path || !impact.note_date) return wiki.markdown_body;
  const citation = "[@" + viewer + ", " + impact.note_date + " · " + impact.raw_path + "]";
  return wiki.markdown_body.replaceAll("{{colib:raw-citation}}", () => citation);
}

export interface Review {
  draft: Draft;
  quota?: { remaining: number; next_in_seconds?: number | null };
  edit?: { ticket: string; feedback: string };
  previous?: { feedback: string; wiki_updates: WikiInput[] };
  guard: string;
  stale: boolean;
  warning?: string;
  before?: Record<string, string>;
  request?: Proposal;
  impact: {
    title: string;
    root?: string;
    raw_path?: string;
    raw_reused?: boolean;
    note_date?: string;
    version?: number;
    pages: Page[];
    editions?: Edition[];
  };
}

export interface Result {
  id: string;
  status: string;
  edit?: { ticket: string; feedback: string };
  root?: string;
  raw_path?: string;
  sync_pending?: boolean;
}

export const organizeNote =
  "为这篇笔记新建或补充中文 Wiki，保留个人观点、疑问和来源，按原文的详略整理。";

export function wikiHandoff(id: string, ticket: string) {
  return (
    "整理我的 CoLib 待确认笔记 " +
    id +
    "。用 notes(get) 核对 edit.ticket 为 " +
    ticket +
    "，按 edit.feedback 查重并整理 Wiki。用 notes(prepare, draft_id, edit_ticket, request={wiki_updates}) 返回建议，服务端沿用原稿。看板自动刷新，不另开页、不代发布。"
  );
}

export type Call = <T>(args: Record<string, unknown>) => Promise<T>;

export function notebookClient(app: App, viewer: string): Call {
  return async <T>(args: Record<string, unknown>) => {
    const res = await app.callServerTool(
      { name: "app_notes", arguments: { ...args, viewer_id: viewer } },
      { timeout: args.action === "confirm" ? 90000 : 24000 },
    );
    if (res.isError) {
      const msg = res.content?.[0];
      throw Error(msg?.type === "text" ? msg.text : "未能完成操作，请刷新后重试。");
    }
    if (!res._meta || res._meta.viewer_id !== viewer)
      throw Error("无法核对当前成员，请重新打开看板。");
    return res._meta as T;
  };
}

export function errorText(e: unknown) {
  return e instanceof Error ? e.message : "暂时无法读取笔记，请重试。";
}
