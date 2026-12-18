import { useEffect, useRef, useState } from "react";
import type { BountyResult, UpdateBounty } from "@/lib/bounties";
import type { BountyEntry } from "@/lib/types";

// Share a single lazy read between the question, every reply, and the
// notification. The dashboard and list responses never carry the transcript.
export function useBountyContent(
  entry: BountyEntry,
  update: UpdateBounty | undefined,
  graph: number | undefined,
  noticeId: number | undefined,
  celebrate: () => void,
) {
  const [cache, setCache] = useState<{ detail: BountyEntry; graph?: number }>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [opened, setOpened] = useState<number>();
  const pending = useRef<{ key: string; request: Promise<BountyResult> } | undefined>(undefined);
  const latest = useRef(entry);
  latest.current = entry;
  const onCelebrate = useRef(celebrate);
  onCelebrate.current = celebrate;

  const saved = cache?.detail;
  const linked = entry.answers?.threads.some((t) => t.solution_slug && t.status !== "accepted");
  const version = linked ? graph : undefined;
  const body =
    entry.markdown_body ?? (saved?.body_sha === entry.body_sha ? saved?.markdown_body : undefined);
  const sameAnswers =
    saved?.answers?.sha === entry.answers?.sha &&
    saved?.body_sha === entry.body_sha &&
    cache?.graph === version;
  const discussion = entry.discussion ?? (sameAnswers ? saved?.discussion : undefined);
  const answers = sameAnswers && discussion ? (saved?.answers ?? entry.answers) : entry.answers;
  const notice = noticeId !== opened ? noticeId : undefined;
  const needed = !!((entry.body_sha && !body) || (entry.answers && !discussion) || notice);
  const key = JSON.stringify([
    entry.id,
    entry.body_sha,
    entry.answers?.sha,
    version,
    notice,
    attempt,
  ]);

  useEffect(() => {
    if (!needed || !update) return;
    let live = true;
    const summary = latest.current;
    setError("");
    if (pending.current?.key !== key) {
      pending.current = {
        key,
        request: update(summary, "detail", notice ? { notice_id: notice } : undefined),
      };
    }
    // A StrictMode remount must not race itself to consume the same receipt.
    pending.current.request
      .then((fresh) => {
        if (!live) return;
        if (notice) {
          setOpened(notice);
          if (fresh.celebrate) onCelebrate.current();
        }
        if (fresh.body_sha !== summary.body_sha || fresh.answers?.sha !== summary.answers?.sha) {
          window.dispatchEvent(new Event("colib-written"));
          throw new Error("悬赏有新内容，请同步后重试。");
        }
        if (
          (fresh.body_sha && !fresh.markdown_body) ||
          (fresh.answers && !fresh.discussion?.length)
        ) {
          throw new Error("没有收到完整内容，请重试。");
        }
        setCache({ detail: fresh, graph: version });
      })
      .catch((reason) => {
        if (live) setError(reason instanceof Error ? reason.message : "无法读取悬赏，请重试。");
      });
    return () => {
      live = false;
    };
  }, [key, needed, notice, update, version]);

  return {
    full: { ...entry, markdown_body: body, answers, discussion },
    pending: needed,
    error: needed ? error : "",
    retry: () => setAttempt((i) => i + 1),
    onSaved: (detail: BountyEntry) => setCache({ detail, graph: version }),
  };
}
