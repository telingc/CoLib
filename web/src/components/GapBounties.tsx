import { useState } from "react";
import { ArrowUpRight, Plus, Sparkles, X } from "lucide-react";
import type { BountyEntry, Reward } from "@/lib/types";
import { BountyForm } from "./BountyForm";
import { BountyReward } from "./BountyReward";
import { Button } from "./ui/button";

export function GapBounties({
  gapSlug,
  gap,
  entries,
  onSelect,
  onPublish,
  onCancel,
  onAttach,
  autoFocus,
}: {
  gapSlug: string;
  gap: string;
  entries: BountyEntry[];
  onSelect: (id: string) => void;
  onPublish?: (title: string, citation?: string, reward?: Reward, body?: string) => Promise<void>;
  onCancel?: () => void;
  onAttach?: () => void;
  autoFocus?: boolean;
}) {
  const [composing, setComposing] = useState(false);
  const matches = entries.filter((item) => item.gap_slug === gapSlug);
  const action = onAttach && (
    <Button
      variant="ghost"
      size="icon-xs"
      className="ml-auto text-muted-foreground"
      aria-label="将缺口加入 Agent 上下文"
      title="加入 Agent 上下文"
      onClick={onAttach}
    >
      <Sparkles />
    </Button>
  );
  if (!matches.length || composing) {
    return onPublish ? (
      <BountyForm
        gapSlug={gapSlug}
        gap={gap}
        autoFocus={autoFocus}
        action={action}
        onCancel={composing ? () => setComposing(false) : onCancel}
        onPublish={onPublish}
      />
    ) : null;
  }
  return (
    <section
      aria-label="相关悬赏"
      className="space-y-2 rounded-xl border border-border/65 bg-card/70 p-3"
    >
      <div className="flex items-center gap-2">
        <h3 className="text-sm font-semibold">相关悬赏</h3>
        <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">{gap}</span>
        {action}
        {onCancel && (
          <Button size="icon-xs" variant="ghost" aria-label="关闭相关悬赏" onClick={onCancel}>
            <X />
          </Button>
        )}
      </div>
      <div className="max-h-56 space-y-1 overflow-auto overscroll-contain">
        {matches.map((item) => (
          <button
            key={item.id}
            type="button"
            aria-haspopup="dialog"
            className="block w-full space-y-1 rounded-lg border border-border/60 bg-background p-2.5 text-left text-xs hover:border-ring/70"
            onClick={() => onSelect(item.id)}
          >
            <span className="flex items-center gap-2 text-[11px] text-muted-foreground">
              <span>{item.id}</span>
              {item.status === "solved"
                ? "已解决"
                : item.claimants?.length
                  ? item.claimants.length + " 人解答中"
                  : "待解"}
              <BountyReward reward={item.reward} />
              <ArrowUpRight className="ml-auto size-3.5" />
            </span>
            <span className="line-clamp-2 leading-relaxed [overflow-wrap:anywhere]">
              {item.title}
            </span>
          </button>
        ))}
      </div>
      {onPublish && (
        <Button variant="ghost" size="xs" onClick={() => setComposing(true)}>
          <Plus />
          另提一个问题
        </Button>
      )}
    </section>
  );
}
