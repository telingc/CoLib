import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import {
  ArrowLeft,
  ChevronRight,
  FilePenLine,
  History,
  LockKeyhole,
  MousePointer2,
  NotebookPen,
  NotebookText,
  Plus,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { Button } from "../ui/button";
import { Editor } from "./Editor";
import { usePublication, inFlight } from "./BatchReview";
import { NoteDetailPane } from "./NoteDetailPane";
import { ReviewPane } from "./ReviewPane";
import {
  errorText,
  labels,
  notebookClient,
  wikiHandoff,
  type Call,
  verbs,
  type Draft,
  type Filter,
  type NoteDetail,
  type Proposal,
  type Result,
  type Review,
  type Shelf,
} from "./types";
import "./notebook.css";

import type { NotebookEntry } from "./types";
type Selection = { kind: "draft" | "note"; key: string };

import { useLayoutEffect, type ReactNode } from "react";
import { BookOpen, Ellipsis, Laptop, Settings2, Undo2 } from "lucide-react";
import { readInput, clearInput } from "./recovery";

// Local-source access stays with the local MCP bridge. Both hosts render the
// same shell, list controls, private review and publication status.
export interface LocalPane {
  busy: boolean;
  visible: boolean;
  offline: boolean;
  skipped: boolean;
  count: number;
  skipCount: number;
  ready: number;
  // The local bridge reports state. Navigation never initiates a scan or chat turn.
  unfinished: boolean;
  hasSelection: boolean;
  hold: boolean;
  detailOpen: boolean;
  query: string;
  search: (text: string) => void;
  activate: (skipped: boolean) => void;
  leave: () => void;
  back: () => void;
  preferences: () => void;
  alert: ReactNode;
  list: ReactNode;
  preview: ReactNode;
  actions: ReactNode;
  task: ReactNode;
  dialogs: ReactNode;
}

interface Props {
  disconnected?: boolean;
  local?: LocalPane;
  app?: App;
  localReview?: Call;
  viewer: string;
  initial?: NotebookEntry;
  privateRev?: number;
  sharedRev?: number;
  followAgent: boolean;
  toggleFollow: () => void;
  refresh: () => void;
  goHome: () => void;
  onPage: (slug: string) => void;
  ask: (text: string) => void;
}

const blank = {
  published: "你还没有发布过笔记",
  pending: "没有待确认的笔记",
  withdrawn: "撤回后的笔记会保留在这里",
};

function draftCaption(d: Draft) {
  return (d.origin === "agent" ? "Agent 建议" : "本人操作") + " · " + verbs[d.operation];
}

export function NotebookView({
  disconnected,
  app,
  local,
  localReview,
  viewer,
  initial,
  privateRev,
  sharedRev,
  followAgent,
  toggleFollow,
  goHome,
  refresh,
  ask,
  onPage,
}: Props) {
  const call = useMemo(
    () => localReview ?? notebookClient(app!, viewer),
    [app, viewer, localReview],
  );
  const [shelf, setShelf] = useState<Shelf>();
  const [filter, setFilter] = useState<Filter>(
    initial?.draft_id || initial?.pending ? "pending" : "published",
  );
  const [selection, select] = useState<Selection | undefined>(
    initial?.draft_id
      ? { kind: "draft", key: initial.draft_id }
      : initial?.target
        ? { kind: "note", key: initial.target }
        : undefined,
  );
  const [query, setQuery] = useState("");
  const [editor, setEditor] = useState<Proposal | undefined>(initial?.edit);
  const [toolbar, setToolbar] = useState<HTMLElement | null>(null);
  const [review, setReview] = useState<Review>();
  const remembered = useRef<Partial<Record<Filter, Selection>>>({});
  const first = useRef(
    !local && !initial?.draft_id && !initial?.target && !initial?.edit && !initial?.pending,
  );
  const [note, setNote] = useState<NoteDetail>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [toast, setToast] = useState("");
  const [loadError, setLoadError] = useState("");
  const queries = useRef<Partial<Record<Filter, string>>>({});
  const [reload, bump] = useState(0);
  const running = useRef(false);
  const mutation = useRef(0);
  const focus = useRef<HTMLDivElement>(null);

  // A slow Git operation can take longer than a progress tick. Keep the
  // in-flight read and coalesce intervening refreshes into one trailing read.
  const readingShelf = useRef(false);
  const pendingRefresh = useRef(false);
  const retry = useCallback(() => {
    if (readingShelf.current) pendingRefresh.current = true;
    else bump((n) => n + 1);
  }, []);
  const synced = useRef({ privateRev, sharedRev });
  // A private clock is delivered by the existing app_sync poll. Avoid both a
  // second timer and a re-read for every unrelated notification.
  useEffect(() => {
    const old = synced.current;
    synced.current = { privateRev, sharedRev };
    if (
      (old.privateRev !== undefined && old.privateRev !== privateRev) ||
      (old.sharedRev !== undefined && old.sharedRev !== sharedRev)
    )
      retry();
  }, [privateRev, sharedRev, retry]);

  useEffect(() => {
    if (local?.offline) return;
    let active = true;
    readingShelf.current = true;
    pendingRefresh.current = false;
    void call<Shelf>({ action: "list" })
      .then((data) => {
        if (!active) return;
        setLoadError("");
        if (first.current) {
          first.current = false;
          if (data.pending.length || data.publication) setFilter("pending");
        }
        setShelf(data);
      })
      .catch((e) => {
        if (active) setLoadError(errorText(e));
      })
      .finally(() => {
        if (!active) return;
        readingShelf.current = false;
        if (pendingRefresh.current) retry();
      });
    return () => {
      active = false;
      readingShelf.current = false;
    };
  }, [call, reload, local?.offline, retry]);

  useEffect(() => {
    if (!selection || editor) return;
    let active = true;
    const { key, kind } = selection;
    const revision = mutation.current;
    setError("");
    const load = async () => {
      if (kind === "draft") {
        let data: Review;
        try {
          data = await call<Review>({ action: "get", draft_id: key });
        } catch (err) {
          if (!active || revision !== mutation.current) return;
          const status = await call<{ status: string; result?: { replacement?: string } }>({
            action: "status",
            draft_id: key,
          });
          if (status.status === "confirmed" || status.status === "discarded") {
            if (active && revision === mutation.current) {
              setReview(undefined);
              select(undefined);
              retry();
            }
            return;
          }
          if (status.status !== "replaced" || !status.result?.replacement) throw err;
          if (active && revision === mutation.current) {
            setReview(undefined);
            select({ kind, key: status.result.replacement });
            retry();
          }
          return;
        }
        if (!active || revision !== mutation.current) return;
        setReview(data);
      } else {
        const data = await call<NoteDetail>({ action: "get", target: key });
        if (!active || revision !== mutation.current) return;
        setNote(data);
        setFilter(data.withdrawn ? "withdrawn" : "published");
      }
    };
    void load().catch((e) => {
      if (!active || revision !== mutation.current) return;
      setReview(undefined);
      setNote(undefined);
      setError(errorText(e));
    });
    return () => {
      active = false;
    };
  }, [call, selection, reload, editor, retry]);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(""), 4300);
    return () => window.clearTimeout(timer);
  }, [toast]);

  function show(next?: Selection) {
    setToast("");
    setReview(undefined);
    setNote(undefined);
    setError("");
    select(next);
    setEditor(undefined);
    if (next) requestAnimationFrame(() => focus.current?.focus({ preventScroll: true }));
  }
  function tab(value: Filter) {
    if (selection) remembered.current[filter] = selection;
    show();
    queries.current[filter] = query;
    setQuery(queries.current[value] ?? "");
    setFilter(value);
  }

  async function run(task: () => Promise<void>) {
    if (running.current) return;
    running.current = true;
    mutation.current++;
    setError("");
    setToast("");
    setBusy(true);
    try {
      await task();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      running.current = false;
    }
  }

  function prepare(req?: Proposal, requestId?: string) {
    void run(async () => {
      const input = req
        ? {
            operation: "publish",
            request_id: requestId,
            request: req,
            reason: review?.draft.reason,
            ...(review && { draft_id: review.draft.id, guard: review.guard }),
          }
        : { operation: note?.withdrawn ? "restore" : "withdraw", target: note?.latest.path };
      const created = await call<Result>({ action: "prepare", ...input });
      if (requestId) clearInput(shelf?.storage_scope, requestId);
      if (local?.visible) local.leave();
      first.current = false;
      setFilter("pending");
      setQuery("");
      show({ kind: "draft", key: created.id });
      retry();
      if (created.edit?.ticket) ask(wikiHandoff(created.id, created.edit.ticket));
    });
  }
  function decide(action: "confirm" | "discard") {
    if (!review) return;
    const { draft, guard } = review;
    void run(async () => {
      const out = await call<Result>({ action, draft_id: draft.id, guard });
      setShelf((old) => old && { ...old, pending: old.pending.filter((d) => d.id !== draft.id) });
      if (action === "discard") {
        if (draft.operation === "publish") {
          show();
          setToast("已取消投稿");
        } else {
          const cancelWithdraw = draft.operation === "withdraw";
          setFilter(cancelWithdraw ? "published" : "withdrawn");
          setQuery("");
          show({ kind: "note", key: review.impact.raw_path ?? draft.target });
          setToast(
            cancelWithdraw ? "已取消撤回，笔记仍在共享库。" : "已取消恢复，笔记仍在已撤回列表。",
          );
        }
      } else {
        setFilter(draft.operation === "withdraw" ? "withdrawn" : "published");
        setQuery("");
        const path = out.raw_path ?? review.impact.raw_path;
        show(path ? { kind: "note", key: path } : undefined);
        setToast(
          out.sync_pending
            ? "已保存在服务器，Git 远端同步待重试。"
            : draft.operation === "withdraw"
              ? "已撤回，可在「已撤回」中恢复。"
              : draft.operation === "restore"
                ? "已恢复发布"
                : "已发布到共学库",
        );
        refresh();
      }
      retry();
    });
  }
  function requestEdit(feedback: string) {
    if (!review) return;
    void run(async () => {
      const id = review.draft.id;
      const { ticket } = await call<{ ticket: string }>({
        action: "request_edit",
        draft_id: id,
        guard: review.guard,
        feedback,
      });
      setReview({ ...review, edit: { ticket, feedback } });
      retry();
      ask(wikiHandoff(id, ticket));
    });
  }
  const rows =
    shelf?.[filter].filter((item) => {
      const q = query.trim().toLowerCase();
      return (
        !q ||
        item.title.toLowerCase().includes(q) ||
        ("path" in item && item.path.toLowerCase().includes(q))
      );
    }) ?? [];
  const here = !!local?.visible && !editor;
  const skipped = here && local?.skipped;
  const shownFilter = here ? (skipped ? "skipped" : "local") : filter;
  const searchText = here ? local!.query : query;
  const list = useRef<HTMLElement>(null);
  const menu = useRef<HTMLDetailsElement>(null);
  const positions = useRef<Record<string, number>>({});

  useLayoutEffect(() => {
    const el = list.current?.querySelector(".nb-rows");
    if (!el) return;

    el.scrollTop = positions.current[shownFilter] ?? 0;
    const remember = () => {
      positions.current[shownFilter] = el.scrollTop;
    };
    el.addEventListener("scroll", remember);
    return () => el.removeEventListener("scroll", remember);
  }, [shownFilter, !!shelf]);
  useEffect(() => {
    const close = (e: Event) => {
      if (menu.current && !menu.current.contains(e.target as Node)) menu.current.open = false;
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape" && menu.current) menu.current.open = false;
    };
    document.addEventListener("pointerdown", close);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", close);
      document.removeEventListener("keydown", escape);
    };
  }, []);
  const bulk = usePublication({
    call,
    shelf,
    pending: !here && filter === "pending" && !editor,
    filter: query,
    locked: busy || !!editor,
    refresh,
    retry,
    onAccepted: () => show(),
  });
  const locked = busy || !!editor || bulk.busy;
  // A wide reader can preview the first item without moving focus. A narrow
  // host always starts in the list unless a note was addressed explicitly.
  const firstRow = rows[0];
  const firstKey = firstRow && ("id" in firstRow ? firstRow.id : firstRow.path);
  useEffect(() => {
    if (
      here ||
      selection ||
      locked ||
      bulk.active ||
      !firstKey ||
      error ||
      !window.matchMedia("(min-width:760px)").matches
    )
      return;
    const previous = remembered.current[filter];
    const next =
      previous && rows.some((n) => ("id" in n ? n.id : n.path) === previous.key)
        ? previous
        : { kind: filter === "pending" ? ("draft" as const) : ("note" as const), key: firstKey };
    select(next);
  }, [here, selection, locked, bulk.active, firstKey, error, filter, shelf, query]);
  // A completed hand-off can open review, but only from the idle shortlist.
  // An explicit preview stays pinned until its reader returns to the list.
  const previousReady = useRef(local?.ready ?? 0);
  useEffect(() => {
    const arrived = (local?.ready ?? 0) > previousReady.current;
    previousReady.current = local?.ready ?? 0;
    if (
      !local ||
      !here ||
      locked ||
      local.skipped ||
      local.offline ||
      local.hold ||
      local.unfinished ||
      (local.count > 0 && !arrived)
    )
      return;
    first.current = false;
    local.leave();
    if (!local.count && !local.ready) {
      setToast(
        local.skipCount
          ? "本次没有待整理的笔记，可在「更多笔记」查看已略过项。"
          : "本次没有待整理的笔记。",
      );
    }
    if (local.ready) {
      // The local receipt can precede the cloud list, especially when a
      // reader closes a pinned preview. Avoid flashing a stale empty list.
      if (shelf && !shelf.pending.length && !shelf.publication) setShelf(undefined);
      setFilter("pending");
      setQuery("");
    } else if (!shelf) {
      first.current = true;
    } else {
      setFilter(shelf.pending.length || shelf.publication ? "pending" : "published");
    }
  }, [here, locked, local, shelf]);
  const showLocal =
    local && (local.unfinished || local.hasSelection || (here && (!skipped || local.count > 0)));
  const detail = here ? !!local?.detailOpen : !!(selection || editor);
  const listBack = detail && window.matchMedia("(max-width:759px)").matches;
  const back = () => {
    if (!listBack) goHome();
    else if (here) local?.back();
    else show();
  };
  function chooseLocal(skip = false) {
    if (menu.current) menu.current.open = false;
    if (!local || (here && skip === local.skipped)) return;
    first.current = false;
    if (selection) remembered.current[filter] = selection;
    show();
    local.activate(skip);
  }
  const goto = (key: Filter) => {
    if (menu.current) menu.current.open = false;
    first.current = false;
    if (here) local?.leave();
    if (key === filter && !here) return;
    tab(key);
  };
  const Icon = filter === "pending" ? FilePenLine : filter === "withdrawn" ? History : NotebookText;
  const upload = () => {
    setError("");
    setToast("");
    setReview(undefined);
    setEditor({ raw: { title: "", content: "", note_date: shelf?.today } });
  };
  function search(text: string) {
    if (here) local?.search(text);
    else {
      setQuery(text);
      bulk.clear();
      if (selection) show();
    }
  }
  const total = (key: Filter) =>
    key === "pending" ? (shelf?.pending.length ?? local?.ready ?? 0) : shelf?.[key].length;
  const updating = !!shelf?.publication && inFlight(shelf.publication);
  const available = !!shelf && !local?.offline;
  const hasRecovery = useMemo(
    () => !editor && !!readInput(shelf?.storage_scope),
    [shelf?.storage_scope, editor],
  );
  return (
    <main
      className={"nb unified" + (local ? " wb" : "")}
      aria-label="我的笔记"
      data-detail={detail}
      data-agent-paused={!followAgent || undefined}
      data-notebook-busy={locked || local?.busy || undefined}
      data-colib-draft={locked || local?.busy || undefined}
    >
      <header className="nb-top" ref={setToolbar}>
        {!(editor && shelf) && (
          <>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={listBack && local ? "返回清单" : "返回"}
              title={listBack ? "返回清单" : "返回看板"}
              disabled={locked || local?.busy}
              onClick={back}
            >
              <ArrowLeft />
            </Button>
            <BookOpen className="nb-book" aria-hidden="true" />
            <h1>我的笔记</h1>
            <div className="flex-1" />
            {here && local && (
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label="筛选偏好"
                title="筛选偏好"
                onClick={local.preferences}
              >
                <Settings2 />
              </Button>
            )}
            {!local?.offline && (
              <Button
                variant="ghost"
                size="sm"
                aria-label="跟随 Agent"
                aria-pressed={followAgent}
                className="nb-follow"
                title={followAgent ? "暂停跟随 Agent" : "恢复跟随 Agent"}
                onClick={toggleFollow}
              >
                <MousePointer2 />
                <span>{followAgent ? "跟随 Agent" : "已暂停跟随"}</span>
              </Button>
            )}
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="刷新我的笔记"
              title="刷新"
              disabled={locked}
              onClick={() => {
                retry();
                refresh();
              }}
            >
              <RefreshCw />
            </Button>
            {!local?.offline && (
              <Button
                variant="outline"
                size="sm"
                disabled={!available || locked}
                onClick={upload}
                aria-label={hasRecovery ? "继续输入" : "上传笔记"}
                title={hasRecovery ? "继续上次输入" : "上传笔记"}
              >
                <Plus />
                <span>{hasRecovery ? "继续输入" : "上传笔记"}</span>
              </Button>
            )}
          </>
        )}
      </header>
      {disconnected && (
        <div className="rounded-md bg-muted px-3 py-1.5 text-xs text-muted-foreground" role="status">
          连接中断，当前内容可能已过期。请稍后刷新。
        </div>
      )}
      {toast && (
        <div className="nb-toast" role="status">
          {toast}
        </div>
      )}
      {here && local?.alert}
      {loadError && (
        <div className="nb-error" role="alert">
          {loadError}
          <Button variant="outline" size="xs" onClick={retry}>
            重试
          </Button>
        </div>
      )}
      <section className="nb-stage">
        <aside ref={list} className="nb-list" inert={locked}>
          <nav className="nb-filters" aria-label="笔记状态">
            {local && showLocal && (
              <button
                aria-label="本机"
                aria-pressed={here}
                onClick={() => chooseLocal()}
                title="查看本次选稿"
              >
                本机{local.count > 0 && <span>{local.count}</span>}
              </button>
            )}
            {(["pending", "published"] as const).map((key) => (
              <button
                key={key}
                aria-label={labels[key]}
                aria-pressed={
                  !here && (filter === key || (filter === "withdrawn" && key === "published"))
                }
                onClick={() => goto(key)}
                disabled={local?.offline}
              >
                {labels[key]}
                <span>{total(key)}</span>
              </button>
            ))}
          </nav>
          <div className="nb-find">
            <div className="nb-search">
              <Search size={15} />
              <input
                type="search"
                placeholder={here ? "搜索篇名或理由" : "搜索我的笔记"}
                aria-label={here ? "搜索候选" : "搜索我的笔记"}
                value={searchText}
                onChange={(e) => search(e.target.value)}
              />
              {searchText && (
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="清除搜索"
                  onClick={() => search("")}
                >
                  <X />
                </Button>
              )}
            </div>
            <details ref={menu} className="nb-more">
              <summary aria-label="更多笔记" title="更多笔记">
                <Ellipsis size={16} />
              </summary>
              <div>
                {local && !showLocal && local.count > 0 && (
                  <button onClick={() => chooseLocal()}>
                    <Laptop size={14} />
                    继续选稿
                  </button>
                )}
                {local && (local.skipCount > 0 || skipped) && (
                  <button aria-label="已略过" onClick={() => chooseLocal(true)}>
                    <Laptop size={14} />
                    已略过<span>{local.skipCount}</span>
                  </button>
                )}
                {local && !here && !showLocal && (
                  <button
                    onClick={() => {
                      if (menu.current) menu.current.open = false;
                      local.preferences();
                    }}
                  >
                    <Settings2 size={14} />
                    筛选偏好
                  </button>
                )}
                {!local?.offline && (
                  <button aria-label="已撤回" onClick={() => goto("withdrawn")}>
                    <History size={14} />
                    已撤回<span>{total("withdrawn")}</span>
                  </button>
                )}
              </div>
            </details>
          </div>
          {(skipped || (!here && filter === "withdrawn")) && (
            <Button
              variant="ghost"
              size="xs"
              className="self-start"
              onClick={() => (skipped ? chooseLocal() : goto("published"))}
            >
              <ArrowLeft />
              {skipped ? "已略过" : "已撤回"}
            </Button>
          )}
          {here ? (
            local?.list
          ) : (
            <>
              {bulk.select}
              <div className="nb-rows" data-pick-list>
                {rows.map((item) => {
                  const draft = "id" in item;
                  const key = draft ? item.id : item.path;
                  const active =
                    selection?.key === key || (!draft && item.root === note?.latest.root);
                  const checkbox =
                    draft && item.operation === "publish" ? bulk.check(key, item.title) : null;
                  return (
                    <div
                      key={key}
                      className="nb-row"
                      data-pick={key}
                      aria-current={active ? "true" : "false"}
                    >
                      {checkbox ?? (
                        <span className="nb-glyph">
                          <Icon size={16} />
                        </span>
                      )}
                      <button
                        className="nb-open"
                        aria-current={active ? "true" : "false"}
                        onClick={() => show({ kind: draft ? "draft" : "note", key })}
                      >
                        <span className="min-w-0 flex-1">
                          <b>{item.title}</b>
                          <small>
                            {draft
                              ? bulk.reason(key) || draftCaption(item)
                              : item.note_date + " · 第 " + item.version + " 版"}
                          </small>
                        </span>
                        <ChevronRight size={15} />
                      </button>
                    </div>
                  );
                })}
                {!rows.length && (
                  <p className="nb-empty">
                    {!shelf ? "正在读取…" : query ? "没有匹配的笔记" : blank[filter]}
                  </p>
                )}
              </div>
              <div className="nb-privacy">
                <LockKeyhole size={13} />
                {filter === "published" ? "小组可见" : "仅本人可见"}
              </div>
            </>
          )}
        </aside>
        {here ? (
          local?.preview
        ) : (
          <div className="nb-detail" ref={focus} tabIndex={-1} aria-label="笔记详情">
            {error && (
              <div role="alert" className="nb-error">
                {error}
                {!editor && (
                  <Button size="xs" variant="outline" onClick={retry}>
                    重新读取
                  </Button>
                )}
              </div>
            )}
            {editor && shelf ? (
              <Editor
                toolbar={toolbar}
                initial={editor}
                maxBytes={shelf.max_bytes}
                today={shelf.today}
                busy={busy}
                scope={shelf.storage_scope}
                fresh={
                  !review &&
                  !editor.raw?.revision_of &&
                  !!editor.raw &&
                  !editor.wiki_updates?.length
                }
                save={prepare}
                cancel={() => {
                  setError("");
                  setEditor(undefined);
                }}
              />
            ) : review ? (
              <ReviewPane
                key={review.draft.id}
                review={review}
                viewer={viewer}
                busy={busy || bulk.busy || bulk.active || bulk.count > 0}
                selected={bulk.count > 0 || bulk.active}
                edit={() => setEditor(review.request)}
                decide={decide}
                requestEdit={requestEdit}
              />
            ) : note ? (
              <NoteDetailPane
                key={note.active.path}
                note={note}
                call={call}
                busy={busy || bulk.busy || updating}
                edit={setEditor}
                prepare={() => prepare()}
                ask={ask}
                open={onPage}
              />
            ) : (
              !error && (
                <div className="nb-welcome">
                  <NotebookPen size={32} strokeWidth={1.4} />
                  <h2>
                    {selection || !shelf
                      ? "正在读取…"
                      : rows.length
                        ? "选择一篇笔记"
                        : query
                          ? "没有匹配的笔记"
                          : blank[filter]}
                  </h2>
                  {!selection && shelf && (
                    <p>
                      {filter === "pending"
                        ? "核对原稿和 Wiki，确认后才共享。"
                        : filter === "withdrawn"
                          ? "恢复前可查看原稿版本和关联页面。"
                          : rows.length
                            ? "查看原稿、对照版本或检查引用。"
                            : "从一句想法开始。"}
                    </p>
                  )}
                </div>
              )
            )}
          </div>
        )}
        <div className="nb-foot">
          {bulk.footer}
          {!editor && !bulk.active && !bulk.busy && local?.task}
          {here && local?.actions}
        </div>
      </section>
      {local?.dialogs}
    </main>
  );
}
