import { CheckCircle2, CircleDot, HelpCircle } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import type { BountyEntry, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface BountiesCardProps {
  bounties: BountyEntry[];
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  compact?: boolean;
  onClaim?: (bountyId: string) => void;
}

export function BountiesCard({
  bounties,
  memberMap,
  isDark,
  compact = false,
  onClaim,
}: BountiesCardProps) {
  const list = compact
    ? bounties.filter((b) => b.status === "open").slice(0, 4)
    : bounties;

  return (
    <Card className={cn("gap-0 overflow-hidden py-0", compact ? "shadow-none" : "shadow-xs")}>
      <CardHeader className={cn("border-b", compact ? "px-3.5 py-2.5" : "px-5 py-3.5")}>
        <CardTitle className="flex items-center justify-between text-xs font-semibold sm:text-sm">
          <span className="flex items-center gap-1.5">
            <HelpCircle className="size-3.5 text-muted-foreground" />
            <span>悬赏清单</span>
          </span>
          <Badge variant="secondary" className="font-mono text-[10px]">
            {list.length}
          </Badge>
        </CardTitle>
      </CardHeader>

      <CardContent className="divide-y px-0">
        {list.length === 0 ? (
          <div className="px-4 py-4 text-center text-xs text-muted-foreground">
            暂无待解悬赏
          </div>
        ) : (
          list.map((b) => {
            const am = memberMap[b.author_id];
            const sm = b.solved_by ? memberMap[b.solved_by] : null;
            const col = am
              ? isDark
                ? am.dark_color
                : am.light_color
              : "#888";
            const solved = b.status === "solved";
            return (
              <div
                key={b.id}
                className={cn(
                  "flex items-center gap-2",
                  compact ? "px-3 py-2" : "px-5 py-3",
                )}
              >
                <Badge
                  variant="secondary"
                  className="shrink-0 px-1.5 py-0 font-mono text-[10px]"
                >
                  {b.id}
                </Badge>
                <span
                  className="size-2 shrink-0 rounded-full"
                  style={{ background: col }}
                />
                <span
                  className={cn(
                    "min-w-0 flex-1 truncate",
                    compact ? "text-xs" : "text-sm",
                  )}
                >
                  {b.title}
                </span>

                {onClaim && !solved ? (
                  <Button
                    variant="ghost"
                    size="xs"
                    className="h-6 px-2 text-[11px]"
                    onClick={() => onClaim(b.id)}
                  >
                    接榜
                  </Button>
                ) : (
                  <Badge
                    variant={solved ? "secondary" : "outline"}
                    className="shrink-0 gap-1 text-[10px]"
                  >
                    {solved ? (
                      <>
                        <CheckCircle2 className="size-3" />
                        {sm ? sm.display_name : b.solved_by}
                      </>
                    ) : (
                      <>
                        <CircleDot className="size-3" />
                        待解
                      </>
                    )}
                  </Badge>
                )}
              </div>
            );
          })
        )}
      </CardContent>
    </Card>
  );
}
