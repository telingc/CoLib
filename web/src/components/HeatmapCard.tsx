import { memberInk } from "@/lib/memberColors";
import { studyCalendar } from "@/lib/studyCalendar";
import { useHoverIntent } from "@/components/useHoverIntent";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { MemberFilter } from "./MemberFilter";
import { HeatmapGrid, weeksThatFit } from "@/components/HeatmapGrid";
import type { ActivityItem, DashboardMember, HeatmapDay } from "@/lib/types";
import { cn } from "@/lib/utils";

interface HeatmapCardProps {
  members: DashboardMember[];
  memberMap: Record<string, DashboardMember>;
  heatmap: HeatmapDay[];
  activities?: ActivityItem[];
  filterMemberId: string | null;
  hoveredMemberId?: string | null;
  selectedDate: string;
  hoveredDate?: string | null;
  isDark: boolean;
  compact?: boolean;
  onFilterMember: (id: string | null) => void;
  onHoverMember?: (id: string | null) => void;
  onSelectDate: (date: string) => void;
  onHoverDate?: (date: string | null) => void;
  onInspect?: (path: string) => void;
}

export function HeatmapCard({
  members,
  memberMap,
  heatmap,
  activities = [],
  filterMemberId,
  hoveredMemberId = null,
  selectedDate,
  hoveredDate = null,
  isDark,
  compact = false,
  onFilterMember,
  onHoverMember,
  onSelectDate,
  onHoverDate,
  onInspect,
}: HeatmapCardProps) {
  const activeMember = hoveredMemberId ?? filterMemberId;
  const feedRef = useRef<HTMLDivElement>(null);
  const rowRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const dateIntent = useHoverIntent(onHoverDate);
  const calendarRef = useRef<HTMLDivElement>(null);
  const [weeks, setWeeks] = useState(12);
  useLayoutEffect(() => {
    const el = calendarRef.current;
    if (!el) return;
    const fit = (width: number) => {
      if (width > 0) setWeeks(weeksThatFit(width));
    };
    fit(el.getBoundingClientRect().width);
    if (typeof ResizeObserver === "undefined") return;
    const obs = new ResizeObserver(([entry]) => fit(entry.contentRect.width));
    obs.observe(el);
    return () => obs.disconnect();
  }, []);
  const { visible, older, newer, past } = useMemo(
    () => studyCalendar(heatmap, weeks, selectedDate),
    [heatmap, weeks, selectedDate],
  );

  const feedItems = useMemo<ActivityItem[]>(() => {
    // The live stream is capped at 120 items. For earlier windows, include
    // entries that have fallen out of it and retain known click targets.
    const source: ActivityItem[] = !past && activities.length ? [...activities] : [];
    for (const day of [...visible].reverse()) {
      if (!past && activities.length && day.date !== selectedDate) continue;
      for (const entry of day.entries) {
        if (!past && activities.length && !entry.target_path) continue;
        const recent =
          !entry.target_path &&
          activities.find(
            (a) =>
              a.date === day.date && a.member_id === entry.member_id && a.summary === entry.summary,
          );
        source.push(recent || { ...entry, date: day.date });
      }
    }
    return source.filter((item) => !filterMemberId || item.member_id === filterMemberId);
  }, [activities, visible, past, filterMemberId, selectedDate]);

  useEffect(() => {
    if (!selectedDate) return;
    const row = rowRefs.current[selectedDate];
    const feed = feedRef.current;
    if (!row || !feed) return;
    const top = row.offsetTop;
    if (top < feed.scrollTop || top + row.offsetHeight > feed.scrollTop + feed.clientHeight) {
      feed.scrollTop = top - 6;
    }
  }, [selectedDate, feedItems]);

  return (
    <section
      aria-label="共学热力图"
      className={cn(
        "study-card panel-surface @container min-w-0 rounded-xl border",
        compact ? "space-y-2.5 p-3" : "space-y-3 p-4",
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold">共学动态</h2>
        <div className="flex items-center gap-1 font-mono text-[11px] text-muted-foreground">
          {older || past ? (
            <>
              <button
                type="button"
                aria-label="查看更早的共学记录"
                disabled={!older}
                className="grid size-6 place-items-center rounded-md hover:bg-muted disabled:opacity-30"
                onClick={() => onSelectDate(older)}
              >
                <ChevronLeft size={14} />
              </button>
              <button
                type="button"
                title="回到今天"
                aria-label="回到今天"
                className="tabular-nums hover:text-foreground"
                onClick={() => onSelectDate("")}
              >
                {hoveredDate || selectedDate}
              </button>
              <button
                type="button"
                aria-label="查看更新的共学记录"
                disabled={!newer}
                className="grid size-6 place-items-center rounded-md hover:bg-muted disabled:opacity-30"
                onClick={() => onSelectDate(newer)}
              >
                <ChevronRight size={14} />
              </button>
            </>
          ) : (
            hoveredDate || selectedDate
          )}
        </div>
      </div>
      <MemberFilter
        allLabel="全部"
        members={members}
        selected={filterMemberId}
        isDark={isDark}
        onSelect={onFilterMember}
        onPreview={onHoverMember}
      />

      <div ref={calendarRef} className="study-calendar min-w-0">
        <HeatmapGrid
          heatmap={visible}
          memberMap={memberMap}
          filterMemberId={activeMember}
          selectedDate={selectedDate}
          hoveredDate={hoveredDate}
          isDark={isDark}
          onSelectDate={onSelectDate}
          onHoverDate={onHoverDate}
        />
      </div>

      {/* Desktop uses the spare space next to or below the fixed-size calendar. */}
      <div
        ref={feedRef}
        className="study-feed relative h-[136px] overflow-y-auto rounded-lg bg-muted/40 p-1.5"
      >
        {feedItems.length === 0 ? (
          <div className="flex h-full items-center justify-center text-xs text-muted-foreground">
            暂无近期共学动态
          </div>
        ) : (
          <div className="space-y-0.5">
            {feedItems.map((item, idx) => {
              const m = memberMap[item.member_id];
              const col = memberInk(m, isDark);
              const isSelectedDay = item.date === selectedDate;
              const isHoveredDay = item.date === hoveredDate;
              const isFirstForDate = idx === 0 || feedItems[idx - 1]?.date !== item.date;

              return (
                <button
                  key={`${item.date}-${item.member_id}-${idx}`}
                  ref={(el) => {
                    if (isFirstForDate) {
                      rowRefs.current[item.date] = el;
                    }
                  }}
                  type="button"
                  {...dateIntent.bind(item.date)}
                  data-activity={item.target_path || undefined}
                  title={item.summary}
                  onClick={() => {
                    onSelectDate(item.date);
                    if (item.target_path && onInspect) {
                      onInspect(item.target_path);
                    }
                  }}
                  className={cn(
                    "flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1 text-left text-xs transition-[color,background-color,opacity] duration-200",
                    hoveredMemberId && item.member_id !== hoveredMemberId && "opacity-55",
                    isSelectedDay
                      ? "bg-background/90 text-foreground"
                      : isHoveredDay
                        ? "bg-background/60 text-foreground"
                        : "text-muted-foreground hover:bg-background/50 hover:text-foreground",
                  )}
                >
                  <span className="size-2 shrink-0 rounded-full" style={{ background: col }} />
                  <span className="w-11 shrink-0 font-mono text-[10px] text-muted-foreground tabular-nums">
                    {item.date.slice(5)}
                  </span>
                  <span className="shrink-0 text-[11px] font-medium text-foreground/90">
                    {m ? m.display_name : item.member_id}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-[11px]">{item.summary}</span>
                </button>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
