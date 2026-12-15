import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowUpRight, Check, Layers } from "lucide-react";
import { HalftoneGeoCover } from "@/components/HalftoneGeoCover";
import { Button } from "@/components/ui/button";
import type { BountyEntry, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface BountiesCardProps {
  bounties: BountyEntry[];
  memberMap: Record<string, DashboardMember>;
  filterMemberId?: string | null;
  hoveredMemberId?: string | null;
  activeBountyId?: string | null;
  isDark: boolean;
  compact?: boolean;
  onSelectBounty?: (bountyId: string) => void;
  onClaim?: (bountyId: string) => void;
  onOpenAllBounties?: () => void;
}

export function BountiesCard({
  bounties,
  memberMap,
  filterMemberId = null,
  hoveredMemberId = null,
  activeBountyId = null,
  isDark,
  compact = false,
  onSelectBounty,
  onClaim,
  onOpenAllBounties,
}: BountiesCardProps) {
  const gridRef = useRef<HTMLDivElement | null>(null);
  const [gridWidth, setGridWidth] = useState<number>(compact ? 340 : 540);

  useEffect(() => {
    const el = gridRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    setGridWidth(el.getBoundingClientRect().width || (compact ? 340 : 540));
    const obs = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w && w > 0) setGridWidth(w);
    });
    obs.observe(el);
    return () => obs.disconnect();
  }, [compact]);

  const activeMember = hoveredMemberId ?? filterMemberId;

  const { topThree, openCount, extraCount } = useMemo(() => {
    const sorted = [...bounties].sort((a, b) => {
      const sa = a.status === "open" ? 0 : 1;
      const sb = b.status === "open" ? 0 : 1;
      if (sa !== sb) return sa - sb;
      return (b.created_at || "").localeCompare(a.created_at || "");
    });
    return {
      topThree: sorted.slice(0, 3),
      openCount: bounties.filter((b) => b.status === "open").length,
      extraCount: Math.max(0, sorted.length - 3),
    };
  }, [bounties]);

  const colsClass = gridWidth >= 270 ? "grid-cols-2" : "grid-cols-1";

  return (
    <section aria-label="问题悬赏" ref={gridRef} className="w-full">
      {topThree.length === 0 ? (
        <div
          onClick={onOpenAllBounties}
          className={cn(
            "flex flex-col items-center justify-center gap-1.5 rounded-xl bg-card/45 py-6 text-center text-xs text-muted-foreground",
            onOpenAllBounties && "cursor-pointer transition-colors hover:bg-card/75",
          )}
        >
          <Layers className="size-4 opacity-70" />
          <span>暂无悬赏 · 点击进入悬赏广场</span>
        </div>
      ) : (
        <div className={cn("grid gap-2.5", colsClass)}>
          {topThree.map((b) => {
            const am = memberMap[b.author_id];
            const sm = b.solved_by ? memberMap[b.solved_by] : null;
            const authorColor = am
              ? isDark
                ? am.dark_color
                : am.light_color
              : "#64748b";
            const solverColor = sm
              ? isDark
                ? sm.dark_color
                : sm.light_color
              : authorColor;
            const solved = b.status === "solved";
            const dimmed =
              Boolean(activeMember) &&
              b.author_id !== activeMember &&
              b.solved_by !== activeMember;
            const isActive = activeBountyId === b.id;

            return (
              <div
                key={b.id}
                onClick={() => onSelectBounty?.(b.id)}
                className={cn(
                  "flex flex-col overflow-hidden rounded-xl bg-card/60 transition-all duration-200 hover:bg-card/90",
                  onSelectBounty && "cursor-pointer",
                  isActive && "ring-1 ring-ring",
                  dimmed && "opacity-30",
                )}
              >
                <div className="relative aspect-[2/1] w-full overflow-hidden bg-muted/30">
                  {b.image ? (
                    <img
                      src={b.image}
                      alt={b.title}
                      className="h-full w-full object-cover"
                    />
                  ) : (
                    <HalftoneGeoCover
                      seed={`${b.id}:${b.title}:${b.author_id}`}
                      accentColor={authorColor}
                      isDark={isDark}
                      className="h-full w-full"
                    />
                  )}

                  <span className="absolute top-2 left-2 rounded-md bg-background/80 px-1.5 py-0.5 font-mono text-[10px] font-medium backdrop-blur-xs">
                    {b.id}
                  </span>

                  {solved && (
                    <span className="absolute top-2 right-2 inline-flex items-center gap-1 rounded-full bg-background/85 px-2 py-0.5 text-[10px] font-medium backdrop-blur-xs">
                      <span
                        className="size-1.5 rounded-full"
                        style={{ background: solverColor }}
                      />
                      <Check className="size-2.5" />
                      <span>{sm ? sm.display_name : b.solved_by}</span>
                    </span>
                  )}
                </div>

                <div className="flex flex-1 flex-col justify-between gap-2 p-2.5">
                  <div className="space-y-1">
                    <p className="line-clamp-2 text-xs font-medium leading-snug sm:text-[13px]">
                      {b.title}
                    </p>
                    {b.citation && (
                      <p className="truncate font-mono text-[10px] text-muted-foreground">
                        {b.citation}
                      </p>
                    )}
                  </div>

                  <div className="flex items-center justify-between gap-2 pt-0.5">
                    <div className="flex min-w-0 items-center gap-1.5 text-[11px] text-muted-foreground">
                      <span
                        className="size-2 shrink-0 rounded-full"
                        style={{ background: authorColor }}
                      />
                      <span className="truncate font-medium text-foreground/85">
                        {am ? am.display_name : b.author_id}
                      </span>
                    </div>

                    {onClaim && !solved && (
                      <Button
                        variant="secondary"
                        size="xs"
                        className="h-6 shrink-0 px-2 text-[11px]"
                        onClick={(e) => {
                          e.stopPropagation();
                          onClaim(b.id);
                        }}
                      >
                        接榜
                      </Button>
                    )}
                  </div>
                </div>
              </div>
            );
          })}

          {/* 4th tile: Gateway to complete bounties workspace */}
          <button
            type="button"
            onClick={() => onOpenAllBounties?.()}
            className="group flex cursor-pointer flex-col overflow-hidden rounded-xl bg-card/55 text-left transition-all duration-200 hover:bg-card/90"
          >
            <div className="relative aspect-[2/1] w-full overflow-hidden bg-muted/30">
              <HalftoneGeoCover
                seed={`colib-more-bounties-${bounties.length}`}
                accentColor={isDark ? "#94a3b8" : "#475569"}
                isDark={isDark}
                className="h-full w-full opacity-80 transition-opacity group-hover:opacity-100"
              />
              <span className="absolute top-2 right-2 inline-flex size-6 items-center justify-center rounded-full bg-background/85 text-foreground backdrop-blur-xs transition-transform group-hover:translate-x-0.5 group-hover:-translate-y-0.5">
                <ArrowUpRight className="size-3.5" />
              </span>
            </div>

            <div className="flex flex-1 flex-col justify-between gap-1.5 p-2.5">
              <div className="space-y-0.5">
                <p className="text-xs font-semibold sm:text-[13px]">
                  更多悬赏
                </p>
                <p className="text-[11px] text-muted-foreground">
                  {extraCount > 0
                    ? `还有 ${extraCount} 条问题等待探索`
                    : "进入完整悬赏列表与发榜"}
                </p>
              </div>
              <div className="flex items-center justify-between font-mono text-[10px] text-muted-foreground">
                <span>待解 {openCount}</span>
                <span>共 {bounties.length} 条</span>
              </div>
            </div>
          </button>
        </div>
      )}
    </section>
  );
}
