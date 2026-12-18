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
import { BatchReview } from "./BatchReview";
import { NoteDetailPane } from "./NoteDetailPane";
import { ReviewPane } from "./ReviewPane";
import {
  errorText,
  labels,
  notebookClient,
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

interface Props {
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
  pending: "没有需要确认的草稿",
  withdrawn: "撤回后的笔记会保留在这里",
};

function draftCaption(d: Draft) {
  return (d.origin === "agent" ? "Agent 建议" : "本人操作") + " · " + verbs[d.operation];
}

export function NotebookView({
  app,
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
  const [review, setReview] = useState<Review>();
  const [batch, setBatch] = useState<Draft[]>();
  const [note, setNote] = useState<NoteDetail>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [toast, setToast] = useState("");
  const [loadError, setLoadError] = useState("");
  const [batchError, setBatchError] = useState("");
  const [reload, bump] = useState(0);
  const running = useRef(false);
  const mutation = useRef(0);
  const focus = useRef<HTMLDivElement>(null);
  const locked = busy || !!editor || !!batch;
  const retry = useCallback(() => bump((n) => n + 1), []);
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
    let active = true;
    void call<Shelf>({ action: "list" })
      .then((data) => {
        if (!active) return;
        setLoadError("");
        setShelf(data);
      })
      .catch((e) => {
        if (active) setLoadError(errorText(e));
      });
    return () => {
      active = false;
    };
  }, [call, reload]);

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
    show();
    setQuery("");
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

  function prepare(req?: Proposal) {
    void run(async () => {
      const input = req
        ? {
            operation: "publish",
            request: req,
            reason: review?.draft.reason,
            ...(review && { draft_id: review.draft.id, guard: review.guard }),
          }
        : { operation: note?.withdrawn ? "restore" : "withdraw", target: note?.latest.path };
      const created = await call<Result>({ action: "prepare", ...input });
      setFilter("pending");
      setQuery("");
      show({ kind: "draft", key: created.id });
      retry();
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
          setToast("已丢弃草稿");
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
      ask(
        "请修改我的 CoLib 待确认稿 " +
          id +
          "。用 notes(get) 核对本次 edit.ticket 为 " +
          ticket +
          "，按 edit.feedback 修改 Wiki，完整保留 request.raw，用 notes(prepare, draft_id, edit_ticket, request) 更新建议。看板会自动刷新。无需另开标签，不要发布。",
      );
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
  const eligible = rows.filter((d): d is Draft => "id" in d && d.operation === "publish");
  const detail = !!(selection || editor || batch);
  const back = () => {
    if (detail && window.matchMedia("(max-width: 759px)").matches) show();
    else goHome();
  };
  const Icon = filter === "pending" ? FilePenLine : filter === "withdrawn" ? History : NotebookText;
  const upload = () => {
    setError("");
    setToast("");
    setReview(undefined);
    setEditor({ raw: { title: "", content: "", note_date: shelf?.today } });
  };
  return (
    <main
      aria-label="我的笔记"
      className="nb"
      data-detail={detail}
      data-agent-paused={!followAgent || undefined}
      data-notebook-busy={locked || undefined}
      data-colib-draft={locked || undefined}
    >
      <header className="nb-top">
        <Button size="icon-sm" variant="ghost" aria-label="返回" disabled={locked} onClick={back}>
          <ArrowLeft />
        </Button>
        <h1>我的笔记</h1>
        <div className="flex-1" />
        <Button
          size="sm"
          variant="ghost"
          disabled={locked}
          onClick={
            localReview
              ? goHome
              : () =>
                  ask(
                    "请打开这台设备上 CoLib 本次整理的 workbench。若还没有本机选稿，请在当前笔记目录初始化 CoLib 并直接展示候选，不要发布。",
                  )
          }
        >
          本次整理
        </Button>
        <Button
          variant="ghost"
          size="sm"
          aria-pressed={followAgent}
          aria-label="跟随 Agent"
          className="nb-follow"
          title={followAgent ? "暂停跟随 Agent" : "恢复跟随 Agent"}
          onClick={toggleFollow}
        >
          <MousePointer2 />
          <span>{followAgent ? "跟随 Agent" : "已暂停跟随"}</span>
        </Button>
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="刷新我的笔记"
          title="刷新"
          disabled={locked}
          onClick={retry}
        >
          <RefreshCw />
        </Button>
        <Button size="sm" onClick={upload} disabled={!shelf || locked}>
          <Plus />
          上传笔记
        </Button>
      </header>
      {toast && (
        <div role="status" className="nb-toast">
          {toast}
        </div>
      )}
      {batchError && (
        <div role="alert" className="nb-error">
          {batchError}{" "}
          <Button variant="outline" size="xs" onClick={() => setBatchError("")}>
            知道了
          </Button>
        </div>
      )}
      {loadError && (
        <div role="alert" className="nb-error">
          {loadError}{" "}
          <Button variant="outline" size="xs" onClick={retry}>
            重试
          </Button>
        </div>
      )}
      <section className="nb-stage">
        <aside className="nb-list" inert={locked}>
          <nav aria-label="笔记状态" className="nb-filters">
            {(Object.keys(labels) as Filter[]).map((key) => (
              <button key={key} aria-pressed={filter === key} onClick={() => tab(key)}>
                {labels[key]}
                {key === "pending" && !!shelf?.pending.length && <i />}
              </button>
            ))}
          </nav>
          <div className="nb-search">
            <Search size={15} />
            <input
              type="search"
              placeholder="搜索我的笔记"
              aria-label="搜索我的笔记"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {query && (
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label="清除搜索"
                onClick={() => setQuery("")}
              >
                <X />
              </Button>
            )}
          </div>
          {filter === "pending" && eligible.length > 1 && (
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                show();
                setBatchError("");
                setBatch(eligible);
              }}
            >
              批量核对
            </Button>
          )}
          <div className="nb-rows">
            {rows.map((item) => {
              const draft = "id" in item;
              const key = draft ? item.id : item.path;
              const active = selection?.key === key || (!draft && item.root === note?.latest.root);
              return (
                <button
                  className="nb-row"
                  key={key}
                  aria-current={active ? "true" : "false"}
                  onClick={() => show({ kind: draft ? "draft" : "note", key })}
                >
                  <span className="nb-glyph">
                    <Icon size={16} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <b>{item.title}</b>
                    <small>
                      {draft
                        ? draftCaption(item)
                        : item.note_date + " · 第 " + item.version + " 版"}
                    </small>
                  </span>
                  <ChevronRight size={15} />
                </button>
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
            仅管理 @{viewer} 的投稿
          </div>
        </aside>
        <div className="nb-detail" ref={focus} tabIndex={-1} aria-label="笔记详情">
          {error && (
            <div role="alert" className="nb-error">
              {error}
              {!editor && (
                <Button size="xs" variant="outline" disabled={busy} onClick={retry}>
                  重新读取
                </Button>
              )}
            </div>
          )}
          {batch ? (
            <BatchReview
              drafts={batch}
              viewer={viewer}
              call={call}
              close={(count, problem) => {
                setBatch(undefined);
                setQuery("");
                if (count > 0) refresh();
                if (problem) {
                  setBatchError(problem);
                } else if (count) {
                  setFilter("published");
                  setToast("已发布 " + count + " 篇笔记");
                }
                retry();
              }}
            />
          ) : editor && shelf ? (
            <Editor
              initial={editor}
              maxBytes={shelf.max_bytes}
              today={shelf.today}
              busy={busy}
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
              busy={busy}
              edit={() => review.request && setEditor(review.request)}
              decide={decide}
              requestEdit={requestEdit}
            />
          ) : note ? (
            <NoteDetailPane
              key={note.active.path}
              note={note}
              call={call}
              busy={busy}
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
                      ? "你和 Agent 准备的草稿都在这里核对。"
                      : filter === "withdrawn"
                        ? "恢复前，你可以逐一查看原稿版本和关联页面。"
                        : rows.length
                          ? "查看原稿、对照版本或检查引用。"
                          : "从一篇值得与同伴讨论的笔记开始。"}
                  </p>
                )}
              </div>
            )
          )}
        </div>
      </section>
    </main>
  );
}
