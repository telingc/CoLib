import { CalendarDays } from "lucide-react";
import { HeatmapGrid } from "@/components/HeatmapGrid";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import type { DashboardMember, HeatmapDay } from "@/lib/types";
import { cn } from "@/lib/utils";

interface HeatmapCardProps {
  members: DashboardMember[];
  memberMap: Record<string, DashboardMember>;
  heatmap: HeatmapDay[];
  filterMemberId: string | null;
  selectedDate: string;
  isDark: boolean;
  compact?: boolean;
  onFilterMember: (id: string | null) => void;
  onSelectDate: (date: string) => void;
}

export function HeatmapCard({
  members,
  memberMap,
  heatmap,
  filterMemberId,
  selectedDate,
  isDark,
  compact = false,
  onFilterMember,
  onSelectDate,
}: HeatmapCardProps) {
  const selectedDay = heatmap.find((d) => d.date === selectedDate);

  return (
    <Card className={cn("gap-0 overflow-hidden py-0", compact ? "shadow-none" : "shadow-xs")}>
      <CardHeader className={cn("border-b", compact ? "px-3.5 py-2.5" : "px-5 py-3.5")}>
        <CardTitle className="flex items-center justify-between text-xs font-semibold sm:text-sm">
          <span className="flex items-center gap-1.5">
            <CalendarDays className="size-3.5 text-muted-foreground" />
            <span>共学热力图</span>
          </span>
          <Badge variant="outline" className="font-mono text-[10px] tabular-nums">
            {members.length} 人
          </Badge>
        </CardTitle>
      </CardHeader>

      <CardContent className={cn("space-y-2.5", compact ? "p-3" : "space-y-4 p-5")}>
        <div className="flex flex-wrap gap-1.5">
          <button
            type="button"
            onClick={() => onFilterMember(null)}
            className={cn(
              "inline-flex cursor-pointer items-center gap-1 rounded-full border px-2.5 py-0.5 font-medium transition-colors",
              compact ? "text-[11px]" : "px-3 py-1 text-xs",
              filterMemberId === null
                ? "border-primary bg-primary text-primary-foreground"
                : "border-border bg-secondary/70 text-secondary-foreground hover:bg-secondary",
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
                className={cn(
                  "inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-medium transition-colors",
                  compact ? "text-[11px]" : "px-3 py-1 text-xs",
                  active
                    ? "border-primary bg-primary text-primary-foreground"
                    : "border-border bg-secondary/70 text-secondary-foreground hover:bg-secondary",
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

        <HeatmapGrid
          heatmap={heatmap}
          memberMap={memberMap}
          filterMemberId={filterMemberId}
          selectedDate={selectedDate}
          isDark={isDark}
          compact={compact}
          onSelectDate={onSelectDate}
        />

        <div className="flex flex-wrap items-center gap-2 rounded-lg bg-muted/70 px-2.5 py-2 text-xs">
          <span className="shrink-0 font-mono text-[11px] font-semibold">
            {compact ? selectedDate.slice(5) || "—" : selectedDate || "—"}
          </span>
          {selectedDay && selectedDay.entries.length > 0 ? (
            compact ? (
              <span className="truncate text-[11px] text-muted-foreground">
                {selectedDay.entries
                  .map((e) => {
                    const m = memberMap[e.member_id];
                    return `${m ? m.display_name : e.member_id}·${e.summary}`;
                  })
                  .join(" / ")}
              </span>
            ) : (
              selectedDay.entries.map((e, i) => {
                const m = memberMap[e.member_id];
                const col = m
                  ? isDark
                    ? m.dark_color
                    : m.light_color
                  : "#888";
                return (
                  <Badge
                    key={`${e.member_id}-${i}`}
                    variant="secondary"
                    className="gap-1.5 bg-background px-2.5 py-0.5 text-xs shadow-2xs"
                  >
                    <span
                      className="size-2 shrink-0 rounded-full"
                      style={{ background: col }}
                    />
                    <span className="font-medium">
                      {m ? m.display_name : e.member_id}
                    </span>
                    <span className="text-muted-foreground">{e.summary}</span>
                  </Badge>
                );
              })
            )
          ) : (
            <span className="text-[11px] text-muted-foreground">—</span>
          )}
        </div>
      </CardContent>
    </Card>
  );
}
