import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeftRight, BookOpen, Compass, PlusCircle, Sparkles } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type {
  DashboardGraph,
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
  onOpenBook?: (bookSlug: string) => void;
  onOpenGapBounty?: (gapSlug: string) => void;
  onAttachContext?: (label: string, text: string) => void;
  onEnterExplore?: (focusSlug?: string) => void;
  onAction?: (promptText: string) => void;
}

interface PositionedNode {
  node: DashboardGraphNode;
  x: number;
  y: number;
  isHub: boolean;
}

function shortLabel(label: string, maxLen: number): string {
  const clean = label.replace(/^导读：/, "").trim();
  return clean.length > maxLen ? `${clean.slice(0, maxLen - 1)}…` : clean;
}

function bezierPath(x1: number, y1: number, x2: number, y2: number): string {
  const dy = y2 - y1;
  const dx = x2 - x1;
  const bend = Math.min(64, Math.max(22, Math.abs(dy) * 0.42 + Math.abs(dx) * 0.16));
  const cy1 = y1 + (dy >= 0 ? bend : -bend) * 0.65;
  const cy2 = y2 - (dy >= 0 ? bend : -bend) * 0.65;
  return `M ${x1.toFixed(1)} ${y1.toFixed(1)} C ${(x1 + dx * 0.18).toFixed(1)} ${cy1.toFixed(1)}, ${(x2 - dx * 0.18).toFixed(1)} ${cy2.toFixed(1)}, ${x2.toFixed(1)} ${y2.toFixed(1)}`;
}

