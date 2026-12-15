import { useEffect, useRef, useState } from "react";
import { Check, HelpCircle } from "lucide-react";
import { FieldLineCover } from "@/components/FieldLineCover";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import type { BountyEntry, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface BountiesCardProps {
  bounties: BountyEntry[];
  memberMap: Record<string, DashboardMember>;
  filterMemberId?: string | null;
  isDark: boolean;
  compact?: boolean;
  onClaim?: (bountyId: string) => void;
}

export function BountiesCard({
  bounties,
  memberMap,
  filterMemberId = null,
  isDark,
  compact = false,
  onClaim,
}: BountiesCardProps) {
  const gridRef = useRef<HTMLDivElement | null>(null);
  const [gridWidth, setGridWidth] = useState<number>(compact ? 340 : 620);

  useEffect(() => {
    const el = gridRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const obs = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w && w > 0) setGridWidth(w);
    });
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  const list = compact ? bounties.slice(0, 6) : bounties;
  const colsClass =
    gridWidth >= 720
      ? "grid-cols-3"
      : gridWidth >= 320
        ? "grid-cols-2"
        : "grid-cols-1";

  return (
    <Card className={cn("gap-0 overflow-hidden py-0", compact ? "shadow-none" : "shadow-xs")}>
      <CardHeader className={cn("border-b", compact ? "px-3.5 py-2.5" : "px-5 py-3.5")}>
        <CardTitle className="flex items-center gap-1.5 text-xs font-semibold sm:text-sm">
          <HelpCircle className="size-3.5 text-muted-foreground" />
          <span>悬赏</span>
        </CardTitle>
      </CardHeader>

      <CardContent className={cn(compact ? "p-3" : "p-4")}>
        <div ref={gridRef} className="w-full">
          {list.length === 0 ? (
            <div className="py-6 text-center text-xs text-muted-foreground">
              暂无待解悬赏
            </div>
          ) : (
            <div className={cn("grid gap-2.5", colsClass)}>
              {list.map((b) => {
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
                  Boolean(filterMemberId) &&
                  b.author_id !== filterMemberId &&
                  b.solved_by !== filterMemberId;

                return (
                  <div
                    key={b.id}
                    className={cn(
                      "flex flex-col overflow-hidden rounded-xl border bg-card transition-opacity",
                      dimmed && "opacity-30",
                    )}
                  >
                    <div className="relative aspect-[2/1] w-full overflow-hidden border-b bg-muted/30">
                      {b.image ? (
                        <img
                          src={b.image}
                          alt={b.title}
                          className="h-full w-full object-cover"
                        />
                      ) : (
                        <FieldLineCover
                          seed={`${b.id}:${b.title}:${b.author_id}`}
                          accentColor={authorColor}
                          isDark={isDark}
                          className="h-full w-full"
                        />
                      )}

                      <span className="absolute top-2 left-2 rounded-md border bg-background/80 px-1.5 py-0.5 font-mono text-[10px] font-medium backdrop-blur-xs">
                        {b.id}
                      </span>

                      {solved && (
                        <span className="absolute top-2 right-2 inline-flex items-center gap-1 rounded-full border bg-background/85 px-2 py-0.5 text-[10px] font-medium backdrop-blur-xs">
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
                            variant="outline"
                            size="xs"
                            className="h-6 shrink-0 px-2 text-[11px]"
                            onClick={() => onClaim(b.id)}
                          >
                            接榜
                          </Button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </CardContent>
    </Card>
  );
}
