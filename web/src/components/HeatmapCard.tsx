import { useEffect, useMemo, useRef } from "react";
import { HeatmapGrid } from "@/components/HeatmapGrid";
import type {
  ActivityItem,
  DashboardMember,
  HeatmapDay,
} from "@/lib/types";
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
  const rowRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const memberLeaveTimerRef = useRef<number | null>(null);
  const feedLeaveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (memberLeaveTimerRef.current) window.clearTimeout(memberLeaveTimerRef.current);
      if (feedLeaveTimerRef.current) window.clearTimeout(feedLeaveTimerRef.current);
    };
  }, []);

  const enterMember = (id: string | null) => {
    if (memberLeaveTimerRef.current) {
      window.clearTimeout(memberLeaveTimerRef.current);
      memberLeaveTimerRef.current = null;
    }
    onHoverMember?.(id);
  };

  const leaveMember = () => {
    if (memberLeaveTimerRef.current) window.clearTimeout(memberLeaveTimerRef.current);
    memberLeaveTimerRef.current = window.setTimeout(() => {
      onHoverMember?.(null);
      memberLeaveTimerRef.current = null;
    }, 100);
  };

  const enterFeedDate = (date: string) => {
    if (feedLeaveTimerRef.current) {
      window.clearTimeout(feedLeaveTimerRef.current);
      feedLeaveTimerRef.current = null;
    }
    onHoverDate?.(date);
  };

  const leaveFeedDate = () => {
    if (feedLeaveTimerRef.current) window.clearTimeout(feedLeaveTimerRef.current);
    feedLeaveTimerRef.current = window.setTimeout(() => {
      onHoverDate?.(null);
      feedLeaveTimerRef.current = null;
    }, 100);
  };

  const feedItems = useMemo<ActivityItem[]>(() => {
    const source: ActivityItem[] =
      activities.length > 0
        ? activities
        : [...heatmap]
            .reverse()
            .flatMap((day) =>
              day.entries.map((e) => ({
                date: day.date,
                member_id: e.member_id,
                summary: e.summary,
                target_path: null,
              })),
            );
    return source.filter(
      (item) => !activeMember || item.member_id === activeMember,
    );
  }, [activities, heatmap, activeMember]);

  useEffect(() => {
    if (!selectedDate) return;
    const matchEl = rowRefs.current[selectedDate];
    if (matchEl) {
      matchEl.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }
  }, [selectedDate]);

  return (
    <section
      aria-label="共学热力图"
      className={cn(
        "rounded-xl bg-card/55",
        compact ? "space-y-2.5 p-3" : "space-y-3 p-4",
      )}
    >
      <div
        onMouseLeave={leaveMember}
        className="flex flex-wrap items-center gap-1.5"
      >
        <button
          type="button"
          onClick={() => onFilterMember(null)}
          onMouseEnter={() => enterMember(null)}
          className={cn(
            "inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition-colors duration-200",
            filterMemberId === null
              ? "bg-primary text-primary-foreground"
              : "bg-muted/75 text-muted-foreground hover:bg-muted hover:text-foreground",
          )}
        >
          全部
        </button>
        {members.map((m) => {
          const active = filterMemberId === m.id;
          const col = isDark ? m.dark_color : m.light_color;
          return (
            <button
              key={m.id}
              type="button"
              onClick={() => onFilterMember(active ? null : m.id)}
              onMouseEnter={() => enterMember(m.id)}
              onMouseLeave={leaveMember}
              className={cn(
                "inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition-colors duration-200",
                active
                  ? "bg-primary text-primary-foreground"
                  : "bg-muted/75 text-foreground/85 hover:bg-muted",
              )}
            >
              <span
                className="size-2 shrink-0 rounded-full"
                style={{ background: col }}
              />
              <span>{m.display_name}</span>
            </button>
          );
        })}
      </div>

      <div className="pt-1">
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

      {/* Fixed-height scrollable chronological activity window */}
      <div
        onMouseLeave={leaveFeedDate}
        className="h-[136px] overflow-y-auto rounded-lg bg-muted/40 p-1.5"
      >
        {feedItems.length === 0 ? (
          <div className="flex h-full items-center justify-center text-xs text-muted-foreground">
            暂无近期共学动态
          </div>
        ) : (
          <div className="space-y-0.5">
            {feedItems.map((item, idx) => {
              const m = memberMap[item.member_id];
              const col = m
                ? isDark
                  ? m.dark_color
                  : m.light_color
                : "#888";
              const isSelectedDay = item.date === selectedDate;
              const isHoveredDay = item.date === hoveredDate;
              const isFirstForDate =
                idx === 0 || feedItems[idx - 1]?.date !== item.date;

              return (
                <button
                  key={`${item.date}-${item.member_id}-${idx}`}
                  ref={(el) => {
                    if (isFirstForDate) {
                      rowRefs.current[item.date] = el;
                    }
                  }}
                  type="button"
                  onMouseEnter={() => enterFeedDate(item.date)}
                  onMouseLeave={leaveFeedDate}
                  onClick={() => {
                    onSelectDate(item.date);
                    if (item.target_path && onInspect) {
                      onInspect(item.target_path);
                    }
                  }}
                  className={cn(
                    "flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1 text-left text-xs transition-colors duration-200",
                    isSelectedDay
                      ? "bg-background/90 text-foreground"
                      : isHoveredDay
                        ? "bg-background/60 text-foreground"
                        : "text-muted-foreground hover:bg-background/50 hover:text-foreground",
                  )}
                >
                  <span
                    className="size-2 shrink-0 rounded-full"
                    style={{ background: col }}
                  />
                  <span className="w-11 shrink-0 font-mono text-[10px] text-muted-foreground tabular-nums">
                    {item.date.slice(5)}
                  </span>
                  <span className="shrink-0 text-[11px] font-medium text-foreground/90">
                    {m ? m.display_name : item.member_id}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-[11px]">
                    {item.summary}
                  </span>
                </button>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
