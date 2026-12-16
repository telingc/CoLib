import { useHoverIntent } from "@/components/useHoverIntent";
import { useEffect, useLayoutEffect, useMemo, useState, useRef } from "react";
import { NodeResults, useNodeSearch, useRowWindow } from "@/components/NodeSearch";
import { nextPoint, visibleRoutes, type GraphLayout } from "@/lib/graphLayout";
import { Search, X } from "lucide-react";
import { ContributorDots } from "@/components/ContributorDots";
import { ExploreButton } from "@/components/ExploreButton";
import type { DashboardGraphNode, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface KnowledgeGraphCardProps {
  layout: GraphLayout;
  viewport: React.RefObject<HTMLDivElement | null>;
  exploring: boolean;
  memberMap: Record<string, DashboardMember>;
  filterMemberId: string | null;
  hoveredMemberId?: string | null;
  activeDate?: string | null;
  selectedNodeId: string | null;
  isDark: boolean;
  compact?: boolean;
  actions?: React.ReactNode;
  onSelectNode: (nodeId: string | null) => void;
  onInspect?: (path: string) => void;
  onOpenGapBounty?: (gapSlug: string) => void;
  onEnterExplore?: () => void;
}

export function KnowledgeGraphCard({
  layout,
  viewport,
  exploring,
  memberMap,
  filterMemberId,
  hoveredMemberId = null,
  activeDate = null,
  selectedNodeId: selectedId,
  isDark,
  compact = false,
  actions,
  onSelectNode: select,
  onInspect,
  onOpenGapBounty,
  onEnterExplore,
}: KnowledgeGraphCardProps) {
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const search = useRef<HTMLInputElement>(null);

  const { rows, positioned, svgHeight, width, railSegments, adjacency } = layout;
  const effectiveSelectedId = selectedId && positioned[selectedId] ? selectedId : "";
  const focusId = effectiveSelectedId || (!exploring && hoveredId) || "";
  const searchState = useNodeSearch(layout, "graph", (p) => activate(p.node));
  const { query, clear, matches } = searchState;
  const searching = !exploring && searchState.expanded;
  const preview = useHoverIntent(setHoveredId, !effectiveSelectedId && !exploring && !searching);
  const { start, end, onScroll } = useRowWindow(
    viewport,
    rows.length,
    layout.rowStep,
    searching ? undefined : positioned[effectiveSelectedId]?.y,
    layout,
    effectiveSelectedId,
  );
  const windowRows = rows.slice(start, end);
  const routes = useMemo(
    () => visibleRoutes(layout, focusId, start * layout.rowStep, end * layout.rowStep),
    [layout, focusId, start, end],
  );
  useLayoutEffect(() => {
    if (exploring && query) clear();
  }, [exploring, searching]);

  useEffect(() => {
    if (exploring) return;
    const keyboard = (event: KeyboardEvent) => {
      if (
        (event.key !== "/" && event.key !== "／") ||
        event.isComposing ||
        event.defaultPrevented ||
        document.querySelector("dialog[open], [data-note-menu]") ||
        event.altKey ||
        event.metaKey ||
        event.ctrlKey ||
        (event.target as HTMLElement)?.closest?.("input,textarea,select,[contenteditable=true]") ||
        search.current?.closest("[inert]") ||
        !search.current?.offsetWidth
      )
        return;
      event.preventDefault();
      search.current.focus();
    };
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  }, [exploring]);

  const activeNeighbors = useMemo(() => {
    const set = new Set<string>();
    if (!focusId) return set;
    set.add(focusId);
    for (const neighbor of adjacency[focusId] ?? []) set.add(neighbor.other);
    return set;
  }, [adjacency, focusId]);

  const activate = (node: DashboardGraphNode) => {
    preview.cancel();
    select(node.id);
    if (node.kind === "concept" && node.path && onInspect) {
      onInspect(node.path);
    } else if (node.kind === "gap" && onOpenGapBounty) {
      onOpenGapBounty(node.slug ?? node.label);
    } else {
      onEnterExplore?.();
    }
  };

  const activeMember = hoveredMemberId ?? filterMemberId;
  const isNodeVisibleByMember = (node: DashboardGraphNode) => {
    if (!activeMember) return true;
    return node.contributors.includes(activeMember);
  };

  return (
    <section
      aria-label="知识图谱"
      className={cn(
        "panel-surface min-w-0 space-y-2 rounded-xl border",
        compact ? "p-2.5" : "p-3.5",
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-1.5">
        <h2 className="text-sm font-semibold">知识图谱</h2>
        <div className="ml-auto flex items-center gap-1">
          {actions}
          {onEnterExplore && (
            <ExploreButton
              compact={compact}
              graph={{ layout, viewport, selectedNodeId: selectedId, isDark }}
              onEnter={onEnterExplore}
            />
          )}
        </div>
      </div>
      {rows.length === 0 ? (
        <p className="py-8 text-center text-xs text-muted-foreground">还没有 Wiki 页面</p>
      ) : (
        <>
          <div className="flex items-center gap-2 rounded-lg border border-border/60 bg-background px-2.5 focus-within:ring-1 focus-within:ring-ring">
            <Search className="size-3.5 shrink-0 text-muted-foreground" />
            <input
              ref={search}
              id="graph-search"
              aria-label="查找图谱节点"
              title="查找概念、缺口或出处 (/)"
              {...searchState.inputProps}
              placeholder="查找概念、缺口或出处"
              className="h-8 min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-muted-foreground"
            />
            {query && (
              <button
                className="flex items-center gap-1 p-1 text-[11px] text-muted-foreground"
                aria-label="清空查找"
                onClick={() => {
                  clear();
                  search.current?.focus();
                }}
              >
                {matches.length}
                <X className="size-3.5" />
              </button>
            )}
          </div>
          {searching && (
            <NodeResults
              search={searchState}
              className={cn("bg-card", compact ? "max-h-[246px]" : "max-h-[356px]")}
            />
          )}
          <div
            ref={viewport}
            hidden={searching}
            onScroll={onScroll}
            onKeyDown={(event) => {
              const id = (event.target as HTMLElement).dataset.nodeId;
              if (
                !id ||
                event.metaKey ||
                event.ctrlKey ||
                event.altKey ||
                event.nativeEvent.isComposing
              )
                return;
              if (event.key.toLowerCase() === "m" && !event.repeat && onEnterExplore) {
                event.preventDefault();
                select(id);
                onEnterExplore();
                return;
              }
              if (!event.key.startsWith("Arrow")) return;
              const choices = filterMemberId
                ? rows.filter((p) => p.node.contributors.includes(filterMemberId))
                : rows;
              const next = nextPoint(choices, id, event.key);
              if (!next) return;
              event.preventDefault();
              select(next.node.id);
              preview.cancel();
              requestAnimationFrame(() =>
                viewport.current
                  ?.querySelector<HTMLButtonElement>('[data-row="' + next.row + '"]')
                  ?.focus({ preventScroll: true }),
              );
            }}
            className={cn(
              "graph-canvas relative overflow-x-hidden overflow-y-auto rounded-lg",
              compact ? "max-h-[246px]" : "max-h-[356px]",
            )}
          >
            <div className="relative" style={{ height: svgHeight }} onClick={() => select(null)}>
              <svg
                aria-hidden="true"
                viewBox={`0 0 ${width} ${svgHeight}`}
                preserveAspectRatio="none"
                className="pointer-events-none absolute inset-0 h-full w-full"
              >
                {/* Fixed 3-column faint vertical guide rails */}
                {railSegments.map((r, idx) => (
                  <line
                    key={`rail-${idx}`}
                    x1={r.x}
                    y1={r.y1}
                    x2={r.x}
                    y2={r.y2}
                    stroke="currentColor"
                    strokeWidth={1}
                    className="pointer-events-none text-foreground/5"
                    strokeDasharray="1 4"
                  />
                ))}

                {/* Wiki edges: straight vertical within same column, S-curve cubic Bezier across columns */}
                {routes.map(({ from: s, to: t, kind, d }) => {
                  const touchesFocus = s.node.id === focusId || t.node.id === focusId;
                  const memberDim =
                    activeMember &&
                    !isNodeVisibleByMember(s.node) &&
                    !isNodeVisibleByMember(t.node);
                  const dateHighlight =
                    activeDate &&
                    ((s.node.active_dates?.includes(activeDate) ?? false) ||
                      (t.node.active_dates?.includes(activeDate) ?? false));

                  const dash = kind === "gap" ? "4 4" : kind === "section" ? "1.5 3" : undefined;
                  const cls = cn(
                    "pointer-events-none transition-opacity duration-200 ease-out",
                    kind === "gap" ? "graph-gap-link" : "graph-link",
                    touchesFocus || dateHighlight
                      ? "opacity-95"
                      : memberDim || focusId
                        ? "opacity-20"
                        : kind === "gap"
                          ? "opacity-60"
                          : "opacity-45",
                  );

                  return (
                    <path
                      key={s.node.id + ":" + t.node.id + ":" + kind}
                      d={d}
                      fill="none"
                      stroke="currentColor"
                      strokeDasharray={dash}
                      vectorEffect="non-scaling-stroke"
                      strokeLinecap="round"
                      strokeWidth={touchesFocus || dateHighlight ? 2 : 1.4}
                      className={cls}
                    />
                  );
                })}
              </svg>
              {windowRows.map(({ node, row, x, y, isHub }) => {
                const selected = node.id === effectiveSelectedId;
                const gap = node.kind === "gap";
                const dateMatch = Boolean(activeDate && node.active_dates?.includes(activeDate));
                const dimmed =
                  !isNodeVisibleByMember(node) ||
                  Boolean(focusId && !activeNeighbors.has(node.id) && !dateMatch);
                return (
                  <button
                    key={node.id}
                    type="button"
                    title={node.label}
                    data-node-id={node.id}
                    data-row={row}
                    aria-label={`${gap ? "缺口" : "概念"} · ${node.label}`}
                    aria-pressed={selected}
                    style={{ top: y, left: `${(x / width) * 100}%` }}
                    className={cn(
                      "graph-chip absolute flex h-8 max-w-[32%] -translate-x-1/2 -translate-y-1/2 items-center gap-1.5 rounded-lg border bg-background px-2 text-xs shadow-xs transition-[border-color,background-color,opacity] hover:border-foreground/50 focus-visible:ring-2",
                      gap && "graph-gap",
                      isHub && "font-semibold",
                      dateMatch && "ring-2 ring-ring/60",
                      dimmed && !selected && "opacity-45 hover:opacity-65",
                    )}
                    {...preview.bind(node.id)}
                    onFocus={(event) => {
                      if (!effectiveSelectedId && event.currentTarget.matches(":focus-visible"))
                        preview.show(node.id, event.currentTarget);
                    }}
                    onBlur={preview.cancel}
                    onClick={(event) => {
                      event.stopPropagation();
                      activate(node);
                    }}
                  >
                    {gap ? (
                      <span className="font-mono font-bold">?</span>
                    ) : (
                      <ContributorDots ids={node.contributors} members={memberMap} dark={isDark} />
                    )}
                    <span className="truncate">{node.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        </>
      )}
    </section>
  );
}
