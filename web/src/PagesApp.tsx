import { useEffect, useMemo, useState } from "react";
import { BookOpen, CheckCircle2, CircleDot, Flame, Moon, Sun } from "lucide-react";
import { HeatmapGrid } from "@/components/HeatmapGrid";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import {
  countDistinctMembers,
  type DashboardData,
  type DashboardMember,
} from "@/lib/types";
import { cn } from "@/lib/utils";

function readEmbeddedDashboard(): DashboardData {
  const el = document.getElementById("colib-data");
  if (!el || !el.textContent) return FALLBACK_DASHBOARD;
  try {
    const parsed = JSON.parse(el.textContent) as Partial<DashboardData>;
    if (parsed && Array.isArray(parsed.heatmap) && Array.isArray(parsed.members)) {
      return parsed as DashboardData;
    }
  } catch {
    // Fallback to preview data
  }
  return FALLBACK_DASHBOARD;
}

export function PagesApp() {
  const [data] = useState<DashboardData>(() => readEmbeddedDashboard());
  const [isDark, setIsDark] = useState(false);
  const [filterMemberId, setFilterMemberId] = useState<string | null>(null);
  const [selectedDate, setSelectedDate] = useState<string>(() => {
    const initial = readEmbeddedDashboard();
    return initial.today || initial.heatmap?.[initial.heatmap.length - 1]?.date || "";
  });

  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
  }, [isDark]);

  const memberMap = useMemo(() => {
    const map: Record<string, DashboardMember> = {};
    for (const m of data.members || []) {
      map[m.id] = m;
    }
    return map;
  }, [data.members]);

  const heatmap = useMemo(() => data.heatmap || [], [data.heatmap]);

  const effectiveDate = useMemo(() => {
    if (selectedDate && heatmap.some((d) => d.date === selectedDate)) {
      return selectedDate;
    }
    return data.today || heatmap[heatmap.length - 1]?.date || "";
  }, [selectedDate, heatmap, data.today]);

  const todayCount = useMemo(() => {
    const last = heatmap[heatmap.length - 1];
    return last ? countDistinctMembers(last.entries) : 0;
  }, [heatmap]);

  const selectedDay = useMemo(
    () => heatmap.find((d) => d.date === effectiveDate),
    [heatmap, effectiveDate],
  );

  const openCount = useMemo(
    () => (data.bounties || []).filter((b) => b.status !== "solved").length,
    [data.bounties],
  );

  return (
    <div className="min-h-screen bg-background text-foreground">
      <header className="sticky top-0 z-20 border-b bg-background/85 backdrop-blur-sm">
        <div className="mx-auto flex max-w-5xl items-center justify-between px-5 py-3">
          <div className="flex items-center gap-2.5">
            <span className="text-base font-semibold tracking-tight">CoLib</span>
            <Separator orientation="vertical" className="h-4" />
            <span className="font-mono text-xs text-muted-foreground">
              {data.today || "—"}
            </span>
          </div>
          <Button
            variant="outline"
            size="sm"
            className="gap-1.5"
            onClick={() => setIsDark((v) => !v)}
          >
            {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
            <span>{isDark ? "浅色" : "深色"}</span>
          </Button>
        </div>
      </header>

      <main className="mx-auto max-w-5xl space-y-5 px-5 py-8">
        {/* Hero Headline */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold tracking-tight tabular-nums">
            今日 {todayCount} 人在学
          </h1>
          <div className="flex items-center gap-2">
            <Badge
              variant="secondary"
              className="gap-1.5 px-3 py-1 font-mono text-xs tabular-nums"
            >
              <Flame className="size-3.5" />
              连学 {data.streak || 0} 天
            </Badge>
            <Badge
              variant="outline"
              className="px-3 py-1 font-mono text-xs tabular-nums"
            >
              待解 {openCount}
            </Badge>
            <Badge
              variant="outline"
              className="px-3 py-1 font-mono text-xs tabular-nums"
            >
              馆藏 {(data.books || []).length}
            </Badge>
          </div>
        </div>

        {/* Member Filter Pills */}
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            onClick={() => setFilterMemberId(null)}
            className={cn(
              "inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-3 py-1 text-xs font-medium transition-colors",
              filterMemberId === null
                ? "border-primary bg-primary text-primary-foreground"
                : "border-border bg-card text-foreground hover:bg-accent",
            )}
          >
            全部 {(data.members || []).length} 人
          </button>
          {(data.members || []).map((m) => {
            const active = filterMemberId === m.id;
            const col = isDark ? m.dark_color : m.light_color;
            return (
              <button
                key={m.id}
                type="button"
                onClick={() =>
                  setFilterMemberId((cur) => (cur === m.id ? null : m.id))
                }
                className={cn(
                  "inline-flex cursor-pointer items-center gap-2 rounded-full border px-3 py-1 text-xs font-medium transition-colors",
                  active
                    ? "border-primary bg-primary text-primary-foreground"
                    : "border-border bg-card text-foreground hover:bg-accent",
                )}
              >
                <span
                  className="size-2.5 shrink-0 rounded-full"
                  style={{ background: col }}
                />
                <span>{m.display_name}</span>
              </button>
            );
          })}
        </div>

        {/* Heatmap Card */}
        <Card className="gap-4 py-5">
          <CardContent className="space-y-4">
            <HeatmapGrid
              heatmap={heatmap}
              memberMap={memberMap}
              filterMemberId={filterMemberId}
              selectedDate={effectiveDate}
              isDark={isDark}
              onSelectDate={setSelectedDate}
            />
            <div className="flex flex-wrap items-center gap-2 rounded-lg bg-muted/70 px-3 py-2.5">
              <span className="font-mono text-xs font-semibold">
                {effectiveDate}
              </span>
              {selectedDay && selectedDay.entries.length > 0 ? (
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
              ) : (
                <span className="text-xs text-muted-foreground">—</span>
              )}
            </div>
          </CardContent>
        </Card>

        {/* Two-column Bounties + Books */}
        <div className="grid gap-4 md:grid-cols-2">
          <Card className="gap-0 py-0">
            <CardHeader className="border-b py-3.5">
              <CardTitle className="flex items-center justify-between text-sm">
                <span>悬赏墙</span>
                <Badge variant="secondary" className="font-mono text-[11px]">
                  {(data.bounties || []).length}
                </Badge>
              </CardTitle>
            </CardHeader>
            <CardContent className="divide-y px-0">
              {(data.bounties || []).length === 0 ? (
                <div className="px-6 py-6 text-center text-xs text-muted-foreground">
                  暂无悬赏
                </div>
              ) : (
                (data.bounties || []).map((b) => {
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
                      className="flex items-center gap-2.5 px-5 py-3"
                    >
                      <Badge
                        variant="secondary"
                        className="px-1.5 py-0 font-mono text-[11px]"
                      >
                        {b.id}
                      </Badge>
                      <span
                        className="size-2 shrink-0 rounded-full"
                        style={{ background: col }}
                      />
                      <span className="min-w-0 flex-1 truncate text-sm">
                        {b.title}
                      </span>
                      <Badge
                        variant={solved ? "secondary" : "outline"}
                        className="gap-1 text-[11px]"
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
                    </div>
                  );
                })
              )}
            </CardContent>
          </Card>

          <Card className="gap-0 py-0">
            <CardHeader className="border-b py-3.5">
              <CardTitle className="flex items-center justify-between text-sm">
                <span>图书馆</span>
                <Badge variant="secondary" className="font-mono text-[11px]">
                  {(data.books || []).length}
                </Badge>
              </CardTitle>
            </CardHeader>
            <CardContent className="divide-y px-0">
              {(data.books || []).length === 0 ? (
                <div className="px-6 py-6 text-center text-xs text-muted-foreground">
                  暂无馆藏
                </div>
              ) : (
                (data.books || []).map((bk) => {
                  const pct = bk.total_chapters
                    ? Math.round((bk.done_chapters / bk.total_chapters) * 100)
                    : 0;
                  return (
                    <div key={bk.id} className="space-y-2 px-5 py-3.5">
                      <div className="flex items-center justify-between gap-2">
                        <span className="flex min-w-0 items-center gap-1.5 text-sm font-medium">
                          <BookOpen className="size-4 shrink-0 text-muted-foreground" />
                          <span className="truncate">{bk.title}</span>
                        </span>
                        <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                          {bk.done_chapters}/{bk.total_chapters}
                        </span>
                      </div>
                      <Progress value={pct} className="h-1.5" />
                      <div className="flex items-center justify-between text-[11px] text-muted-foreground">
                        <span className="font-mono">{bk.pages} pp</span>
                        <div className="flex items-center gap-1.5">
                          {(bk.readers || []).map((rid) => {
                            const rm = memberMap[rid];
                            if (!rm) return null;
                            const col = isDark ? rm.dark_color : rm.light_color;
                            return (
                              <span
                                key={rid}
                                title={rm.display_name}
                                className="size-2.5 rounded-full"
                                style={{ background: col }}
                              />
                            );
                          })}
                        </div>
                      </div>
                    </div>
                  );
                })
              )}
            </CardContent>
          </Card>
        </div>
      </main>
    </div>
  );
}
