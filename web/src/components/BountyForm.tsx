import { createContext, useContext, useState } from "react";
import type { Reward, RewardScope, PublishBounty } from "@/lib/types";
import { RewardPicker } from "@/components/BountyReward";
import { BountyMarkdownEditor, bodyError } from "./BountyMarkdownEditor";
import { X } from "lucide-react";
import { Button } from "@/components/ui/button";

interface Draft {
  title: string;
  body: string;
  citation: string;
  reward?: Reward;
  reward_scope?: RewardScope;
  pending: boolean;
  error: string;
}
type Drafts = Map<string, Draft>;
const DraftContext = createContext<[Drafts, React.Dispatch<React.SetStateAction<Drafts>>] | null>(
  null,
);

// Only mounted by the interactive panel. Nothing is persisted or sent while
// editing, even when the same gap is open on both the map and the board.
export function BountyDrafts({ children }: { children: React.ReactNode }) {
  const state = useState(() => new Map<string, Draft>());
  return <DraftContext.Provider value={state}>{children}</DraftContext.Provider>;
}

interface BountyFormProps {
  action?: React.ReactNode;
  gapSlug?: string;
  gap?: string;
  onPublish: PublishBounty;
  onCancel?: () => void;
  autoFocus?: boolean;
}

export function BountyForm({
  action,
  gap,
  gapSlug,
  onPublish,
  onCancel,
  autoFocus = true,
}: BountyFormProps) {
  const [drafts, setDrafts] = useContext(DraftContext)!;
  const key = gapSlug ?? gap ?? "";
  const initial = gap ? `补充概念页：${gap}` : "";
  const draft: Draft = drafts.get(key) ?? {
    title: initial,
    body: "",
    citation: "",
    error: "",
    pending: false,
  };
  const { title, body, citation, reward, pending, error } = draft;
  const dirty = title !== initial || Boolean(citation || reward || body);
  const update = (change?: Partial<Draft>) => {
    setDrafts((previous) => {
      const next = new Map(previous);
      if (change) next.set(key, { ...(previous.get(key) ?? draft), error: "", ...change });
      else next.delete(key);
      return next;
    });
  };
  const field = "w-full min-w-0 rounded-lg border bg-background px-3 py-2 text-xs";

  return (
    <div
      data-composer=""
      data-colib-draft={dirty || pending ? "" : undefined}
      className="space-y-2.5 rounded-xl border border-border/65 bg-card/70 p-3"
    >
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">{gap ? "为缺口发起悬赏" : "发布新问题"}</h3>
        {action}
        {onCancel && (
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label="关闭悬赏编辑"
            disabled={pending}
            onClick={onCancel}
          >
            <X />
          </Button>
        )}
      </div>
      <textarea
        rows={title.length > 36 ? 2 : 1}
        className={field}
        autoFocus={autoFocus}
        aria-label="悬赏问题描述"
        placeholder="想和同伴讨论什么问题？"
        value={title}
        disabled={pending}
        onChange={(event) => update({ title: event.target.value })}
      />
      <BountyMarkdownEditor
        key={key}
        value={body}
        disabled={pending}
        useHeading={!title.trim() || title === initial}
        onChange={(text, heading) => update({ body: text, ...(heading && { title: heading }) })}
      />
      <input
        className={field}
        aria-label="参考出处"
        placeholder="参考出处（可选）"
        value={citation}
        disabled={pending}
        onChange={(event) => update({ citation: event.target.value })}
      />
      <div className="flex flex-wrap items-center justify-between gap-2">
        <RewardPicker
          value={reward}
          scope={draft.reward_scope ?? "accepted"}
          onScope={(reward_scope) => update({ reward_scope })}
          disabled={pending}
          onChange={(value) => update({ reward: value })}
        />
        {error && (
          <p role="alert" className="text-xs break-words text-destructive">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-1.5">
          {dirty && (
            <Button
              variant="ghost"
              size="sm"
              className="text-xs text-muted-foreground"
              disabled={pending}
              onClick={() => update()}
            >
              {gap ? "恢复默认" : "清空草稿"}
            </Button>
          )}
          <Button
            size="sm"
            disabled={pending || !title.trim() || !!bodyError(body)}
            onClick={async () => {
              update({ pending: true });
              try {
                await onPublish({
                  title: title.trim(),
                  citation: citation.trim() || undefined,
                  reward,
                  reward_scope: reward ? (draft.reward_scope ?? "accepted") : undefined,
                  markdown_body: body.trim() ? body : undefined,
                });
                update();
              } catch (reason) {
                update({
                  pending: false,
                  error: reason instanceof Error ? reason.message : String(reason),
                });
              }
            }}
          >
            {pending ? "发布中…" : "发布悬赏"}
          </Button>
        </div>
      </div>
    </div>
  );
}
