import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  ArrowLeft,
  ArrowUpRight,
  CalendarDays,
  Check,
  ChevronRight,
  CircleAlert,
  FileCheck2,
  FileText,
  Laptop,
  LockKeyhole,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  Settings2,
  Undo2,
  X,
} from "lucide-react";
import { Button } from "../ui/button";
import { Ink } from "./Content";
import { NotebookView } from "./NotebookView";
import { errorText, type Call, type NotebookEntry } from "./types";
import "./workbench.css";

type Preferences = { cards: boolean; extracts: boolean; attempts: boolean };
type Entry = {
  id: string;
  title: string;
  date: string;
  source?: string;
  manual_date?: boolean;
  hint?: string;
  hint_kind?: string;
  group: "pick" | "review" | "skip";
  ranked: boolean;
  checked: boolean;
  ignored?: boolean;
  flags: string[];
  reason: string;
  state:
    | "new"
    | "changed"
    | "queued"
    | "working"
    | "failed"
    | "pending"
    | "changed_pending"
    | "saved"
    | "withdrawn";
  draft?: string;
  error?: string;
};
type Batch = {
  id: string;
  name: string;
  scan: string;
  viewer: string;
  rev: number;
  today: string;
  rows: Entry[];
  paused: boolean;
  limited: boolean;
  prefs: Preferences;
};
const states = {
  new: "新增",
  changed: "有改动",
  queued: "等待 Agent",
  working: "整理中",
  failed: "需处理",
  pending: "待核对草稿",
  changed_pending: "待核对旧稿",
  saved: "已发布",
  withdrawn: "已撤回",
};
const groups = { pick: "推荐", review: "待核对", skip: "已略过", queue: "进度", all: "全部" };
const options = {
  cards: "默认略过复习卡片",
  extracts: "默认略过纯摘抄与模板",
  attempts: "优先保留推导、观点和失败尝试",
};
const flags: Record<string, string> = {
  attachment: "含图示",
  unfinished: "有未完内容",
  "local-path": "核对本机路径",
  unresolved_transcription: "待核对转写",
  duplicate: "可能重复",
  conflicting_dates: "日期冲突",
  invalid_date: "日期无效",
  future_date: "日期晚于今天",
};
function selectable(r: Entry) {
  return r.state === "new" || r.state === "changed";
}
function group(r: Entry) {
  return !selectable(r) ? "queue" : r.ignored ? "skip" : r.group;
}
function Modal({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return (
    <dialog className="wb-modal" ref={ref} aria-label={title} onCancel={close}>
      <header>
        <h2>{title}</h2>
        <Button size="icon-xs" variant="ghost" aria-label="关闭" onClick={close}>
          <X />
        </Button>
      </header>
      {children}
    </dialog>
  );
}

function DateInput({ row, today, set }: { row: Entry; today: string; set: (v: string) => void }) {
  return (
    <input
      type="date"
      aria-label={row.title + " 学习日期"}
      max={today}
      min="0001-01-01"
      className="wb-date"
      value={row.date}
      disabled={!selectable(row)}
      onChange={(e) => set(e.target.value)}
    />
  );
}
type Props = { call: Call; viewer: string; offline: boolean; ask: (text: string) => void };

export function Workbench({ call, viewer, offline, ask }: Props) {
  const [batch, setBatch] = useState<Batch>();
  const latest = useRef<Batch | undefined>(undefined);
  const [detail, setDetail] = useState<string>();
  const [preview, setPreview] = useState<{ id: string; text?: string; error?: string }>();
  const [filter, setFilter] = useState<keyof typeof groups>();
  const [query, setQuery] = useState("");
  const [modal, setModal] = useState<"prefs" | "dates">();
  const [prefs, setPrefs] = useState<Preferences>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [connection, setConnection] = useState("");
  const [review, setReview] = useState<NotebookEntry>();
  const [resumeScreening, setResumeScreening] = useState(false);
  const reviewedClock = useRef<number | undefined>(undefined);
  const [follow, setFollow] = useState(true);
  const [revision, refresh] = useState(0);
  const running = useRef(false);
  const apply = useCallback(
    (data: Batch) => {
      if (!data.rows || data.viewer !== viewer || (latest.current && data.rev < latest.current.rev))
        return;
      latest.current = data;
      setBatch(data);
    },
    [viewer],
  );
  const sync = useCallback(
    async (remote = false) => {
      const data = latest.current;
      const canSync = remote && !offline && data?.rows.some((r) => !selectable(r));
      try {
        const reply = await call<Batch>({ action: canSync ? "sync" : "list", rev: data?.rev });
        apply(reply);
        if (canSync || !data) setConnection("");
      } catch (e) {
        setConnection(errorText(e));
      }
    },
    [call, apply, offline],
  );

  useEffect(() => {
    if (review) return;
    let active = true;
    let timer = 0;
    let lastSync = 0;
    let polling = false;
    const run = async () => {
      if (!active || document.hidden || polling) return;
      polling = true;
      clearTimeout(timer);
      const now = Date.now();
      const unsettled = latest.current?.rows.some(
        (r) => !selectable(r) && r.state !== "saved" && r.state !== "withdrawn",
      );
      const remote = !!latest.current && now - lastSync > (unsettled ? 9000 : 60000);
      await sync(remote);
      polling = false;
      if (remote) lastSync = now;
      if (!active) return;
      const quick = latest.current?.rows.some(
        (r) =>
          (!r.ranked && selectable(r) && !r.ignored) ||
          r.state === "working" ||
          r.state === "queued",
      );
      timer = window.setTimeout(run, quick ? 1650 : 5100);
    };
    void run();
    document.addEventListener("visibilitychange", run);
    return () => {
      active = false;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", run);
    };
  }, [sync, review]);
  // The same private review component is used by both MCP entry points.
  const localReview: Call = useCallback(
    async <T,>(review: Record<string, unknown>) => {
      const out = await call<T & { viewer_id: string; clock?: { rev: number } }>({
        action: "review",
        review,
      });
      if (out.viewer_id !== viewer) throw new Error("当前账号已变更，请重新打开看板。");
      if (review.action === "list") reviewedClock.current = out.clock?.rev;
      return out;
    },
    [call, viewer],
  );

  useEffect(() => {
    if (!review) return;
    let active = true,
      checking = false;
    const check = async () => {
      if (document.hidden || checking) return;
      checking = true;
      try {
        const { rev } = await localReview<{ rev: number }>({ action: "clock" });
        if (active && rev !== reviewedClock.current) refresh((v) => v + 1);
      } catch {
        // Older servers may not expose the compact private revision yet.
        if (active) refresh((v) => v + 1);
      } finally {
        checking = false;
      }
    };
    const timer = setInterval(check, 6000);
    document.addEventListener("visibilitychange", check);
    return () => {
      active = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", check);
    };
  }, [review, localReview]);

  async function update(args: Record<string, unknown>, done?: (result: Batch) => void) {
    if (running.current || !batch) return;
    running.current = true;
    setBusy(true);
    setProblem("");
    try {
      const result = await call<Batch>({ ...args, scan: batch.scan });
      apply(result);
      done?.(result);
    } catch (e) {
      setBatch(latest.current);
      setProblem(errorText(e));
      void sync();
    } finally {
      setBusy(false);
      running.current = false;
    }
  }
  const rows = batch?.rows ?? [];
  const todo = rows.filter((r) => selectable(r) && !r.ranked && !r.ignored).length;
  useEffect(() => {
    setResumeScreening(false);
    if (!todo || offline) return;
    const timer = window.setTimeout(() => setResumeScreening(true), 45000);
    return () => clearTimeout(timer);
  }, [todo, batch?.scan, offline]);
  const counts = { pick: 0, review: 0, skip: 0, queue: 0, all: rows.length };
  for (const row of rows) counts[group(row)]++;
  const queue = rows.filter((r) => ["queued", "working", "failed"].includes(r.state));
  const active = queue.some((r) => r.state !== "failed");
  const working = queue.some((r) => r.state === "working");
  const ready = rows.filter(
    (r) => !!r.draft && (r.state === "pending" || r.state === "changed_pending"),
  );
  const selected = rows.filter((r) => r.checked && selectable(r));
  const missing = selected.filter((r) => !r.date);
  const current = filter ?? (active || ready.length ? "queue" : counts.pick ? "pick" : "all");
  const shown = useMemo(() => {
    const search = query.toLocaleLowerCase().trim();
    const filtered =
      batch?.rows.filter(
        (r) =>
          (current === "all" || group(r) === current) &&
          (!search || (r.title + " " + r.reason).toLocaleLowerCase().includes(search)),
      ) ?? [];
    if (current === "queue") {
      const order = [
        "failed",
        "working",
        "pending",
        "queued",
        "changed_pending",
        "withdrawn",
        "saved",
      ];
      filtered.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
    }
    return filtered;
  }, [batch, current, query]);
  const focused = shown.find((r) => r.id === detail) ?? shown[0];
  const id = focused?.id;
  useEffect(() => {
    if (!id || review || (!detail && window.matchMedia("(max-width:759px)").matches)) return;
    let active = true;
    void call<{ text: string }>({ action: "preview", id })
      .then(({ text }) => {
        if (active) setPreview({ id, text });
      })
      .catch((e) => {
        if (active) setPreview({ id, error: errorText(e) });
      });
    return () => {
      active = false;
    };
  }, [id, detail, call, review, batch?.scan]);

  if (!batch)
    return (
      <div className="wb-wait">
        {connection || "正在读取本机选稿…"}
        {connection && (
          <Button size="sm" variant="outline" onClick={() => void sync()}>
            重新读取
          </Button>
        )}
      </div>
    );
  if (review)
    return (
      <NotebookView
        localReview={localReview}
        viewer={viewer}
        initial={review}
        privateRev={revision}
        followAgent={follow}
        toggleFollow={() => setFollow(!follow)}
        refresh={() => {
          refresh((v) => v + 1);
          void sync(true);
        }}
        goHome={() => {
          setReview(undefined);
          void sync(true);
        }}
        ask={ask}
        onPage={(slug) => ask("请在 CoLib 看板打开 Wiki " + slug)}
      />
    );

  const choose = (
    changes: { id: string; checked?: boolean; ignored?: boolean; date?: string }[],
  ) => {
    if (running.current || !changes.length) return;
    const byId = new Map(changes.map((c) => [c.id, c]));
    setBatch({
      ...batch,
      rows: batch.rows.map((r) => {
        const change = byId.get(r.id);
        if (!change) return r;
        return { ...r, ...change, ...(change.ignored ? { checked: false } : {}) };
      }),
    });
    void update({ action: "choose", changes });
  };
  const toggle = (r: Entry) => choose([{ id: r.id, checked: !r.checked, ignored: false }]);
  const request = (b: Batch) =>
    ask(
      "请继续 CoLib 本机整理任务 " +
        b.id +
        "。仅处理 organize(next) 返回的已勾选稿，按本机学习日期整理，逐篇核验 check 后同步个人待确认区并 done 回报。不要发布，不另开标签页，不生成清单文件。",
    );
  const submit = () => {
    if (missing.length) {
      setModal("dates");
      return;
    }
    void update(
      { action: "submit", picks: Object.fromEntries(selected.map((r) => [r.id, r.date])) },
      (next) => {
        setModal(undefined);
        setQuery("");
        setFilter("queue");
        setDetail(undefined);
        request(next);
      },
    );
  };
  const retry = (r: Entry) => void update({ action: "retry", id: r.id }, request);
  const recommended = rows.filter((r) => group(r) === "pick" && !r.checked);
  const dateInput = (r: Entry) => (
    <DateInput row={r} today={batch.today} set={(date) => choose([{ id: r.id, date }])} />
  );
  return (
    <main className="nb wb" data-detail={!!detail && !!focused} aria-label="本次整理">
      <header className="nb-top">
        {detail && (
          <Button
            className="wb-mobile"
            size="icon-sm"
            variant="ghost"
            aria-label="返回清单"
            onClick={() => setDetail(undefined)}
          >
            <ArrowLeft />
          </Button>
        )}
        <h1>我的笔记</h1>
        <ChevronRight size={15} className="text-muted-foreground" />
        <span>本次整理</span>
        <div className="flex-1" />
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="筛选偏好"
          title="筛选偏好"
          onClick={() => {
            setPrefs(batch.prefs);
            setModal("prefs");
          }}
        >
          <Settings2 />
        </Button>
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="刷新进度"
          title="刷新进度"
          onClick={() => {
            setProblem("");
            void sync(true);
          }}
        >
          <RefreshCw />
        </Button>
        {!offline && (
          <Button
            size="sm"
            variant="outline"
            aria-label="查看待确认稿"
            onClick={() =>
              setReview(ready[0]?.draft ? { draft_id: ready[0].draft } : { pending: true })
            }
          >
            <FileCheck2 />
            <span>待确认{ready.length ? " " + ready.length : ""}</span>
          </Button>
        )}
      </header>
      {(problem || connection || batch.limited) && (
        <div className="nb-error" role="alert">
          <CircleAlert size={15} />
          {problem || connection || "扫描未覆盖全部文件，请让 Agent 核对来源范围。"}
          <Button
            variant="ghost"
            size="xs"
            onClick={() => {
              setProblem("");
              void sync(true);
            }}
          >
            刷新
          </Button>
        </div>
      )}
      <section className="nb-stage">
        <aside className="nb-list">
          <div className="wb-source">
            <span className="nb-glyph">
              <Laptop size={18} />
            </span>
            <div>
              <b title={batch.name}>{batch.name}</b>
              <small role="status">
                {active
                  ? batch.paused
                    ? "已暂停"
                    : working
                      ? "Agent 正在整理"
                      : "已选稿，等待 Agent"
                  : todo
                    ? "已分析 " + (rows.length - todo) + " / " + rows.length + " 篇"
                    : "已分析 " + rows.length + " 篇 · 仅本机可见"}
              </small>
            </div>
            {!active && resumeScreening && todo > 0 && (
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() =>
                  ask(
                    "请继续本机 CoLib 筛选 " +
                      batch.id +
                      "。只用 organize list 和 classify 复核剩余稿件。不要重复开页、写清单或上传。",
                  )
                }
              >
                继续筛选
              </Button>
            )}
            {active && (
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() =>
                  void update(
                    { action: "pause", paused: !batch.paused },
                    batch.paused ? request : undefined,
                  )
                }
              >
                {batch.paused ? <Play /> : <Pause />}
                {batch.paused ? "继续" : "暂停"}
              </Button>
            )}
          </div>
          {todo > 0 && (
            <progress value={rows.length - todo} max={rows.length} aria-label="筛选进度" />
          )}
          <nav className="nb-filters" aria-label="筛选笔记">
            {(Object.keys(groups) as (keyof typeof groups)[]).map((name) => (
              <button
                key={name}
                aria-pressed={current === name}
                onClick={() => {
                  setFilter(name);
                  setDetail(undefined);
                }}
              >
                {groups[name]}
                <span>{counts[name]}</span>
              </button>
            ))}
          </nav>
          <label className="nb-search">
            <Search size={15} />
            <input
              type="search"
              aria-label="搜索候选"
              placeholder="搜索篇名或理由"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setDetail(undefined);
              }}
            />
          </label>
          <div className="nb-rows" key={current}>
            {shown.map((r) => (
              <div key={r.id} className="wb-row" data-current={r.id === id}>
                {selectable(r) ? (
                  <input
                    type="checkbox"
                    aria-label={"选择 " + r.title}
                    disabled={busy}
                    checked={r.checked}
                    onChange={() => toggle(r)}
                  />
                ) : (
                  <FileText size={15} />
                )}
                <button
                  onClick={() => {
                    setFilter(current);
                    setDetail(r.id);
                  }}
                  aria-current={r.id === id}
                  title={r.title}
                >
                  <b>{r.title}</b>
                  <small>
                    {!selectable(r)
                      ? states[r.state] + (r.error ? " · " + r.error : "")
                      : (r.state === "changed" ? "有改动 · " : "") +
                        (r.ignored ? "已手动略过" : r.reason)}
                  </small>
                </button>
                <ChevronRight size={14} />
              </div>
            ))}
            {!shown.length && (
              <p className="nb-empty">
                {query ? "没有匹配的笔记" : "暂无" + groups[current] + "笔记"}
              </p>
            )}
          </div>
          <footer>
            <div className="wb-row-actions">
              {active ? (
                <>
                  <span>{queue.length} 篇尚未完成</span>
                  {!batch.paused && !working && (
                    <Button variant="outline" size="sm" onClick={() => request(batch)}>
                      再发给 Agent
                    </Button>
                  )}
                </>
              ) : (
                <>
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy || !recommended.length || selected.length >= 50}
                    onClick={() =>
                      choose(
                        recommended
                          .slice(0, 50 - selected.length)
                          .map((r) => ({ id: r.id, checked: true })),
                      )
                    }
                  >
                    全选推荐
                  </Button>
                  {!!selected.length && (
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy}
                      onClick={() => choose(selected.map((r) => ({ id: r.id, checked: false })))}
                    >
                      清空
                    </Button>
                  )}
                  <Button
                    size="sm"
                    disabled={busy || !selected.length || selected.length > 50}
                    onClick={submit}
                  >
                    交给 Agent 整理{selected.length ? " " + selected.length : ""}
                    <ArrowUpRight />
                  </Button>
                </>
              )}
            </div>
            <small>
              <LockKeyhole size={12} />
              {offline
                ? "本机验收 · 已禁用联网与发布"
                : selected.length > 50
                  ? "每批最多 50 篇，请减少选择。"
                  : "仅所选稿件同步至个人待确认区，确认后才共享。"}
            </small>
          </footer>
        </aside>
        <article className="nb-detail" aria-label="本机原稿">
          {focused ? (
            <>
              <div className="nb-heading">
                <div className="nb-meta">
                  <span>
                    {selectable(focused) ? groups[group(focused)] : states[focused.state]}
                  </span>
                  {focused.flags.map(
                    (flag) => flags[flag] && <small key={flag}>{flags[flag]}</small>,
                  )}
                </div>
                <h2>{focused.title}</h2>
                <div className="wb-dates">
                  <CalendarDays size={15} />
                  学习日期 {dateInput(focused)}
                  {focused.manual_date && focused.date ? "已手动核对" : focused.source || ""}
                  {focused.hint && (
                    <button
                      type="button"
                      title="采用此日期作为学习日"
                      disabled={!selectable(focused)}
                      onClick={() => choose([{ id: focused.id, date: focused.hint }])}
                    >
                      采用{focused.hint_kind}日 {focused.hint}
                    </button>
                  )}
                </div>
              </div>
              <div className="nb-body" key={focused.id}>
                <p className="nb-reason">{focused.reason}</p>
                {focused.error && (
                  <p role="alert" className="nb-error">
                    {focused.error}
                  </p>
                )}
                {preview?.id !== focused.id ? (
                  <p>正在读取原稿…</p>
                ) : preview.error ? (
                  <p role="alert">{preview.error}</p>
                ) : (
                  <LocalText text={preview.text ?? ""} title={focused.title} />
                )}
              </div>
              <div className="nb-actions">
                {selectable(focused) ? (
                  <>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={busy}
                      onClick={() => choose([{ id: focused.id, ignored: !focused.ignored }])}
                    >
                      {focused.ignored ? (
                        <>
                          <Undo2 />
                          撤销略过
                        </>
                      ) : (
                        "以后略过"
                      )}
                    </Button>
                    <div className="flex-1" />
                    <Button
                      size="sm"
                      variant={focused.checked ? "outline" : "default"}
                      disabled={busy || !!preview?.error}
                      onClick={() => toggle(focused)}
                    >
                      {focused.checked ? (
                        <>
                          <Check />
                          已选择
                        </>
                      ) : (
                        "选择这篇"
                      )}
                    </Button>
                  </>
                ) : (
                  <>
                    {["queued", "failed"].includes(focused.state) && (
                      <Button
                        size="sm"
                        variant="ghost"
                        disabled={busy}
                        onClick={() => void update({ action: "cancel", id: focused.id })}
                      >
                        取消排队
                      </Button>
                    )}
                    {["working", "failed"].includes(focused.state) && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => retry(focused)}
                      >
                        <RotateCcw />
                        重新接手
                      </Button>
                    )}
                    {focused.draft && !offline && (
                      <Button size="sm" onClick={() => setReview({ draft_id: focused.draft })}>
                        核对草稿
                        <ArrowUpRight />
                      </Button>
                    )}
                    {focused.state === "saved" && <span>原稿未变，无需重复整理。</span>}
                    {focused.state === "withdrawn" && <span>已撤回，保留你之前的决定。</span>}
                  </>
                )}
              </div>
            </>
          ) : (
            <div className="nb-welcome">
              <FileText size={30} />
              <p>选择一篇查看原稿</p>
            </div>
          )}
        </article>
      </section>
      {modal === "prefs" && prefs && (
        <Modal title="筛选偏好" close={() => setModal(undefined)}>
          <p>只对这份本机笔记库生效。已勾选和已略过的决定会保留。</p>
          {(Object.keys(options) as (keyof Preferences)[]).map((key) => (
            <label className="nb-check" key={key}>
              <input
                type="checkbox"
                checked={prefs[key]}
                onChange={(e) => setPrefs({ ...prefs, [key]: e.target.checked })}
              />
              {options[key]}
            </label>
          ))}
          <Button
            size="sm"
            disabled={busy}
            onClick={() =>
              void update({ action: "prefs", prefs }, (result) => {
                setModal(undefined);
                ask(
                  "按本机筛选偏好重新筛选 CoLib " +
                    result.id +
                    "，用 organize list 和 classify 更新当前看板，不上传。",
                );
              })
            }
          >
            保存并重新筛选
          </Button>
        </Modal>
      )}
      {modal === "dates" && (
        <Modal title="核对学习日期" close={() => setModal(undefined)}>
          <p>建题日和建卡日仅供参考。没有把握的可以先取消选择。</p>
          {selected.map((r) => (
            <div key={r.id} className="wb-date-row">
              <b>{r.title}</b>
              {dateInput(r)}
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label={"移除 " + r.title}
                onClick={() => toggle(r)}
              >
                <X />
              </Button>
              {r.hint && (
                <button onClick={() => choose([{ id: r.id, date: r.hint }])}>
                  采用{r.hint_kind}日 {r.hint}
                </button>
              )}
            </div>
          ))}
          {problem && <p role="alert">{problem}</p>}
          <Button
            size="sm"
            disabled={busy || !selected.length || !!missing.length}
            onClick={submit}
          >
            {missing.length
              ? "还有 " + missing.length + " 篇缺少日期"
              : "交给 Agent 整理 " + selected.length}
          </Button>
        </Modal>
      )}
    </main>
  );
}

function LocalText({ text, title }: { text: string; title: string }) {
  const header = text.match(/^---\r?\n([\s\S]*?)\r?\n(?:---|\.\.\.)\r?(?:\n|$)/);
  return (
    <>
      {header && (
        <details className="nb-sources mb-3">
          <summary>原稿元数据</summary>
          <pre className="whitespace-pre-wrap break-words">{header[1]}</pre>
        </details>
      )}
      <Ink text={text.slice(header?.[0].length ?? 0)} title={title} />
    </>
  );
}
