import { useMemo } from "react";
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import {
  buildCellBackground,
  type DashboardMember,
  type HeatmapDay,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface HeatmapGridProps {
  heatmap: HeatmapDay[];
  memberMap: Record<string, DashboardMember>;
  filterMemberId: string | null;
  selectedDate: string;
  isDark: boolean;
  compact?: boolean;
  onSelectDate: (date: string) => void;
}

export function HeatmapGrid({
  heatmap,
  memberMap,
  filterMemberId,
  selectedDate,
  isDark,
  compact = false,
  onSelectDate,
}: HeatmapGridProps) {
  const days = useMemo(
    () => (compact ? heatmap.slice(-98) : heatmap.slice(-126)),
    [heatmap, compact],
  );

  const weeks = useMemo(() => {
    const cols: HeatmapDay[][] = [];
    for (let w = 0; w < Math.floor(days.length / 7); w++) {
      cols.push(days.slice(w * 7, w * 7 + 7));
    }
    return cols;
  }, [days]);

  return (
    <TooltipProvider delayDuration={120}>
      <div className={cn("overflow-x-auto pb-0.5", compact ? "" : "w-full")}>
        <div className={cn("inline-flex", compact ? "gap-1" : "gap-1.5")}>
          {weeks.map((wk, wIdx) => (
            <div
              key={wk[0]?.date ?? wIdx}
              className={cn(
                "grid grid-rows-7",
                compact ? "gap-1" : "gap-1.5",
              )}
            >
              {wk.map((day) => {
                const matchedIds = day.entries
                  .filter(
                    (e) => !filterMemberId || e.member_id === filterMemberId,
                  )
                  .map((e) => e.member_id);
                const bg = buildCellBackground(matchedIds, memberMap, isDark);
                const dimmed =
                  Boolean(filterMemberId) &&
                  day.entries.length > 0 &&
                  matchedIds.length === 0;
                const selected = day.date === selectedDate;
                const label = day.entries.length
                  ? `${day.date} · ${day.entries
                      .map((e) => {
                        const m = memberMap[e.member_id];
                        return `${m ? m.display_name : e.member_id}: ${e.summary}`;
                      })
                      .join(" / ")}`
                  : `${day.date} · —`;

                return (
                  <Tooltip key={day.date}>
                    <TooltipTrigger asChild>
                      <button
                        type="button"
                        aria-label={label}
                        onClick={() => onSelectDate(day.date)}
                        style={{ background: bg }}
                        className={cn(
                          "cursor-pointer border-0 transition-opacity focus-visible:outline-2 focus-visible:outline-ring",
                          compact
                            ? "size-[18px] rounded-[4px]"
                            : "size-[22px] rounded-[5px]",
                          selected &&
                            "ring-2 ring-foreground ring-offset-1 ring-offset-background",
                          dimmed && "opacity-20",
                        )}
                      />
                    </TooltipTrigger>
                    <TooltipContent side="top" className="max-w-xs">
                      <span className="font-mono">{label}</span>
                    </TooltipContent>
                  </Tooltip>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </TooltipProvider>
  );
}
