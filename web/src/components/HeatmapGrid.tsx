import { useHoverIntent } from "@/components/useHoverIntent";
import { memo, useMemo, useRef, useState } from "react";
import { buildCellBackground, type DashboardMember, type HeatmapDay } from "@/lib/types";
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
export function weeksThatFit(width: number) {
  return Math.max(1, Math.min(36, Math.floor((width - 8 + GAP_PX) / (CELL_PX + GAP_PX))));
}

function isoWeekdayMondayFirst(dateStr: string): number {
  const parsed = new Date(`${dateStr}T00:00:00Z`);
  if (Number.isNaN(parsed.getTime())) return 0;
  return (parsed.getUTCDay() + 6) % 7;
}

export const HeatmapGrid = memo(function HeatmapGrid({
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
  const [tip, setTip] = useState<{ text: string; left: number; top: number }>();

  const preview = useHoverIntent((date, el) => {
    if (!el || !date) {
      setTip(undefined);
      onHoverDate?.(null);
      return;
    }
    const container = containerRef.current;
    if (!container) return;
    const rect = container.getBoundingClientRect();
    const cell = el.getBoundingClientRect();
    const half = Math.min(rect.width / 2, 144);
    setTip({
      text: el.getAttribute("aria-label") ?? date,
      left: Math.max(half, Math.min(rect.width - half, cell.left - rect.left + CELL_PX / 2)),
      top: cell.top - rect.top - 6,
    });
    onHoverDate?.(date);
  });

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

    return cols;
  }, [heatmap]);

  const days = useMemo(
    () => visibleWeeks.flat().filter((d): d is HeatmapDay => d !== null),
    [visibleWeeks],
  );
  const tabDate = days.some((d) => d.date === selectedDate) ? selectedDate : days.at(-1)?.date;
  const moveFocus = (event: React.KeyboardEvent<HTMLButtonElement>, date: string) => {
    const deltas: Record<string, number> = {
      ArrowLeft: -7,
      ArrowRight: 7,
      ArrowUp: -1,
      ArrowDown: 1,
    };
    if (event.key === "Escape") preview.cancel();
    const delta = deltas[event.key];
    if (!delta) return;
    event.preventDefault();
    const index = days.findIndex((d) => d.date === date);
    containerRef.current?.querySelectorAll("button")[index + delta]?.focus();
  };

  return (
    <div ref={containerRef} className="relative w-full overflow-x-clip px-1 pt-5 pb-1.5">
      {tip && (
        <div
          role="tooltip"
          className="pointer-events-none absolute z-30 w-max max-w-[min(100%,288px)] -translate-x-1/2 -translate-y-full rounded-md bg-primary px-2.5 py-1.5 text-[11px] leading-relaxed break-all text-primary-foreground shadow-sm"
          style={{ left: tip.left, top: tip.top }}
        >
          {tip.text}
        </div>
      )}
      <div
        className="mx-auto grid w-fit"
        style={{
          gridTemplateColumns: `repeat(${Math.max(1, visibleWeeks.length)}, ${CELL_PX}px)`,
          gap: `${GAP_PX}px`,
        }}
      >
        {visibleWeeks.map((wk, wIdx) => {
          const firstReal = wk.find((d) => d !== null);
          const firstOfMonth = wk.find((day) => day?.date.endsWith("-01"));
          return (
            <div
              key={firstReal?.date ?? `wk-${wIdx}`}
              className="relative grid grid-rows-7"
              style={{ gap: `${GAP_PX}px` }}
            >
              {firstOfMonth && wIdx + 1 < visibleWeeks.length && (
                <span
                  aria-hidden="true"
                  className="absolute -top-5 left-0 text-[10px] whitespace-nowrap text-muted-foreground"
                >
                  {Number(firstOfMonth.date.slice(5, 7))}月
                </span>
              )}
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
                  .filter((e) => !filterMemberId || e.member_id === filterMemberId)
                  .map((e) => e.member_id);
                const bg = buildCellBackground(matchedIds, memberMap, isDark);
                const dimmed =
                  Boolean(filterMemberId) && day.entries.length > 0 && matchedIds.length === 0;
                const selected = day.date === selectedDate;
                const hovered = day.date === hoveredDate;
                const label = day.entries.length
                  ? `${day.date} · ${day.entries
                      .map((e) => {
                        const m = memberMap[e.member_id];
                        return `${m ? m.display_name : e.member_id}: ${e.summary}`;
                      })
                      .join(" / ")}`
                  : `${day.date} · 暂无动态`;

                return (
                  <button
                    key={day.date}
                    type="button"
                    tabIndex={day.date === tabDate ? 0 : -1}
                    aria-label={label}
                    aria-pressed={selected}
                    onClick={() => onSelectDate(day.date)}
                    onKeyDown={(event) => moveFocus(event, day.date)}
                    {...preview.bind(day.date)}
                    onFocus={(event) => {
                      if (event.currentTarget.matches(":focus-visible"))
                        preview.show(day.date, event.currentTarget);
                    }}
                    onBlur={preview.cancel}
                    style={{
                      width: CELL_PX,
                      height: CELL_PX,
                      background: bg,
                    }}
                    className={cn(
                      "block shrink-0 cursor-pointer rounded-[2.5px] border-0 transition-opacity duration-200 focus-visible:outline-2 focus-visible:outline-ring",
                      selected &&
                        "ring-[1.5px] ring-foreground ring-offset-1 ring-offset-background",
                      !selected && hovered && "ring-1 ring-foreground/75",
                      dimmed && "opacity-25",
                    )}
                  />
                );
              })}
            </div>
          );
        })}
      </div>
    </div>
  );
});
