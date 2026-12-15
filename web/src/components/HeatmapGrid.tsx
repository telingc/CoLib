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
  hoveredDate?: string | null;
  isDark: boolean;
  onSelectDate: (date: string) => void;
  onHoverDate?: (date: string | null) => void;
}

const CELL_PX = 11;
const GAP_PX = 3;
const STEP_PX = CELL_PX + GAP_PX;

function isoWeekdayMondayFirst(dateStr: string): number {
  const parsed = new Date(`${dateStr}T00:00:00Z`);
  if (Number.isNaN(parsed.getTime())) return 0;
  return (parsed.getUTCDay() + 6) % 7;
}

export function HeatmapGrid({
  heatmap,
  memberMap,
  filterMemberId,
  selectedDate,
  hoveredDate = null,
  isDark,
  onSelectDate,
  onHoverDate,
}: HeatmapGridProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [containerWidth, setContainerWidth] = useState<number>(340);

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    setContainerWidth(el.getBoundingClientRect().width || 340);
    const obs = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w && w > 0) setContainerWidth(w);
    });
    obs.observe(el);
    return () => obs.disconnect();
  }, []);

  const weekCount = Math.max(
    12,
    Math.min(36, Math.floor(Math.max(containerWidth - 2, 168) / STEP_PX)),
  );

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
    <TooltipProvider delayDuration={100}>
      <div ref={containerRef} className="w-full overflow-hidden">
        <div
          className="mx-auto grid w-fit"
          style={{
            gridTemplateColumns: `repeat(${Math.max(1, visibleWeeks.length)}, ${CELL_PX}px)`,
            gap: `${GAP_PX}px`,
          }}
        >
          {visibleWeeks.map((wk, wIdx) => {
            const firstReal = wk.find((d) => d !== null);
            return (
              <div
                key={firstReal?.date ?? `wk-${wIdx}`}
                className="grid grid-rows-7"
                style={{ gap: `${GAP_PX}px` }}
              >
                {wk.map((day, rowIdx) => {
                  if (!day) {
                    return (
                      <div
                        key={`pad-${wIdx}-${rowIdx}`}
                        aria-hidden="true"
                        style={{ width: CELL_PX, height: CELL_PX }}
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
                  const hovered = day.date === hoveredDate;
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
                          onMouseEnter={() => onHoverDate?.(day.date)}
                          onMouseLeave={() => onHoverDate?.(null)}
                          onFocus={() => onHoverDate?.(day.date)}
                          onBlur={() => onHoverDate?.(null)}
                          style={{
                            width: CELL_PX,
                            height: CELL_PX,
                            background: bg,
                          }}
                          className={cn(
                            "block shrink-0 cursor-pointer rounded-[2.5px] border-0 transition-opacity focus-visible:outline-2 focus-visible:outline-ring",
                            selected &&
                              "ring-[1.5px] ring-foreground ring-offset-1 ring-offset-background",
                            !selected &&
                              hovered &&
                              "ring-1 ring-foreground/75",
                            dimmed && "opacity-20",
                          )}
                        />
                      </TooltipTrigger>
                      <TooltipContent side="top" className="max-w-xs">
                        <span className="font-mono text-[11px]">{label}</span>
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
