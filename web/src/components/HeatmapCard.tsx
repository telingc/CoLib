import { memberInk } from "@/lib/memberColors";
import { useHoverIntent } from "@/components/useHoverIntent";
import { useEffect, useMemo, useRef } from "react";
import { MemberFilter } from "./MemberFilter";
import { HeatmapGrid } from "@/components/HeatmapGrid";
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

  const feedItems = useMemo<ActivityItem[]>(() => {
    const source: ActivityItem[] =
      activities.length > 0
        ? activities
        : [...heatmap].reverse().flatMap((day) =>
            day.entries.map((e) => ({
              date: day.date,
              member_id: e.member_id,
              summary: e.summary,
              target_path: null,
            })),
          );
    return source.filter((item) => !filterMemberId || item.member_id === filterMemberId);
  }, [activities, heatmap, filterMemberId]);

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
        <span className="font-mono text-[11px] text-muted-foreground">
          {hoveredDate || selectedDate}
        </span>
      </div>
      <MemberFilter
        allLabel="全部"
        members={members}
        selected={filterMemberId}
        isDark={isDark}
        onSelect={onFilterMember}
        onPreview={onHoverMember}
      />

      <div className="study-calendar min-w-0">
        <HeatmapGrid
          heatmap={heatmap}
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
