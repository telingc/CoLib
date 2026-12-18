import { useLayoutEffect, useRef, useState } from "react";
import {
  BookOpen,
  Check,
  ChevronDown,
  CircleCheck,
  CornerDownRight,
  Gift,
  Send,
} from "lucide-react";
import { memberInk } from "@/lib/memberColors";
import type { AnswerThread, BountyEntry, BountyReply, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";
import { MarkdownRenderer } from "./MarkdownRenderer";
import { BountyMarkdownEditor, bodyError } from "./BountyMarkdownEditor";
import { Button } from "./ui/button";

export interface ReplyDraft {
  action: "submit" | "accept" | "request_changes";
  memberId: string;
  submissionId?: string;
  bodySha?: string;
  text: string;
  discard?: boolean;
}

interface DiscussionProps {
  entry: BountyEntry;
  members: Record<string, DashboardMember>;
  isDark: boolean;
  focusMember?: string;
  canDecide: boolean;
  onRespond: (draft: ReplyDraft) => void;
  onRead?: (slug: string, section?: string) => boolean;
  onOpenExternal?: (url: string) => void;
}

function ReplyText({
  item,
  members,
  onRead,
  onOpenExternal,
}: Pick<DiscussionProps, "members" | "onRead" | "onOpenExternal"> & { item: BountyReply }) {
  const [linkError, setLinkError] = useState(false);
  const open = onRead && ((slug: string, section?: string) => setLinkError(!onRead(slug, section)));
  const reply = item.kind !== "submit";
  return (
    <div className={cn("min-w-0 text-[13px]", reply && "border-l-2 border-foreground/15 pl-3")}>
      {reply && (
        <div className="mb-1 flex items-center gap-1 text-xs font-medium text-muted-foreground">
          <CornerDownRight className="size-3.5" />
          {members[item.actor_id]?.display_name ?? item.actor_id}
          {item.kind === "accept" ? " 的采纳理由" : " 希望补充"}
        </div>
      )}
      {item.message && (
        <MarkdownRenderer
          markdown={item.message}
          omitImages
          onSelectWikiSlug={open}
          onOpenExternal={onOpenExternal}
        />
      )}
      {item.solution_slug && (
        <Button
          variant="link"
          className="max-w-full p-0"
          size="xs"
          disabled={!open}
          onClick={() => open?.(item.solution_slug!)}
        >
          <BookOpen />
          <span className="truncate">解答页 · {item.solution_slug}</span>
        </Button>
      )}
      {linkError && (
        <p role="alert" className="text-xs text-muted-foreground">
          没有找到唯一的关联笔记，请核对链接。
        </p>
      )}
    </div>
  );
}

function Thread({ thread, ...props }: DiscussionProps & { thread: AnswerThread }) {
  const { entry, members, isDark, canDecide, onRespond } = props;
  const [expanded, setExpanded] = useState(false);
  const latest = (entry.discussion ?? []).filter((item) => item.member_id === thread.member_id);
  const cut = latest.findIndex((item) => item.submission_id === thread.submission_id);
  const profile = members[thread.member_id];
  const name = profile?.display_name ?? thread.member_id;
  const accepted = thread.status === "accepted";
  const pending = thread.status === "submitted";
  const answer = (action: "request_changes" | "accept") =>
    onRespond({
      action,
      memberId: thread.member_id,
      submissionId: thread.submission_id,
      bodySha: entry.body_sha,
      text: "",
    });
  return (
    <article
      aria-label={name + " 的方案"}
      data-thread={thread.member_id}
      className={cn(
        "space-y-3 rounded-xl border p-3 sm:p-3.5",
        accepted
          ? "border-emerald-700/20 bg-emerald-500/5 dark:border-emerald-400/25"
          : "bg-card/60",
      )}
    >
      <header className="flex flex-wrap items-center gap-2 text-xs">
        <span className="size-2 rounded-full" style={{ background: memberInk(profile, isDark) }} />
        <span className="font-semibold">{name}</span>
        {thread.round > 1 && <span className="text-muted-foreground">第 {thread.round} 轮</span>}
        <span
          className={cn(
            "ml-auto inline-flex items-center gap-1 font-medium",
            accepted ? "text-emerald-800 dark:text-emerald-300" : "text-muted-foreground",
          )}
        >
          {accepted && <CircleCheck className="size-3.5" />}
          {accepted
            ? "已采纳"
            : thread.stale
              ? "需重新提交"
              : !pending
                ? "待补充"
                : entry.status === "solved"
                  ? "已提交"
                  : "待回应"}
        </span>
        {thread.rewarded && (
          <span className="inline-flex items-center gap-1 text-amber-800 dark:text-amber-300">
            <Gift className="size-3.5" />
            可领奖
          </span>
        )}
      </header>
      {cut > 0 && (
        <>
          <button
            type="button"
            aria-expanded={expanded}
            onClick={() => setExpanded((v) => !v)}
            className="inline-flex items-center gap-1 py-0.5 text-xs text-muted-foreground hover:text-foreground"
          >
            <ChevronDown
              className={cn("size-3.5 transition-transform", expanded && "rotate-180")}
            />
            {expanded ? "收起之前的讨论" : "查看之前的讨论"}
          </button>
          {expanded && (
            <div className="space-y-3 border-b pb-3">
              {latest.slice(0, cut).map((item) => (
                <div key={item.kind + item.submission_id} className="space-y-1">
                  <time className="text-[11px] text-muted-foreground" dateTime={item.created_at}>
                    {new Date(item.created_at).toLocaleString("zh-CN")}
                  </time>
                  <ReplyText {...props} item={item} />
                </div>
              ))}
            </div>
          )}
        </>
      )}
      {latest
        .slice(Math.max(cut, 0))
        .filter((item) => item.kind !== "accept" || item.message)
        .map((item) => (
          <ReplyText key={item.kind + item.submission_id} {...props} item={item} />
        ))}
      {thread.stale && (
        <p className="text-xs text-muted-foreground">
          题面或关联的解答页已更新。请按最新版本重新提交。
        </p>
      )}
      {canDecide && pending && (
        <div className="flex flex-wrap justify-end gap-1.5">
          <Button variant="ghost" size="sm" onClick={() => answer("request_changes")}>
            请求补充
          </Button>
          <Button size="sm" disabled={thread.stale} onClick={() => answer("accept")}>
            <Check />
            采纳方案
          </Button>
        </div>
      )}
    </article>
  );
}

export function BountyDiscussion(props: DiscussionProps) {
  const { entry, focusMember } = props;
  const root = useRef<HTMLElement>(null);
  const focused = useRef(false);
  const threads = entry.answers?.threads ?? [];
  useLayoutEffect(() => {
    if (!focusMember || focused.current || !entry.discussion) return;
    const target = Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-thread]") ?? [],
    ).find((el) => el.dataset.thread === focusMember);
    if (target) {
      focused.current = true;
      target.scrollIntoView({ block: "nearest" });
    }
  }, [focusMember, entry.discussion]);
  if (!entry.discussion?.length || !threads.length) return null;
  return (
    <section ref={root} className="mt-5 space-y-2.5" aria-label="方案与讨论">
      <h3 className="text-sm font-semibold">方案与讨论</h3>
      {threads.map((thread) => (
        <Thread key={thread.member_id} {...props} thread={thread} />
      ))}
    </section>
  );
}

