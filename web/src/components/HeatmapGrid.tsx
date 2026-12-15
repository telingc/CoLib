import { useEffect, useMemo, useRef, useState } from "react";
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

function isoWeekdayMondayFirst(dateStr: string): number {
  const parsed = new Date(`${dateStr}T00:00:00Z`);
  if (Number.isNaN(parsed.getTime())) return 0;
  return (parsed.getUTCDay() + 6) % 7;
}

function pickWeekCount(width: number, compact: boolean): number {
  if (width <= 0) return compact ? 12 : 20;
  if (width < 340) return 10;
  if (width < 520) return 13;
  if (width < 760) return 18;
  return 24;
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
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [containerWidth, setContainerWidth] = useState<number>(compact ? 360 : 760);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const obs = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w && w > 0) setContainerWidth(w);
    });
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  const weekCount = pickWeekCount(containerWidth, compact);

  const visibleWeeks = useMemo(() => {
    if (!heatmap.length) return [];

    // Align days into 7-row Monday..Sunday calendar columns so weekday rows never shift on resize.
    const cols: Array<Array<HeatmapDay | null>> = [];
    let currentCol: Array<HeatmapDay | null> = Array(7).fill(null);
    let started = false;

    for (const day of heatmap) {
      const dow = isoWeekdayMondayFirst(day.date);
      if (started && dow === 0 && currentCol.some((cell) => cell !== null)) {
        cols.push(currentCol);
        currentCol = Array(7).fill(null);
      }
      currentCol[dow] = day;
      started = true;
    }
    if (currentCol.some((cell) => cell !== null)) {
      cols.push(currentCol);
    }

    return cols.slice(-weekCount);
  }, [heatmap, weekCount]);

  return (
    <TooltipProvider delayDuration={120}>
      <div ref={containerRef} className="w-full">
        <div
          className="grid w-full gap-1"
          style={{
            gridTemplateColumns: `repeat(${Math.max(1, visibleWeeks.length)}, minmax(0, 1fr))`,
          }}
        >
          {visibleWeeks.map((wk, wIdx) => {
            const firstReal = wk.find((d) => d !== null);
            return (
              <div
                key={firstReal?.date ?? `wk-${wIdx}`}
                className="grid grid-rows-7 gap-1"
              >
                {wk.map((day, rowIdx) => {
                  if (!day) {
                    return (
                      <div
                        key={`pad-${wIdx}-${rowIdx}`}
                        aria-hidden="true"
                        className="aspect-square w-full"
                      />
                    );
                  }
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
                            "aspect-square w-full min-w-0 cursor-pointer rounded-[3px] border-0 transition-opacity focus-visible:outline-2 focus-visible:outline-ring sm:rounded-[4px]",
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
            );
          })}
        </div>
      </div>
    </TooltipProvider>
  );
}
