import { useRef, useState } from "react";
import { Check, ChevronDown, Loader2 } from "lucide-react";
import { Button } from "../ui/button";
import { Ink, Pages } from "./Content";
import { errorText, previewBody, type Call, type Draft, type Review, type Result } from "./types";

type BatchItem = Review & { bulk_eligible?: boolean };

interface Props {
  drafts: Draft[];
  viewer: string;
  call: Call;
  close: (published: number, message?: string) => void;
}

// Explicit opt-in for independent new originals only. No revisions, existing
// Wiki edits, withdrawals or transcript approvals enter a bulk operation.
function ineligible(data: BatchItem) {
  if (data.stale) return "内容已变化，请重新核对。";
  if (data.bulk_eligible === true) return;
  const raw = data.request?.raw;
  if ((raw || data.impact.raw_path) && !data.impact.pages.length)
    return "请先在这篇笔记中完成 Wiki 整理。";
  if (
    data.edit ||
    !raw ||
    raw.revision_of ||
    data.impact.raw_reused ||
    raw.kind === "handwritten" ||
    data.impact.pages.some((page) => page.policy !== "create")
  )
    return "修改中、修订、转写及合并的笔记请单独核对。";
}

export function BatchReview({ drafts, viewer, call, close }: Props) {
  const [items, setItems] = useState<Record<string, BatchItem>>({});
  const [open, setOpen] = useState<string>();
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState<string>();
  const [checking, setChecking] = useState<string>();
  const [warning, setWarning] = useState("");
  const [quota, setQuota] = useState<Review["quota"]>();
  const [completed, setCompleted] = useState(0);
  const submitting = useRef(false);
  const sorted = selected
    .map((id) => items[id])
    .sort(
      (a, b) =>
        (a.impact.note_date ?? "").localeCompare(b.impact.note_date ?? "") ||
        a.draft.created.localeCompare(b.draft.created),
    );
  const paths = sorted.flatMap(({ impact }) => [
    impact.raw_path,
    ...impact.pages.map((p) => p.slug),
  ]);
  const conflict = paths.length !== new Set(paths.map((p) => p?.toLowerCase())).size;
  const available = quota?.remaining ?? Infinity;
  const overLimit = sorted.length > available;
  async function selectAll(recheck = false) {
    if (busy || submitting.current) return;
    setWarning("");
    setBusy("all");
    try {
      const ids = recheck ? selected : drafts.map((d) => d.id);
      const result = await call<{ items: Record<string, BatchItem>; quota?: Review["quota"] }>({
        action: "batch",
        draft_ids: ids,
      });
      const candidates = ids.filter((id) => {
        const item = result.items[id];
        return item?.draft.id === id && item.bulk_eligible === true && !!item.guard && !item.stale;
      });
      setOpen(undefined);
      setQuota(result.quota);
      setItems((prior) => ({ ...prior, ...result.items }));
      setSelected(candidates);
      if (!candidates.length) setWarning("没有可批量发布的新笔记，请逐篇核对。");
    } catch (e) {
      setWarning(errorText(e));
    } finally {
      setBusy(undefined);
    }
  }
  async function inspect(id: string, choose: boolean) {
    if (busy || submitting.current) return;
    setWarning("");
    if (choose && selected.includes(id)) {
      setSelected((keys) => keys.filter((k) => k !== id));
      return;
    }
    if (!choose && open === id) {
      setOpen(undefined);
      return;
    }
    setBusy(id);
    if (choose) setChecking(id);
    try {
      const prior = items[id];
      const data = prior?.request ? prior : await call<Review>({ action: "get", draft_id: id });
      if (!prior?.request && data.quota) setQuota(data.quota);
      if (selected.includes(id) && (prior?.guard !== data.guard || ineligible(data))) {
        setSelected((keys) => keys.filter((key) => key !== id));
        setWarning("这篇笔记有变化，已取消选择，请重新核对。");
      }
      setItems((prev) => ({ ...prev, [id]: data }));
      setOpen(id);
      if (choose && !ineligible(data)) setSelected((keys) => [...keys, id]);
    } catch (e) {
      setWarning(errorText(e));
    } finally {
      setChecking(undefined);
      setBusy(undefined);
    }
  }
  async function publish() {
    if (busy || submitting.current || !sorted.length || conflict || overLimit) return;
    submitting.current = true;
    setWarning("");
    let count = 0;
    for (const d of sorted) {
      setBusy(d.draft.id);
      try {
        const r = await call<Result>({ action: "confirm", draft_id: d.draft.id, guard: d.guard });
        if (r.status !== "confirmed") throw Error("请先核对这篇的回执。");
        setCompleted(++count);
        if (r.sync_pending) {
          close(count, "已保存 " + count + " 篇，Git 同步待重试，后续项目已暂停。");
          return;
        }
      } catch (e) {
        close(
          count,
          "已确认 " + count + " 篇。在「" + d.draft.title + "」处停止，请核对状态。" + errorText(e),
        );
        return;
      }
    }
    close(count);
  }
  return (
    <>
      <div className="nb-heading">
        <h2>批量核对</h2>
        <p className="nb-muted mt-2">
          按学习日期从早到晚发布。修订、转写和修改已有 Wiki 需要单独确认。
        </p>
        <div className="mt-3 flex items-center gap-2">
          <Button
            size="xs"
            variant="outline"
            disabled={!!busy || !drafts.length}
            onClick={() => void selectAll()}
          >
            {busy === "all" && <Loader2 className="animate-spin" />}
            全选可批量发布的笔记
          </Button>
          {!!selected.length && (
            <Button
              size="xs"
              variant="ghost"
              disabled={!!busy}
              onClick={() => {
                setSelected([]);
                setWarning("");
              }}
            >
              取消全选
            </Button>
          )}
        </div>
      </div>
      <div className="nb-body">
        {drafts.map((d) => {
          const item = items[d.id];
          const reason = item && ineligible(item);
          return (
            <div key={d.id} className="nb-batch-row">
              <div className="flex items-center gap-3">
                <input
                  type="checkbox"
                  aria-label={"选择「" + d.title + "」"}
                  checked={checking === d.id || selected.includes(d.id)}
                  aria-busy={checking === d.id}
                  className="size-4 shrink-0 accent-foreground"
                  disabled={!!busy || !!reason}
                  onChange={() => void inspect(d.id, true)}
                />
                <button
                  className="flex min-w-0 flex-1 items-center gap-3 text-left"
                  aria-expanded={open === d.id}
                  onClick={() => void inspect(d.id, false)}
                  disabled={!!busy}
                >
                  <div className="min-w-0 flex-1">
                    <b className="font-medium">{d.title}</b>
                    {item && (
                      <p className="nb-muted">
                        {item.impact.note_date} ·{" "}
                        {item.impact.pages.length
                          ? item.impact.pages.length + " 页 Wiki"
                          : "待整理 Wiki"}
                      </p>
                    )}
                    {d.reason && <p className="nb-muted mt-1">{d.reason}</p>}
                  </div>
                  {busy === d.id ? (
                    <Loader2 className="size-4 animate-spin" />
                  ) : (
                    <ChevronDown className="size-4 shrink-0" />
                  )}
                </button>
              </div>
              {reason && <p className="nb-muted mt-2">{reason}</p>}
              {open === d.id && item && (
                <div className="mt-4">
                  {item.request?.raw && (
                    <Ink text={item.request.raw.content} title={item.impact.title} />
                  )}
                  {!!item.impact.pages.length && <Pages pages={item.impact.pages} />}
                  {item.request?.wiki_updates?.map((p, index) => (
                    <details key={p.slug} className="nb-sources">
                      <summary>查看 Wiki 建议 · {p.slug}</summary>
                      <Ink text={previewBody(p, item.impact, viewer)} />
                      {item.impact.pages[index].sources?.map((path) => (
                        <p key={path}>{path}</p>
                      ))}
                      <p>{p.tags.join(" · ")}</p>
                      <p>{p.citations.join(" · ")}</p>
                    </details>
                  ))}
                </div>
              )}
            </div>
          );
        })}
      </div>
      {overLimit && !warning && (
        <div className="nb-muted flex flex-wrap items-center gap-2 px-4 py-2" role="status">
          <span>
            {available
              ? "当前还能发布 " + available + " 篇，其余保留在待确认区。"
              : "本小时的写入次数已用完。"}
            {!!quota?.next_in_seconds &&
              "约 " + Math.max(1, Math.round(quota.next_in_seconds / 60)) + " 分钟后恢复一次。"}
          </span>
          {available > 0 && (
            <Button
              size="xs"
              variant="outline"
              disabled={!!busy}
              onClick={() => setSelected(sorted.slice(0, available).map((d) => d.draft.id))}
            >
              只选最早的 {available} 篇
            </Button>
          )}
          <Button size="xs" variant="ghost" disabled={!!busy} onClick={() => void selectAll(true)}>
            刷新可用次数
          </Button>
        </div>
      )}
      {(warning || conflict) && (
        <p role="alert" className="nb-error">
          {warning || "所选内容有重叠的原稿或 Wiki，请分别核对后合并。"}
        </p>
      )}
      <div className="nb-actions">
        <Button size="sm" variant="ghost" disabled={!!busy} onClick={() => close(0)}>
          返回待确认
        </Button>
        <div className="flex-1" />
        <Button
          size="sm"
          disabled={!!busy || !sorted.length || conflict || overLimit}
          onClick={publish}
        >
          <Check />
          {submitting.current
            ? "正在发布 " + completed + " / " + selected.length
            : "确认发布 " + selected.length + " 篇"}
        </Button>
      </div>
    </>
  );
}
