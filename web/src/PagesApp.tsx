import { useEffect, useMemo, useState } from "react";
import { Moon, Sun } from "lucide-react";
import { BountyDetail } from "@/components/BountyDetail";
import { BountiesCard } from "@/components/BountiesCard";
import { BountiesFullView } from "@/components/BountiesFullView";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryFullView } from "@/components/LibraryFullView";
import { useDashboardReturn } from "@/components/useDashboardReturn";
import { LibraryCard } from "@/components/LibraryCard";
import { PixelWorldExplore } from "@/components/PixelWorldExplore";
import { Button } from "@/components/ui/button";
import { useGraphLayout } from "@/components/useGraphLayout";
import { EMPTY_DASHBOARD, type DashboardData, type DashboardMember } from "@/lib/types";

function readEmbeddedDashboard(): DashboardData {
  const el = document.getElementById("colib-data");
  if (!el || !el.textContent) return EMPTY_DASHBOARD;
  try {
    const parsed = JSON.parse(el.textContent) as Partial<DashboardData>;
    if (parsed && Array.isArray(parsed.heatmap) && Array.isArray(parsed.members)) {
      return parsed as DashboardData;
    }
  } catch {
    // Invalid or unpopulated template. Keep the production board empty.
  }
  return EMPTY_DASHBOARD;
}

export function PagesApp() {
  const [data] = useState<DashboardData>(() => readEmbeddedDashboard());
  const [isDark, setIsDark] = useState(false);
  const [filterMemberId, setFilterMemberId] = useState<string | null>(null);
  const [hoveredMemberId, setHoveredMemberId] = useState<string | null>(null);
  const [selectedDate, setSelectedDate] = useState("");
  const [hoveredDate, setHoveredDate] = useState<string | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [activeBountyId, setActiveBountyId] = useState<string | null>(null);
  const [exploreMode, setExploreMode] = useState(false);
  const [catalog, setCatalog] = useState<"library" | "bounties">();
  const leaveBoard = useDashboardReturn(!catalog && !exploreMode);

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

  const heatmap = useMemo(
    () => [...(data.earlier_days ?? []), ...(data.heatmap ?? [])],
    [data.earlier_days, data.heatmap],
  );

  const effectiveDate = useMemo(() => {
    if (
      selectedDate &&
      selectedDate >= heatmap[0]?.date &&
      selectedDate <= (heatmap.at(-1)?.date ?? "")
    ) {
      return selectedDate;
    }
    return data.today || heatmap[heatmap.length - 1]?.date || "";
  }, [selectedDate, heatmap, data.today]);

  const { layout, viewport, compact } = useGraphLayout(data.graph);
  const shared = {
    viewport,
    layout,
    memberMap,
    filterMemberId,
    selectedNodeId,
    onSelectNode: setSelectedNodeId,
    isDark,
  };
  const openExplore = () => {
    setHoveredDate(null);
    setHoveredMemberId(null);
    setExploreMode(true);
  };

  const detail = activeBountyId && data.bounties?.find((b) => b.id === activeBountyId);
  const bountyDetail = detail && (
    <BountyDetail
      key={detail.id}
      entry={detail}
      data={data}
      memberMap={memberMap}
      isDark={isDark}
      onClose={() => setActiveBountyId(null)}
    />
  );
  if (data === EMPTY_DASHBOARD) {
    return (
      <p role="status" className="p-8 text-center text-sm text-muted-foreground">
        未能加载看板数据，请刷新页面重试。
      </p>
    );
  }
  if (catalog === "library") {
    return (
      <LibraryFullView
        books={data.books || []}
        memberMap={memberMap}
        onBack={() => setCatalog(undefined)}
      />
    );
  }
  if (catalog === "bounties") {
    return (
      <>
        {bountyDetail}
        <BountiesFullView
          onSelectBounty={setActiveBountyId}
          bounties={data.bounties || []}
          members={data.members || []}
          memberMap={memberMap}
          isDark={isDark}
          onBack={() => setCatalog(undefined)}
        />
      </>
    );
  }

  return (
    <>
      <div
        inert={exploreMode}
        aria-hidden={exploreMode || undefined}
        className="global-shell min-h-screen bg-background p-3 text-foreground sm:p-6"
      >
        <main className="global-grid">
          <div className="board-primary min-w-0">
            <KnowledgeGraphCard
              actions={
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={isDark ? "浅色" : "深色"}
                  onClick={() => setIsDark((v) => !v)}
                >
                  {isDark ? <Sun /> : <Moon />}
                </Button>
              }
              {...shared}
              compact={compact}
              exploring={exploreMode}
              hoveredMemberId={hoveredMemberId}
              activeDate={hoveredDate || selectedDate || null}
              onEnterExplore={openExplore}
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
          </div>
          <div className="board-side flex min-w-0 flex-col gap-4">
            <div className="board-shelves grid min-w-0 items-start gap-4">
              <BountiesCard
                bounties={data.bounties || []}
                memberMap={memberMap}
                filterMemberId={filterMemberId}
                hoveredMemberId={hoveredMemberId}
                isDark={isDark}
                onSelectBounty={setActiveBountyId}
                onOpenAllBounties={() => {
                  leaveBoard('[aria-label="更多悬赏"]');
                  setCatalog("bounties");
                }}
              />
              <LibraryCard
                fill
                books={data.books || []}
                memberMap={memberMap}
                onBrowse={() => {
                  leaveBoard("[data-library-launcher]");
                  setCatalog("library");
                }}
              />
            </div>
            <footer className="mt-auto py-2 text-right text-xs font-semibold tracking-tight text-muted-foreground">
              CoLib
            </footer>
          </div>
        </main>
      </div>
      {bountyDetail}
      {exploreMode && (
        <PixelWorldExplore
          {...shared}
          data={data}
          onFilterMember={setFilterMemberId}
          onSelectBounty={setActiveBountyId}
          onExitExplore={() => setExploreMode(false)}
        />
      )}
    </>
  );
}
