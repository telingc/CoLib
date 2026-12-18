import { useRef, useState } from "react";
import { Check, ChevronDown, Loader2 } from "lucide-react";
import { Button } from "../ui/button";
import { Ink, Pages } from "./Content";
import { errorText, previewBody, type Call, type Draft, type Review, type Result } from "./types";

interface Props {
  drafts: Draft[];
  viewer: string;
  call: Call;
  close: (published: number, message?: string) => void;
}

// Explicit opt-in for independent new originals only. No revisions, existing
// Wiki edits, withdrawals or transcript approvals enter a bulk operation.
function ineligible(data: Review) {
  if (data.stale) return "内容已变化，请重新核对。";
  const raw = data.request?.raw;
  if (
    !raw ||
    raw.revision_of ||
    data.impact.raw_reused ||
    raw.kind === "handwritten" ||
    data.impact.pages.some((page) => page.policy !== "create")
  )
    return "修订、转写、合并和已发布的原稿需要单独核对。";
}

export function BatchReview({ drafts, viewer, call, close }: Props) {
  const [items, setItems] = useState<Record<string, Review>>({});
  const [open, setOpen] = useState<string>();
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState<string>();
  const [checking, setChecking] = useState<string>();
  const [warning, setWarning] = useState("");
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
      const data = items[id] ?? (await call<Review>({ action: "get", draft_id: id }));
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
    if (busy || submitting.current || !sorted.length || conflict) return;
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
          只发布勾选的新稿，按学习日期从早到晚处理。已有页面的修改需要逐篇确认。
        </p>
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
                          : "仅原稿"}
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
                      <summary>查看 Wiki 草稿 · {p.slug}</summary>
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
        <Button size="sm" disabled={!!busy || !sorted.length || conflict} onClick={publish}>
          <Check />
          {submitting.current
            ? "正在发布 " + completed + " / " + selected.length
            : "确认发布 " + selected.length + " 篇"}
        </Button>
      </div>
    </>
  );
}
