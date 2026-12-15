import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeftRight, Compass, PlusCircle, Sparkles } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type {
  DashboardGraph,
  DashboardGraphEdge,
  DashboardGraphNode,
  DashboardMember,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface KnowledgeGraphCardProps {
  graph?: DashboardGraph;
  memberMap: Record<string, DashboardMember>;
  filterMemberId: string | null;
  hoveredMemberId?: string | null;
  activeDate?: string | null;
  selectedNodeId?: string | null;
  isDark: boolean;
  compact?: boolean;
  canAttachContext?: boolean;
  onSelectNode?: (nodeId: string | null) => void;
  onInspect?: (path: string) => void;
  onOpenGapBounty?: (gapSlug: string) => void;
  onAttachContext?: (label: string, text: string) => void;
  onEnterExplore?: (focusSlug?: string) => void;
}

interface PositionedNode {
  node: DashboardGraphNode;
  col: number;
  x: number;
  y: number;
  isHub: boolean;
}

const COLS = 3;
const COL_TIE_ORDER = [1, 0, 2];

function shortLabel(label: string, maxLen: number): string {
  const clean = label.replace(/^导读：/, "").trim();
  return clean.length > maxLen ? `${clean.slice(0, maxLen - 1)}…` : clean;
}

function crossColBezier(x1: number, y1: number, x2: number, y2: number): string {
  const midY = (y1 + y2) * 0.5;
  return `M ${x1.toFixed(1)} ${y1.toFixed(1)} C ${x1.toFixed(1)} ${midY.toFixed(1)}, ${x2.toFixed(1)} ${midY.toFixed(1)}, ${x2.toFixed(1)} ${y2.toFixed(1)}`;
}

function edgeWeight(kind: string): number {
  if (kind === "wikilink") return 3;
  if (kind === "section") return 2;
  return 1;
}

export function KnowledgeGraphCard({
  graph,
  memberMap,
  filterMemberId,
  hoveredMemberId = null,
  activeDate = null,
  selectedNodeId = null,
  isDark,
  compact = false,
  canAttachContext = false,
  onSelectNode,
  onInspect,
  onOpenGapBounty,
  onAttachContext,
  onEnterExplore,
}: KnowledgeGraphCardProps) {
  const wikiNodes = useMemo(
    () =>
      (graph?.nodes ?? []).filter(
        (n) => n.kind === "concept" || n.kind === "gap",
      ),
    [graph],
  );

  const wikiNodeIds = useMemo(
    () => new Set(wikiNodes.map((n) => n.id)),
    [wikiNodes],
  );

  const wikiEdges = useMemo(
    () =>
      (graph?.edges ?? []).filter(
        (e) => wikiNodeIds.has(e.source) && wikiNodeIds.has(e.target),
      ),
    [graph, wikiNodeIds],
  );

  const [internalSelectedId, setInternalSelectedId] = useState<string>("");
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const hoverTimerRef = useRef<number | null>(null);
  const scrollWrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    return () => {
      if (hoverTimerRef.current) window.clearTimeout(hoverTimerRef.current);
    };
  }, []);

  const enterNodeHover = (id: string) => {
    if (hoverTimerRef.current) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
    setHoveredId(id);
  };

  const leaveNodeHover = (id: string) => {
    if (hoverTimerRef.current) window.clearTimeout(hoverTimerRef.current);
    hoverTimerRef.current = window.setTimeout(() => {
      setHoveredId((prev) => (prev === id ? null : prev));
      hoverTimerRef.current = null;
    }, 60);
  };

  const selectedId = selectedNodeId ?? internalSelectedId;
  const setSelectedId = (id: string | null) => {
    setInternalSelectedId(id ?? "");
    onSelectNode?.(id);
  };

  const degreeMap = useMemo(() => {
    const deg: Record<string, number> = {};
    for (const e of wikiEdges) {
      deg[e.source] = (deg[e.source] || 0) + 1;
      deg[e.target] = (deg[e.target] || 0) + 1;
    }
    return deg;
  }, [wikiEdges]);

  const width = compact ? 360 : 640;

  const {
    positioned,
    svgHeight,
    railSegments,
    backboneSegments,
  } = useMemo(() => {
    const sorted = [...wikiNodes].sort((a, b) => {
      const da = a.created_at || a.meta || "0000-00-00";
      const db = b.created_at || b.meta || "0000-00-00";
      if (db !== da) return db.localeCompare(da);
      if (a.kind !== b.kind) return a.kind === "concept" ? -1 : 1;
      return a.label.localeCompare(b.label);
    });

    const colXs = [width * 0.22, width * 0.5, width * 0.78];
    const rowStep = 48;
    const topPad = 34;
    const height = Math.max(
      240,
      topPad + Math.max(0, sorted.length - 1) * rowStep + 38,
    );

    // Adjacency lookup for lane-affinity placement
    const adj: Record<string, Array<{ other: string; weight: number }>> = {};
    for (const e of wikiEdges as DashboardGraphEdge[]) {
      const w = edgeWeight(e.kind);
      (adj[e.source] ??= []).push({ other: e.target, weight: w });
      (adj[e.target] ??= []).push({ other: e.source, weight: w });
    }

    const colCounts = [0, 0, 0];
    const placedCol: Record<string, number> = {};
    const placedRow: Record<string, number> = {};
    const map: Record<string, PositionedNode> = {};
    const colNodes: Array<Array<{ x: number; y: number; kind: string }>> = [
      [],
      [],
      [],
    ];

    sorted.forEach((node, idx) => {
      const minLoad = Math.min(...colCounts);

      let prefCol: number | null = null;
      let bestScore = -1;
      let bestRowDist = Infinity;
      for (const nb of adj[node.id] ?? []) {
        const nbCol = placedCol[nb.other];
        if (nbCol === undefined) continue;
        const rowDist = Math.abs(idx - (placedRow[nb.other] ?? idx));
        if (
          nb.weight > bestScore ||
          (nb.weight === bestScore && rowDist < bestRowDist)
        ) {
          bestScore = nb.weight;
          bestRowDist = rowDist;
          prefCol = nbCol;
        }
      }

      let col: number;
      if (prefCol !== null && colCounts[prefCol] <= minLoad + 2) {
        col = prefCol;
      } else {
        col = COL_TIE_ORDER.reduce((best, c) =>
          colCounts[c] < colCounts[best] ? c : best,
        );
      }

      colCounts[col] += 1;
      placedCol[node.id] = col;
      placedRow[node.id] = idx;

      const x = colXs[col];
      const y = topPad + idx * rowStep;
      const isHub =
        (degreeMap[node.id] || 0) >= 3 || node.contributors.length >= 2;
      map[node.id] = { node, col, x, y, isHub };
      colNodes[col].push({ x, y, kind: node.kind });
    });

    const rails: Array<{ x: number; y1: number; y2: number }> = [];
    const backbones: Array<{ x: number; y1: number; y2: number }> = [];
    for (let c = 0; c < COLS; c++) {
      const list = colNodes[c];
      if (list.length >= 2) {
        rails.push({
          x: colXs[c],
          y1: list[0].y,
          y2: list[list.length - 1].y,
        });
      }
      const conceptsInCol = list.filter((it) => it.kind === "concept");
      for (let i = 0; i < conceptsInCol.length - 1; i++) {
        backbones.push({
          x: conceptsInCol[i].x,
          y1: conceptsInCol[i].y,
          y2: conceptsInCol[i + 1].y,
        });
      }
    }

    return {
      positioned: map,
      svgHeight: height,
      railSegments: rails,
      backboneSegments: backbones,
    };
  }, [wikiNodes, wikiEdges, degreeMap, width]);

  useEffect(() => {
    if (scrollWrapRef.current) {
      scrollWrapRef.current.scrollTop = 0;
    }
  }, [wikiNodes.length]);

  const effectiveSelectedId = useMemo(() => {
    if (selectedId && positioned[selectedId]) return selectedId;
    return "";
  }, [selectedId, positioned]);

  const activeNeighbors = useMemo(() => {
    const set = new Set<string>();
    const focusId = hoveredId || effectiveSelectedId;
    if (!focusId) return set;
    set.add(focusId);
    for (const e of wikiEdges) {
      if (e.source === focusId) set.add(e.target);
      if (e.target === focusId) set.add(e.source);
    }
    return set;
  }, [wikiEdges, effectiveSelectedId, hoveredId]);

  const selectedNode = effectiveSelectedId
    ? positioned[effectiveSelectedId]?.node
    : undefined;
  const hoveredPos = hoveredId ? positioned[hoveredId] : undefined;

  const activeMember = hoveredMemberId ?? filterMemberId;
  const isNodeVisibleByMember = (node: DashboardGraphNode) => {
    if (!activeMember) return true;
    return node.contributors.includes(activeMember);
  };

  return (
    <section
      aria-label="知识图谱"
      className={cn(
        "rounded-xl bg-card/55",
        compact ? "space-y-2 p-2.5" : "space-y-2.5 p-3.5",
      )}
    >
      {wikiNodes.length === 0 ? (
        <div
          onClick={() => onEnterExplore?.()}
          className="flex h-44 cursor-pointer flex-col items-center justify-center gap-1.5 rounded-lg bg-muted/25 text-xs text-muted-foreground transition-colors hover:bg-muted/40"
        >
          <Compass className="size-4 opacity-70" />
          <span>暂无 Wiki 知识节点 · 点击进入探索大陆</span>
        </div>
      ) : (
        <>
          <div className="group relative overflow-hidden rounded-lg bg-muted/25">
            {onEnterExplore && (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onEnterExplore(selectedNode?.slug ?? undefined);
                }}
                className="absolute top-2 right-2 z-20 inline-flex cursor-pointer items-center gap-1 rounded-full bg-background/80 px-2.5 py-1 text-[10px] font-medium text-muted-foreground opacity-80 backdrop-blur-xs transition-all group-hover:opacity-100 hover:bg-background hover:text-foreground"
              >
                <Compass className="size-3" />
                <span>探索模式</span>
              </button>
            )}

            <div
              ref={scrollWrapRef}
              className={cn(
                "relative overflow-y-auto overflow-x-hidden",
                compact ? "max-h-[268px]" : "max-h-[340px]",
              )}
            >
              <svg
                viewBox={`0 0 ${width} ${svgHeight}`}
                style={{ height: svgHeight }}
                preserveAspectRatio="xMidYMid meet"
                className="block w-full select-none"
              >
                <defs>
                  {wikiNodes.map((node) => {
                    if (node.contributors.length < 2) return null;
                    const colors = node.contributors
                      .map((id) => memberMap[id])
                      .filter(Boolean)
                      .map((m) => (isDark ? m.dark_color : m.light_color));
                    if (colors.length < 2) return null;
                    return (
                      <linearGradient
                        key={`grad-${node.id}`}
                        id={`grad-${node.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`}
                        x1="0%"
                        y1="0%"
                        x2="100%"
                        y2="100%"
                      >
                        {colors.map((c, i) => (
                          <stop
                            key={c + i}
                            offset={`${Math.round((i / (colors.length - 1)) * 100)}%`}
                            stopColor={c}
                          />
                        ))}
                      </linearGradient>
                    );
                  })}
                </defs>

                {/* Clicking blank background enters pixel RPG explore mode */}
                <rect
                  x={0}
                  y={0}
                  width={width}
                  height={svgHeight}
                  fill="transparent"
                  className={cn(onEnterExplore && "cursor-pointer")}
                  onClick={() => onEnterExplore?.()}
                />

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
                    className="pointer-events-none text-foreground/8"
                  />
                ))}

                {/* Within-column vertical backbone segments (straight vertical lines) */}
                {backboneSegments.map((seg, idx) => (
                  <line
                    key={`bb-${idx}`}
                    x1={seg.x}
                    y1={seg.y1}
                    x2={seg.x}
                    y2={seg.y2}
                    stroke="currentColor"
                    strokeWidth={1.2}
                    className="pointer-events-none text-foreground/18"
                  />
                ))}

                {/* Wiki edges: straight vertical within same column, S-curve cubic Bezier across columns */}
                {wikiEdges.map((e, idx) => {
                  const s = positioned[e.source];
                  const t = positioned[e.target];
                  if (!s || !t) return null;
                  const focusId = hoveredId || effectiveSelectedId;
                  const touchesFocus =
                    e.source === focusId || e.target === focusId;
                  const memberDim =
                    activeMember &&
                    !isNodeVisibleByMember(s.node) &&
                    !isNodeVisibleByMember(t.node);
                  const dateHighlight =
                    activeDate &&
                    ((s.node.active_dates?.includes(activeDate) ?? false) ||
                      (t.node.active_dates?.includes(activeDate) ?? false));

                  const dash =
                    e.kind === "gap"
                      ? "4 3"
                      : e.kind === "section"
                        ? "2 2"
                        : undefined;
                  const cls = cn(
                    "pointer-events-none transition-opacity duration-200 ease-out",
                    touchesFocus || dateHighlight
                      ? "text-foreground/75"
                      : e.kind === "gap"
                        ? "text-muted-foreground/45"
                        : "text-border",
                    memberDim && "opacity-30",
                  );

                  if (s.col === t.col) {
                    return (
                      <line
                        key={`${e.source}-${e.target}-${idx}`}
                        x1={s.x}
                        y1={s.y}
                        x2={t.x}
                        y2={t.y}
                        stroke="currentColor"
                        strokeDasharray={dash}
                        strokeWidth={touchesFocus || dateHighlight ? 1.8 : 1.15}
                        className={cls}
                      />
                    );
                  }

                  return (
                    <path
                      key={`${e.source}-${e.target}-${idx}`}
                      d={crossColBezier(s.x, s.y, t.x, t.y)}
                      fill="none"
                      stroke="currentColor"
                      strokeDasharray={dash}
                      strokeWidth={touchesFocus || dateHighlight ? 1.8 : 1.15}
                      className={cls}
                    />
                  );
                })}

                {/* Wiki nodes (concepts + unresolved gaps only) */}
                {wikiNodes.map((node) => {
                  const pos = positioned[node.id];
                  if (!pos) return null;
                  const isSel = node.id === effectiveSelectedId;
                  const isHovered = node.id === hoveredId;
                  const isNeighbor = activeNeighbors.has(node.id);
                  const dateMatch = Boolean(
                    activeDate && node.active_dates?.includes(activeDate),
                  );
                  const memberDimmed = Boolean(
                    activeMember && !isNodeVisibleByMember(node),
                  );
                  const clickFocusDimmed =
                    Boolean(effectiveSelectedId) &&
                    !isNeighbor &&
                    !dateMatch;
                  const dimmed = memberDimmed || clickFocusDimmed;

                  const gradId = `grad-${node.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
                  const singleMember = node.contributors[0]
                    ? memberMap[node.contributors[0]]
                    : undefined;
                  const memberColor = singleMember
                    ? isDark
                      ? singleMember.dark_color
                      : singleMember.light_color
                    : "var(--muted-foreground)";
                  const hasCoAuthors =
                    node.contributors.length >= 2 &&
                    node.contributors.filter((id) => memberMap[id]).length >= 2;
                  const fillColor = hasCoAuthors ? `url(#${gradId})` : memberColor;
                  const baseR = pos.isHub
                    ? compact
                      ? 7.5
                      : 8.5
                    : compact
                      ? 5.8
                      : 6.8;

                  return (
                    <g
                      key={node.id}
                      transform={`translate(${pos.x}, ${pos.y})`}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelectedId(isSel ? null : node.id);
                      }}
                      onMouseEnter={() => enterNodeHover(node.id)}
                      onMouseLeave={() => leaveNodeHover(node.id)}
                      tabIndex={0}
                      onFocus={() => enterNodeHover(node.id)}
                      onBlur={() => leaveNodeHover(node.id)}
                      className={cn(
                        "cursor-pointer outline-none transition-opacity duration-200 ease-out",
                        dimmed ? "opacity-35" : "opacity-100",
                      )}
                    >
                      <circle r={compact ? 14 : 17} fill="transparent" />

                      {dateMatch && (
                        <circle
                          r={baseR + 5.5}
                          fill="none"
                          stroke={memberColor}
                          strokeOpacity={0.75}
                          strokeWidth={1.4}
                        />
                      )}

                      {node.kind === "concept" && (
                        <>
                          {(isSel || isHovered || hasCoAuthors) && (
                            <circle
                              r={baseR + 2.6}
                              fill="none"
                              stroke={
                                isSel || isHovered
                                  ? "var(--foreground)"
                                  : `url(#${gradId})`
                              }
                              strokeOpacity={isSel || isHovered ? 0.85 : 0.7}
                              strokeWidth={isSel || isHovered ? 1.4 : 1.5}
                            />
                          )}
                          <circle
                            r={baseR}
                            fill={fillColor}
                            className="stroke-background"
                            strokeWidth={1.5}
                          />
                        </>
                      )}

                      {node.kind === "gap" && (
                        <>
                          {(isSel || isHovered) && (
                            <circle
                              r={baseR + 4}
                              fill="none"
                              className="stroke-foreground/60"
                              strokeWidth={1.2}
                            />
                          )}
                          <circle
                            r={baseR + 1}
                            fill="var(--background)"
                            fillOpacity={0.65}
                            stroke="var(--muted-foreground)"
                            strokeOpacity={isSel || isHovered ? 0.9 : 0.55}
                            strokeWidth={1.3}
                            strokeDasharray="3 2.5"
                          />
                          <circle
                            r={2}
                            className="pointer-events-none fill-muted-foreground/60"
                          />
                        </>
                      )}
                    </g>
                  );
                })}
              </svg>

              {/* Floating single-line hover label */}
              {hoveredPos && (
                <div
                  style={{
                    left: `${Math.min(78, Math.max(22, (hoveredPos.x / width) * 100))}%`,
                    top: hoveredPos.y,
                  }}
                  className={cn(
                    "pointer-events-none absolute z-10 flex max-w-[220px] -translate-x-1/2 items-center gap-1.5 rounded-full bg-popover/95 px-2.5 py-1 text-[11px] font-medium text-popover-foreground shadow-sm backdrop-blur-xs",
                    hoveredPos.y < 52
                      ? "translate-y-4"
                      : "-translate-y-[calc(100%+12px)]",
                  )}
                >
                  <div className="flex shrink-0 items-center gap-0.5">
                    {hoveredPos.node.contributors.map((cid) => {
                      const m = memberMap[cid];
                      if (!m) return null;
                      return (
                        <span
                          key={cid}
                          className="size-2 rounded-full"
                          style={{
                            background: isDark ? m.dark_color : m.light_color,
                          }}
                        />
                      );
                    })}
                  </div>
                  <span className="truncate">
                    {hoveredPos.node.kind === "gap"
                      ? `缺口 · ${hoveredPos.node.label}`
                      : hoveredPos.node.label}
                  </span>
                </div>
              )}
            </div>
          </div>

          {selectedNode && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-muted/45 px-2.5 py-1.5">
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <Badge
                  variant="secondary"
                  className="shrink-0 px-1.5 py-0 font-mono text-[10px]"
                >
                  {selectedNode.kind === "gap" ? "缺口" : "概念"}
                </Badge>
                <span className="truncate text-xs font-medium">
                  {selectedNode.label}
                </span>
                {selectedNode.citation && (
                  <span className="hidden truncate font-mono text-[10px] text-muted-foreground sm:inline">
                    {shortLabel(selectedNode.citation, 22)}
                  </span>
                )}
              </div>

              <div className="flex shrink-0 items-center gap-1">
                {canAttachContext && onAttachContext && (
                  <Button
                    variant="ghost"
                    size="xs"
                    className="h-6 gap-1 px-2 text-[11px]"
                    onClick={() =>
                      onAttachContext(
                        selectedNode.label,
                        selectedNode.kind === "gap"
                          ? `CoLib 知识缺口：\`${selectedNode.slug ?? selectedNode.label}\`（${selectedNode.meta ?? "待补充"}）`
                          : `CoLib 节点：${selectedNode.label}${selectedNode.path ? ` (\`${selectedNode.path}\`)` : ""}`,
                      )
                    }
                  >
                    <Sparkles className="size-3" />
                    挂上下文
                  </Button>
                )}

                {onInspect &&
                  selectedNode.kind === "concept" &&
                  selectedNode.path && (
                    <Button
                      variant="secondary"
                      size="xs"
                      className="h-6 gap-1 px-2 text-[11px]"
                      onClick={() => onInspect(selectedNode.path!)}
                    >
                      <ArrowLeftRight className="size-3" />
                      对照原稿
                    </Button>
                  )}

                {onOpenGapBounty && selectedNode.kind === "gap" && (
                  <Button
                    variant="secondary"
                    size="xs"
                    className="h-6 gap-1 px-2 text-[11px]"
                    onClick={() =>
                      onOpenGapBounty(selectedNode.slug ?? selectedNode.label)
                    }
                  >
                    <PlusCircle className="size-3" />
                    发起悬赏
                  </Button>
                )}
              </div>
            </div>
          )}
        </>
      )}
    </section>
  );
}
