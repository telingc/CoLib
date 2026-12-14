import { useEffect, useMemo, useState } from "react";
import { Flame, Moon, Sun } from "lucide-react";
import { BountiesCard } from "@/components/BountiesCard";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryCard } from "@/components/LibraryCard";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Separator } from "@/components/ui/separator";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import {
  countDistinctMembers,
  type DashboardData,
  type DashboardMember,
} from "@/lib/types";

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

        {/* 1. Knowledge Graph Card (Top) */}
        <KnowledgeGraphCard
          graph={data.graph}
          memberMap={memberMap}
          filterMemberId={filterMemberId}
          isDark={isDark}
        />

        {/* 2. Standalone Heatmap Card */}
        <HeatmapCard
          members={data.members || []}
          memberMap={memberMap}
          heatmap={heatmap}
          filterMemberId={filterMemberId}
          selectedDate={effectiveDate}
          isDark={isDark}
          onFilterMember={setFilterMemberId}
          onSelectDate={setSelectedDate}
        />

        {/* 3. Standalone Bounties & Library Cards */}
        <div className="grid gap-4 md:grid-cols-2">
          <BountiesCard
            bounties={data.bounties || []}
            memberMap={memberMap}
            isDark={isDark}
          />
          <LibraryCard
            books={data.books || []}
            memberMap={memberMap}
            isDark={isDark}
          />
        </div>
      </main>
    </div>
  );
}
