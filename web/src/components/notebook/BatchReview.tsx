import { useEffect, useMemo, useRef, useState } from "react";
import { CheckCheck, CloudUpload, LoaderCircle, X } from "lucide-react";
import { Button } from "../ui/button";
import { ToggleAll, useRangeSelection } from "./Selection";
import {
  errorText,
  requestKey,
  type Call,
  type Publication,
  type Review,
  type Shelf,
} from "./types";

type Summary = Pick<Review, "draft" | "impact" | "stale" | "guard"> & { bulk_eligible?: boolean };
type Checked = { items: Record<string, Summary>; quota?: Review["quota"] };
export const inFlight = (job?: Publication | null) =>
  job?.state === "queued" || job?.state === "writing";

interface Options {
  call: Call;
  shelf?: Shelf;
  pending: boolean;
  filter: string;
  locked: boolean;
  refresh: () => void;
  retry: () => void;
  onAccepted: () => void;
}

// The list owns selection. Only the exact guards checked by this member may
// cross the final confirmation boundary. A new revision never inherits a check.
export function usePublication({
  call,
  shelf,
  pending,
  filter,
  locked,
  refresh,
  retry,
  onAccepted,
}: Options) {
  const [checked, setChecked] = useState<Record<string, string>>({});
  const [snapshot, store] = useState<Checked>();
  const [warning, warn] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, load] = useState(false);
  const [attempt, rerun] = useState(0);
  const [sent, send] = useState<Publication>();
  const [uncertain, setUncertain] = useState(false);
  const running = useRef(false);
  const last = useRef<string | null>(null);
  const idempotency = useRef<{ values: string; key: string } | undefined>(undefined);
  const job = sent ?? shelf?.publication;
  const active = inFlight(job);
  const disabled = busy || active || locked || loading;
  const ids = useMemo(
    () => shelf?.pending.filter((d) => d.operation === "publish").map((d) => d.id) ?? [],
    [shelf],
  );
  const enabled = pending && ids.length > 1 && !active;
  const signature = enabled ? ids.join("|") : "";
  const rev = shelf?.clock?.rev;

  useEffect(() => {
    if (!shelf) return;
    send(undefined);
    // Only a new successful read can clear a connection failure. Retrying
    // still requires a click and reuses the same idempotency key.
    if (uncertain) {
      setUncertain(false);
      warn("");
      if (shelf.publication && shelf.publication.id === idempotency.current?.key) setChecked({});
    }
  }, [shelf]);
  useEffect(() => {
    if (!signature) {
      setChecked({});
      store(undefined);
      load(false);
      return;
    }
    let cancelled = false;
    load(true);
    void call<Checked>({ action: "batch", draft_ids: signature.split("|") })
      .then((data) => {
        if (cancelled) return;
        store(data);
        setChecked((prior) =>
          Object.fromEntries(
            Object.entries(prior).filter(
              ([id, guard]) =>
                data.items[id]?.bulk_eligible &&
                data.items[id]?.guard === guard &&
                !data.items[id]?.stale,
            ),
          ),
        );
        warn("");
      })
      .catch((e) => {
        if (cancelled) return;
        store(undefined);
        setChecked({});
        warn(errorText(e));
      })
      .finally(() => {
        if (!cancelled) load(false);
      });
    return () => {
      cancelled = true;
    };
  }, [call, signature, rev, attempt]);
  useEffect(() => {
    if (!active && !uncertain) return;
    const tick = () => {
      if (!document.hidden) retry();
    };
    const timer = window.setInterval(tick, 1600);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [active, retry, uncertain]);
  useEffect(() => {
    if (!job) return;
    if (!inFlight(job) && job.id !== last.current) {
      last.current = job.id;
      if (job.completed) refresh();
    }
  }, [job, refresh]);
  useEffect(() => {
    if (!busy) return;
    const guard = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = true;
    };
    window.addEventListener("beforeunload", guard);
    return () => window.removeEventListener("beforeunload", guard);
  }, [busy]);

  const q = filter.toLocaleLowerCase().trim();
  const shown =
    shelf?.pending.filter(
      (d) => d.operation === "publish" && d.title.toLocaleLowerCase().includes(q),
    ) ?? [];
  const items = snapshot?.items ?? {};
  const choices = shown
    .filter((d) => items[d.id]?.bulk_eligible && items[d.id]?.guard && !items[d.id]?.stale)
    .map((d) => ({ id: d.id, checked: checked[d.id] === items[d.id].guard }));
  const selected = choices
    .filter((c) => c.checked)
    .map((c) => items[c.id])
    .sort(
      (a, b) =>
        (a.impact.note_date ?? "").localeCompare(b.impact.note_date ?? "") ||
        a.draft.created.localeCompare(b.draft.created),
    );
  const paths = selected.flatMap(({ impact }) => [
    impact.raw_path,
    ...impact.pages.map((p) => p.slug),
  ]);
  const conflicts = paths.length !== new Set(paths.map((p) => p?.toLowerCase())).size;
  const remaining = snapshot?.quota?.remaining ?? Infinity;
  const limit = selected.length > remaining;
  const count = selected.length;
  function change(changes: { id: string; checked: boolean }[]) {
    if (disabled) return;
    const next = Object.fromEntries(selected.map((d) => [d.draft.id, d.guard]));
    for (const c of changes) {
      if (c.checked && items[c.id]?.bulk_eligible) next[c.id] = items[c.id].guard;
      else delete next[c.id];
    }
    setChecked(next);
  }
  const props = useRangeSelection(choices, change);

  async function publish() {
    if (disabled || running.current || conflicts || !count || limit) return;
    running.current = true;
    setBusy(true);
    warn("");
    const list = selected.map((r) => ({ draft_id: r.draft.id, guard: r.guard }));
    const values = JSON.stringify(list);
    if (idempotency.current?.values !== values)
      idempotency.current = { values, key: requestKey("batch") };
    const batch_id = idempotency.current.key;
    try {
      const reply = await call<Publication>({ action: "publish_batch", batch_id, items: list });
      if (reply?.id !== batch_id) throw Error("尚未收到有效回执。");
      send(reply);
      setChecked({});
      setUncertain(false);
      onAccepted();
    } catch (e) {
      // Only query after a lost reply. Do not automatically create another job.
      try {
        const current = await call<Shelf>({ action: "list" });
        if (current.publication?.id === batch_id) {
          send(current.publication);
          setChecked({});
          setUncertain(false);
          onAccepted();
        } else warn(errorText(e));
      } catch {
        setUncertain(true);
        warn("暂时无法核对发布回执，请恢复连接后刷新。");
      }
    } finally {
      running.current = false;
      setBusy(false);
      retry();
    }
  }
  async function control() {
    if (running.current || !job) return;
    running.current = true;
    setBusy(true);
    try {
      const reply = await call<Publication>({
        action: active ? "stop_batch" : "dismiss_batch",
        batch_id: job.id,
      });
      send(active ? reply : undefined);
      warn("");
    } catch (e) {
      warn(errorText(e));
    } finally {
      setBusy(false);
      running.current = false;
      retry();
    }
  }
  const check = (id: string, title: string) => {
    if (!enabled) return null;
    const item = items[id];
    const row = choices.find((c) => c.id === id);
    return row ? (
      <input {...props(row)} aria-label={"选择「" + title + "」"} disabled={disabled} />
    ) : (
      <input
        type="checkbox"
        aria-label={"选择「" + title + "」"}
        disabled
        title={item ? "需单独核对" : "正在核对"}
      />
    );
  };
  const reason = (id: string) => {
    if (job?.pending.includes(id)) return job.pending[0] === id ? "发布中" : "等待发布";
    const item = items[id];
    if (!enabled || !item || item.bulk_eligible) return "";
    return item.stale
      ? "内容已变化，请重新核对。"
      : !item.impact.pages.length
        ? "请先在这篇笔记中完成 Wiki 整理。"
        : "需单独核对";
  };
  const select = enabled && shown.length > 0 && (
    <div className="nb-select">
      <ToggleAll
        rows={choices}
        change={change}
        disabled={disabled}
        label={q ? "全选搜索结果" : "全选可批量发布的笔记"}
      />
      {loading ? (
        <LoaderCircle className="size-3 animate-spin" />
      ) : (
        count > 0 && <span>已选 {count} 篇</span>
      )}
    </div>
  );
  const footer = (
    <>
      {busy && (
        <div role="status" className="nb-progress">
          <LoaderCircle className="animate-spin" />
          等待服务器回执，请先保持页面打开。
        </div>
      )}
      {!busy && job && (
        <div className="nb-progress" role="status">
          {active ? <CloudUpload /> : <CheckCheck />}
          <div className="flex-1 min-w-0">
            <strong>
              {active
                ? "服务器已接收 · 已发布 " + job.completed + " / " + job.total
                : "已发布 " + job.completed + " 篇笔记"}
            </strong>
            {active ? (
              <small>现在可以退出，服务器会继续发布。</small>
            ) : (
              job.message && <small>{job.message}</small>
            )}
          </div>
          <Button
            aria-label={active ? "停止后续发布" : "收起发布结果"}
            variant="ghost"
            size="sm"
            onClick={() => void control()}
            disabled={locked}
          >
            {active ? "停止后续" : <X />}
          </Button>
          {active && <progress max={job.total} value={job.completed} aria-label="发布进度" />}
        </div>
      )}
      {warning && (
        <div className="nb-error" role="alert">
          {warning}
          <Button
            size="xs"
            variant="ghost"
            onClick={() => {
              rerun((i) => i + 1);
              retry();
              if (!uncertain) warn("");
            }}
          >
            重新核对
          </Button>
        </div>
      )}
      {!busy && enabled && count > 0 && (
        <div className="nb-progress nb-bulk">
          <div className="flex-1 min-w-0">
            {limit ? (
              <>
                <span>当前还能发布 {remaining} 篇，其余保留在待确认区。</span>
                <div>
                  <Button
                    variant="ghost"
                    size="xs"
                    disabled={disabled}
                    onClick={() => rerun((i) => i + 1)}
                  >
                    刷新可用次数
                  </Button>
                  {remaining > 0 && (
                    <Button
                      variant="outline"
                      size="xs"
                      disabled={disabled}
                      onClick={() =>
                        setChecked(
                          Object.fromEntries(
                            selected.slice(0, remaining).map((d) => [d.draft.id, d.guard]),
                          ),
                        )
                      }
                    >
                      只选最早的 {remaining} 篇
                    </Button>
                  )}
                </div>
              </>
            ) : conflicts ? (
              "选中的笔记有重复的原稿或 Wiki，请逐篇核对。"
            ) : (
              "按学习日期发布所选原稿与 Wiki。"
            )}
          </div>
          <Button
            size="sm"
            disabled={disabled || limit || conflicts || uncertain}
            onClick={() => void publish()}
          >
            确认发布 {count} 篇
          </Button>
        </div>
      )}
    </>
  );
  return { select, check, reason, footer, busy, active, count, clear: () => setChecked({}) };
}