function spreadVerticalSlots(items: Array<{ id: string; desiredY: number }>, minGap: number, minY: number, maxY: number): Record<string, number> {
  const sorted = [...items].sort((a, b) => a.desiredY - b.desiredY);
  const ys = sorted.map((it) => Math.max(minY, Math.min(maxY, it.desiredY)));
  for (let i = 1; i < ys.length; i++) {
    if (ys[i] - ys[i - 1] < minGap) {
      ys[i] = ys[i - 1] + minGap;
    }
  }
  for (let i = ys.length - 1; i >= 0; i--) {
    if (ys[i] > maxY) ys[i] = maxY;
    if (i > 0 && ys[i] - ys[i - 1] < minGap) {
      ys[i - 1] = ys[i] - minGap;
    }
  }
  const out: Record<string, number> = {};
  sorted.forEach((it, idx) => {
    out[it.id] = Math.max(minY, Math.min(maxY, ys[idx]));
  });
  return out;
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
  onOpenBook,
  onOpenGapBounty,
  onAttachContext,
  onEnterExplore,
  onAction,
}: KnowledgeGraphCardProps) {
  const nodes = useMemo(() => graph?.nodes ?? [], [graph]);
  const edges = useMemo(() => graph?.edges ?? [], [graph]);

  const [internalSelectedId, setInternalSelectedId] = useState<string>("");
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const scrollWrapRef = useRef<HTMLDivElement | null>(null);

  const selectedId = selectedNodeId ?? internalSelectedId;
  const setSelectedId = (id: string | null) => {
    setInternalSelectedId(id ?? "");
    onSelectNode?.(id);
  };

  const degreeMap = useMemo(() => {
    const deg: Record<string, number> = {};
    for (const e of edges) {
      deg[e.source] = (deg[e.source] || 0) + 1;
      deg[e.target] = (deg[e.target] || 0) + 1;
    }
    return deg;
  }, [edges]);

  const width = compact ? 380 : 680;
  const rowH = compact ? 54 : 58;

  const { positioned, svgHeight, trunkPoints } = useMemo(() => {
    const books = nodes.filter((n) => n.kind === "book");
    const bounties = nodes.filter((n) => n.kind === "bounty");
    const growth = nodes
      .filter((n) => n.kind === "concept" || n.kind === "gap")
      .sort((a, b) => {
        const da = a.created_at || a.meta || "0000-00-00";
        const db = b.created_at || b.meta || "0000-00-00";
        if (da !== db) return da.localeCompare(db);
        if (a.kind !== b.kind) return a.kind === "concept" ? -1 : 1;
        return a.label.localeCompare(b.label);
      });

    const totalRows = Math.max(growth.length, books.length, bounties.length, 1);
    const height = Math.max(256, totalRows * rowH + 64);

    const map: Record<string, PositionedNode> = {};
    const centerX = compact ? width * 0.52 : width * 0.5;
    const laneOffsets = compact ? [0, -56, 56, -28, 34] : [0, -112, 112, -58, 66];
    const stemCoords: Array<{ id: string; x: number; y: number }> = [];

    // Oldest at the bottom -> newest growing upward at the top
    const topPad = 36;
    const bottomY = height - 34;
    const usableSpan = Math.max(120, bottomY - topPad);

    growth.forEach((node, idx) => {
      const t = growth.length <= 1 ? 0.5 : idx / (growth.length - 1);
      const y = bottomY - t * usableSpan;
      const lane =
        node.kind === "gap"
          ? idx % 2 === 0
            ? laneOffsets[2] + (compact ? 14 : 26)
            : laneOffsets[1] - (compact ? 12 : 24)
          : laneOffsets[idx % laneOffsets.length];
      const x = centerX + lane;
      const isHub = (degreeMap[node.id] || 0) >= 3 || node.contributors.length >= 2;
      map[node.id] = { node, x, y, isHub };
      if (node.kind === "concept") {
        stemCoords.push({ id: node.id, x, y });
      }
    });

    const bookX = compact ? 34 : 68;
    const desiredBooks = books.map((bk, idx) => {
      const linkedYs = edges
        .filter((e) => e.source === bk.id || e.target === bk.id)
        .map((e) => (e.source === bk.id ? map[e.target]?.y : map[e.source]?.y))
        .filter((v): v is number => typeof v === "number");
      const avgY =
        linkedYs.length > 0
          ? linkedYs.reduce((a, b) => a + b, 0) / linkedYs.length
          : bottomY - ((idx + 0.5) / Math.max(1, books.length)) * usableSpan * 0.7;
      return { id: bk.id, desiredY: avgY };
    });
    const bookYs = spreadVerticalSlots(desiredBooks, 44, 34, height - 34);
    books.forEach((bk) => {
      map[bk.id] = {
        node: bk,
        x: bookX,
        y: bookYs[bk.id] ?? height * 0.5,
        isHub: false,
      };
    });

    const bountyX = compact ? width - 32 : width - 66;
    const desiredBounties = bounties.map((b, idx) => {
      const linkedYs = edges
        .filter((e) => e.source === b.id || e.target === b.id)
        .map((e) => (e.source === b.id ? map[e.target]?.y : map[e.source]?.y))
        .filter((v): v is number => typeof v === "number");
      const avgY =
        linkedYs.length > 0
          ? linkedYs.reduce((a, c) => a + c, 0) / linkedYs.length
          : topPad + ((idx + 0.5) / Math.max(1, bounties.length)) * usableSpan * 0.7;
      return { id: b.id, desiredY: avgY };
    });
    const bountyYs = spreadVerticalSlots(desiredBounties, 42, 34, height - 34);
    bounties.forEach((b) => {
      map[b.id] = {
        node: b,
        x: bountyX,
        y: bountyYs[b.id] ?? height * 0.35,
        isHub: false,
      };
    });

    return { positioned: map, svgHeight: height, trunkPoints: stemCoords };
  }, [nodes, edges, degreeMap, width, rowH, compact]);

  // Keep the newest top growth tips visible when the graph updates
  useEffect(() => {
    if (scrollWrapRef.current) {
      scrollWrapRef.current.scrollTop = 0;
    }
  }, [nodes.length]);

  const effectiveSelectedId = useMemo(() => {
    if (selectedId && positioned[selectedId]) return selectedId;
    return "";
  }, [selectedId, positioned]);

  const activeNeighbors = useMemo(() => {
    const set = new Set<string>();
    const focusId = hoveredId || effectiveSelectedId;
    if (!focusId) return set;
    set.add(focusId);
    for (const e of edges) {
      if (e.source === focusId) set.add(e.target);
      if (e.target === focusId) set.add(e.source);
    }
    return set;
  }, [edges, effectiveSelectedId, hoveredId]);

  const selectedNode = effectiveSelectedId
    ? positioned[effectiveSelectedId]?.node
    : undefined;
  const hoveredPos = hoveredId ? positioned[hoveredId] : undefined;

  const activeMember = hoveredMemberId ?? filterMemberId;
  const isNodeVisibleByMember = (node: DashboardGraphNode) => {
    if (!activeMember) return true;
    return node.contributors.includes(activeMember);
  };

  const hasDateMatch = useMemo(() => {
    if (!activeDate) return false;
    return nodes.some((n) => n.active_dates?.includes(activeDate));
  }, [nodes, activeDate]);

  return (
    <section
      aria-label="知识图谱"
      className={cn(
        "rounded-xl bg-card/55",
        compact ? "space-y-2 p-2.5" : "space-y-2.5 p-3.5",
      )}
    >
      {nodes.length === 0 ? (
        <div
          onClick={() => onEnterExplore?.()}
          className="flex h-44 cursor-pointer flex-col items-center justify-center gap-1.5 rounded-lg bg-muted/25 text-xs text-muted-foreground transition-colors hover:bg-muted/40"
        >
          <Compass className="size-4 opacity-70" />
          <span>暂无知识节点 · 点击进入探索大陆</span>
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
                  {nodes.map((node) => {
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

                {/* Upward chronological trunk (straight line segments bottom -> top) */}
                {trunkPoints.length >= 2 &&
                  trunkPoints.slice(0, -1).map((pt, idx) => {
                    const next = trunkPoints[idx + 1];
                    return (
                      <line
                        key={`stem-${pt.id}-${next.id}`}
                        x1={pt.x}
                        y1={pt.y}
                        x2={next.x}
                        y2={next.y}
                        stroke="currentColor"
                        strokeWidth={1.1}
                        className="pointer-events-none text-foreground/12"
                      />
                    );
                  })}

                {/* Cross-branch curved links (Bezier curves + dashed gaps/bounties) */}
                {edges.map((e, idx) => {
                  const s = positioned[e.source];
                  const t = positioned[e.target];
                  if (!s || !t) return null;
                  const focusId = hoveredId || effectiveSelectedId;
                  const touchesFocus = e.source === focusId || e.target === focusId;
                  const memberDim =
                    activeMember &&
                    !isNodeVisibleByMember(s.node) &&
                    !isNodeVisibleByMember(t.node);
                  const dateHighlight =
                    activeDate &&
                    ((s.node.active_dates?.includes(activeDate) ?? false) ||
                      (t.node.active_dates?.includes(activeDate) ?? false));

                  return (
                    <path
                      key={`${e.source}-${e.target}-${idx}`}
                      d={bezierPath(s.x, s.y, t.x, t.y)}
                      fill="none"
                      stroke="currentColor"
                      strokeDasharray={
                        e.kind === "gap" || e.kind === "bounty"
                          ? "4 3"
                          : e.kind === "section"
                            ? "2 2"
                            : undefined
                      }
                      strokeWidth={touchesFocus || dateHighlight ? 1.75 : 1}
                      className={cn(
                        "pointer-events-none transition-opacity duration-150",
                        touchesFocus || dateHighlight
                          ? "text-foreground/70"
                          : e.kind === "gap"
                            ? "text-muted-foreground/45"
                            : "text-border",
                        memberDim && "opacity-15",
                      )}
                    />
                  );
                })}

                {/* Nodes */}
                {nodes.map((node) => {
                  const pos = positioned[node.id];
                  if (!pos) return null;
                  const isSel = node.id === effectiveSelectedId;
                  const isHovered = node.id === hoveredId;
                  const isNeighbor = activeNeighbors.has(node.id);
                  const dateMatch = Boolean(
                    activeDate && node.active_dates?.includes(activeDate),
                  );
                  const memberDimmed = Boolean(activeMember && !isNodeVisibleByMember(node));
                  const focusDimmed =
                    Boolean(hoveredId || effectiveSelectedId) &&
                    !isNeighbor &&
                    !dateMatch;
                  const dateDimmed =
                    !hoveredId &&
                    !effectiveSelectedId &&
                    hasDateMatch &&
                    !dateMatch &&
                    node.kind !== "book";
                  const dimmed = memberDimmed || focusDimmed || dateDimmed;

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
                  const baseR = pos.isHub ? (compact ? 7.5 : 8.5) : compact ? 5.8 : 6.8;

                  return (
                    <g
                      key={node.id}
                      transform={`translate(${pos.x}, ${pos.y})`}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelectedId(isSel ? null : node.id);
                      }}
                      onMouseEnter={() => setHoveredId(node.id)}
                      onMouseLeave={() =>
                        setHoveredId((prev) => (prev === node.id ? null : prev))
                      }
                      tabIndex={0}
                      onFocus={() => setHoveredId(node.id)}
                      onBlur={() =>
                        setHoveredId((prev) => (prev === node.id ? null : prev))
                      }
                      className={cn(
                        "cursor-pointer outline-none transition-opacity duration-150",
                        dimmed ? "opacity-20" : "opacity-100",
                      )}
                    >
                      <circle r={compact ? 14 : 17} fill="transparent" />

                      {/* Heatmap date cross-highlight pulse ring */}
                      {dateMatch && (
                        <circle
                          r={baseR + 5.5}
                          fill="none"
                          stroke={memberColor}
                          strokeOpacity={0.75}
                          strokeWidth={1.4}
                        />
                      )}

                      {node.kind === "book" && (
                        <>
                          {isSel && (
                            <rect
                              x={-11}
                              y={-11}
                              width={22}
                              height={22}
                              rx={6}
                              className="fill-none stroke-foreground/75"
                              strokeWidth={1.3}
                            />
                          )}
                          <rect
                            x={-8}
                            y={-8}
                            width={16}
                            height={16}
                            rx={4}
                            className="fill-card stroke-foreground/65"
                            strokeWidth={isSel || isHovered ? 1.8 : 1.2}
                          />
                          <text
                            textAnchor="middle"
                            dy="0.34em"
                            className="pointer-events-none fill-foreground font-mono text-[8px] font-semibold"
                          >
                            B
                          </text>
                        </>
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
                            className="fill-muted-foreground/60 pointer-events-none"
                          />
                        </>
                      )}

                      {node.kind === "bounty" && (
                        <>
                          <circle
                            r={compact ? 7 : 8.5}
                            fill="var(--background)"
                            stroke={memberColor}
                            strokeWidth={isSel || isHovered ? 1.9 : 1.35}
                            strokeDasharray="3 2"
                          />
                          <text
                            textAnchor="middle"
                            dy="0.34em"
                            fill={memberColor}
                            className="pointer-events-none font-mono text-[9px] font-bold"
                          >
                            ?
                          </text>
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
                  {selectedNode.kind === "book"
                    ? "教材"
                    : selectedNode.kind === "bounty"
                      ? "悬赏"
                      : selectedNode.kind === "gap"
                        ? "缺口"
                        : "概念"}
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

                {onOpenBook && selectedNode.kind === "book" && (
                  <Button
                    variant="secondary"
                    size="xs"
                    className="h-6 gap-1 px-2 text-[11px]"
                    onClick={() =>
                      onOpenBook(selectedNode.id.replace(/^book:/, ""))
                    }
                  >
                    <BookOpen className="size-3" />
                    打开 PDF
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

                {onAction && selectedNode.kind === "bounty" && (
                  <Button
                    variant="secondary"
                    size="xs"
                    className="h-6 px-2 text-[11px]"
                    onClick={() =>
                      onAction(
                        `请帮我调取 ${selectedNode.label} 的关联资料，我想接榜解答。`,
                      )
                    }
                  >
                    接榜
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
