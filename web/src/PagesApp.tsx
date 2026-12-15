import { useEffect, useMemo, useState } from "react";
import { Compass, Flame, Moon, Sun } from "lucide-react";
import { BountiesCard } from "@/components/BountiesCard";
import { BountiesFullView } from "@/components/BountiesFullView";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryCard } from "@/components/LibraryCard";
import { PixelWorldExplore } from "@/components/PixelWorldExplore";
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
  const [hoveredMemberId, setHoveredMemberId] = useState<string | null>(null);
  const [selectedDate, setSelectedDate] = useState<string>(() => {
    const initial = readEmbeddedDashboard();
    return initial.today || initial.heatmap?.[initial.heatmap.length - 1]?.date || "";
  });
  const [hoveredDate, setHoveredDate] = useState<string | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [activeBountyId, setActiveBountyId] = useState<string | null>(null);
  const [exploreMode, setExploreMode] = useState(false);
  const [bountiesMode, setBountiesMode] = useState(false);
  const [exploreFocusSlug, setExploreFocusSlug] = useState<string | undefined>(undefined);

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

  if (exploreMode) {
    return (
      <PixelWorldExplore
        data={data}
        memberMap={memberMap}
        isDark={isDark}
        focusSlug={exploreFocusSlug}
        onExitExplore={() => setExploreMode(false)}
      />
    );
  }

  if (bountiesMode) {
    return (
      <BountiesFullView
        bounties={data.bounties || []}
        members={data.members || []}
        memberMap={memberMap}
        isDark={isDark}
        onBack={() => setBountiesMode(false)}
      />
    );
  }

  return (
    <div className="min-h-screen bg-background text-foreground">
      <header className="sticky top-0 z-20 bg-background/85 backdrop-blur-sm">
        <div className="mx-auto flex max-w-6xl items-center justify-between px-5 py-3">
          <div className="flex items-center gap-2.5">
            <span className="text-base font-semibold tracking-tight">CoLib</span>
            <Separator orientation="vertical" className="h-4" />
            <span className="font-mono text-xs text-muted-foreground">
              {data.today || "—"}
            </span>
          </div>
          <div className="flex items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              className="gap-1.5"
              onClick={() => {
                setExploreFocusSlug(undefined);
                setExploreMode(true);
              }}
            >
              <Compass className="size-3.5" />
              <span>探索像素大陆</span>
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="gap-1.5"
              onClick={() => setIsDark((v) => !v)}
            >
              {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
              <span>{isDark ? "浅色" : "深色"}</span>
            </Button>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-6xl space-y-5 px-5 py-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h1 className="text-2xl font-semibold tracking-tight tabular-nums">
            今日 {todayCount} 人在学
          </h1>
          <Badge
            variant="secondary"
            className="gap-1.5 px-3 py-1 font-mono text-xs tabular-nums"
          >
            <Flame className="size-3.5" />
            连学 {data.streak || 0} 天
          </Badge>
        </div>

        <KnowledgeGraphCard
          graph={data.graph}
          memberMap={memberMap}
          filterMemberId={filterMemberId}
          hoveredMemberId={hoveredMemberId}
          activeDate={hoveredDate || selectedDate || null}
          selectedNodeId={selectedNodeId}
          isDark={isDark}
          onSelectNode={setSelectedNodeId}
          onEnterExplore={(slug) => {
            setExploreFocusSlug(slug);
            setExploreMode(true);
          }}
        />

        <HeatmapCard
          members={data.members || []}
          memberMap={memberMap}
          heatmap={heatmap}
          activities={data.activities || []}
          filterMemberId={filterMemberId}
          hoveredMemberId={hoveredMemberId}
          selectedDate={effectiveDate}
          hoveredDate={hoveredDate}
          isDark={isDark}
          onFilterMember={setFilterMemberId}
          onHoverMember={setHoveredMemberId}
          onSelectDate={setSelectedDate}
          onHoverDate={setHoveredDate}
        />

        <div className="grid items-start gap-4 lg:grid-cols-12">
          <div className="lg:col-span-7">
            <BountiesCard
              bounties={data.bounties || []}
              memberMap={memberMap}
              filterMemberId={filterMemberId}
              hoveredMemberId={hoveredMemberId}
              activeBountyId={activeBountyId}
              isDark={isDark}
              onSelectBounty={(bid) => {
                const nextActive = activeBountyId === bid ? null : bid;
                setActiveBountyId(nextActive);
                if (!nextActive) {
                  setSelectedNodeId(null);
                  return;
                }
                const bounty = (data.bounties || []).find((b) => b.id === bid);
                if (!bounty) return;
                const bSec = bounty.citation?.match(/§\s*(\d+(?:\.\d+)?)/)?.[1];
                const bText = `${bounty.title} ${bounty.citation}`.toLowerCase();
                const match = (data.graph?.nodes || []).find((n) => {
                  if (n.kind !== "concept" && n.kind !== "gap") return false;
                  const slug = (n.slug ?? "").toLowerCase();
                  const slugSpaced = slug.replace(/-/g, " ");
                  if (slug && (bText.includes(slug) || bText.includes(slugSpaced))) return true;
                  if (bSec && n.citation && n.citation.includes(`§${bSec}`)) return true;
                  return false;
                });
                setSelectedNodeId(match ? match.id : null);
              }}
              onOpenAllBounties={() => setBountiesMode(true)}
            />
          </div>
          <div className="lg:col-span-5">
            <LibraryCard
              books={data.books || []}
              memberMap={memberMap}
              isDark={isDark}
            />
          </div>
        </div>
      </main>
    </div>
  );
}