export function ReplyComposer({
  draft,
  disabled,
  stale,
  name,
  onChange,
  onCancel,
  onSubmit,
}: {
  draft: ReplyDraft;
  disabled: boolean;
  stale: boolean;
  name: string;
  onChange: (draft: ReplyDraft) => void;
  onCancel: () => void;
  onSubmit: () => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const submit = draft.action === "submit";
  const accept = draft.action === "accept";
  const label = accept ? "采纳理由" : "补充要求";
  useLayoutEffect(() => {
    const target = root.current;
    target?.querySelector("textarea")?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: "nearest" });
  }, []);
  const update = (text: string) => onChange({ ...draft, text, discard: false });
  const invalid = bodyError(draft.text, submit ? "方案" : label);
  return (
    <div
      ref={root}
      data-colib-draft=""
      className="mt-4 space-y-3 rounded-xl border bg-card p-3 shadow-sm"
    >
      {!submit && (
        <>
          <h3 className="text-sm font-semibold">
            {accept ? "采纳 " + name + " 的方案" : "请 " + name + " 补充方案"}
          </h3>
          {accept && (
            <p className="text-xs leading-relaxed text-muted-foreground">
              采纳后会通知对方。悬赏保持开放，你可以继续采纳其他方案，也可以稍后归档。
            </p>
          )}
        </>
      )}
      {submit ? (
        <BountyMarkdownEditor answer value={draft.text} disabled={disabled} onChange={update} />
      ) : (
        <textarea
          aria-label={label}
          rows={3}
          value={draft.text}
          disabled={disabled}
          placeholder={
            accept ? "写下这份方案打动你的地方（可选）" : "希望对方补充哪一步？可以使用 Markdown。"
          }
          onChange={(e) => update(e.target.value)}
          className="w-full rounded-lg border bg-background px-3 py-2 text-sm"
        />
      )}
      {!submit && invalid && (
        <p role="alert" className="text-xs text-destructive">
          {invalid}
        </p>
      )}
      {stale && (
        <p role="alert" className="text-xs text-destructive">
          题面或方案已更新。请先复制草稿，退出编辑后核对新版本。
        </p>
      )}
      <div className="flex flex-wrap items-center justify-end gap-1.5">
        {draft.discard ? (
          <>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onChange({ ...draft, discard: false })}
            >
              继续编辑
            </Button>
            <Button size="sm" variant="destructive" onClick={onCancel}>
              放弃草稿
            </Button>
          </>
        ) : (
          <>
            <Button size="sm" variant="ghost" disabled={disabled} onClick={onCancel}>
              取消
            </Button>
            <Button
              size="sm"
              disabled={disabled || stale || !!invalid || (!accept && !draft.text.trim())}
              onClick={onSubmit}
            >
              {accept ? <Check /> : <Send />}
              {disabled ? "发送中…" : submit ? "确认提交" : accept ? "确认采纳" : "发送请求"}
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
