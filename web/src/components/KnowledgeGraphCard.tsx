import { useMemo, useState } from "react";
import { ArrowLeftRight, BookOpen, Network } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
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
  isDark: boolean;
  compact?: boolean;
  onInspect?: (path: string) => void;
  onOpenBook?: (bookSlug: string) => void;
  onAction?: (promptText: string) => void;
}

interface PositionedNode {
  node: DashboardGraphNode;
  x: number;
  y: number;
}

function shortLabel(label: string, maxLen: number): string {
  const clean = label.replace(/^导读：/, "").trim();
  return clean.length > maxLen ? `${clean.slice(0, maxLen - 1)}…` : clean;
}

export function KnowledgeGraphCard({
  graph,
  memberMap,
  filterMemberId,
  isDark,
  compact = false,
  onInspect,
  onOpenBook,
  onAction,
}: KnowledgeGraphCardProps) {
  const nodes = useMemo(() => graph?.nodes ?? [], [graph]);
  const edges = useMemo(() => graph?.edges ?? [], [graph]);

  const [selectedId, setSelectedId] = useState<string>("");
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const width = compact ? 420 : 760;
  const height = compact ? 245 : 340;

  const positioned = useMemo(() => {
    const books = nodes.filter((n) => n.kind === "book");
    const concepts = nodes.filter((n) => n.kind === "concept");
    const bounties = nodes.filter((n) => n.kind === "bounty");

    const map: Record<string, PositionedNode> = {};
    const bookX = compact ? 46 : 82;
    books.forEach((node, idx) => {
      const y = ((idx + 1) / (books.length + 1)) * (height - 36) + 18;
      map[node.id] = { node, x: bookX, y };
    });

    const bountyX = compact ? width - 44 : width - 82;
    bounties.forEach((node, idx) => {
      const y = ((idx + 1) / (bounties.length + 1)) * (height - 40) + 20;
      map[node.id] = { node, x: bountyX, y };
    });

    const cx = compact ? width * 0.51 : width * 0.5;
    const cy = height * 0.5;
    const rx = compact ? 104 : 210;
    const ry = compact ? 86 : 124;
    const nCount = concepts.length;

    concepts.forEach((node, idx) => {
      if (nCount === 1) {
        map[node.id] = { node, x: cx, y: cy };
        return;
      }
      const ring = idx % 2 === 0 ? 1 : 0.56;
      const angle = (idx / nCount) * Math.PI * 2 - Math.PI / 2;
      const x = cx + Math.cos(angle) * rx * ring;
      const y = cy + Math.sin(angle) * ry * ring;
      map[node.id] = { node, x, y };
    });

    return map;
  }, [nodes, width, height, compact]);

  const effectiveSelectedId = useMemo(() => {
    if (selectedId && positioned[selectedId]) return selectedId;
    const firstConcept = nodes.find((n) => n.kind === "concept");
    return firstConcept?.id ?? nodes[0]?.id ?? "";
  }, [selectedId, positioned, nodes]);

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

  const isNodeVisibleByMember = (node: DashboardGraphNode) => {
    if (!filterMemberId) return true;
    return node.contributors.includes(filterMemberId);
  };

  return (
    <Card className={cn("gap-0 overflow-hidden py-0", compact ? "shadow-none" : "shadow-xs")}>
      <CardHeader className={cn("border-b", compact ? "px-3.5 py-2.5" : "px-5 py-3.5")}>
        <CardTitle className="flex items-center gap-1.5 text-xs font-semibold sm:text-sm">
          <Network className="size-3.5 text-muted-foreground" />
          <span>知识图谱</span>
        </CardTitle>
      </CardHeader>

      <CardContent className={cn("space-y-2.5", compact ? "p-3" : "p-4")}>
        {nodes.length === 0 ? (
          <div className="py-10 text-center text-xs text-muted-foreground">
            暂无知识节点
          </div>
        ) : (
          <>
            <div className="relative overflow-hidden rounded-lg border bg-muted/20">
              <svg
                viewBox={`0 0 ${width} ${height}`}
                preserveAspectRatio="xMidYMid meet"
                className={cn(
                  "block w-full select-none",
                  compact ? "h-[245px]" : "h-[340px]",
                )}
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

                {/* Edges */}
                {edges.map((e, idx) => {
                  const s = positioned[e.source];
                  const t = positioned[e.target];
                  if (!s || !t) return null;
                  const focusId = hoveredId || effectiveSelectedId;
                  const touchesFocus = e.source === focusId || e.target === focusId;
                  const memberDim =
                    filterMemberId &&
                    !isNodeVisibleByMember(s.node) &&
                    !isNodeVisibleByMember(t.node);
                  return (
                    <line
                      key={`${e.source}-${e.target}-${idx}`}
                      x1={s.x}
                      y1={s.y}
                      x2={t.x}
                      y2={t.y}
                      stroke="currentColor"
                      strokeDasharray={
                        e.kind === "bounty" ? "3 3" : e.kind === "section" ? "2 2" : undefined
                      }
                      strokeWidth={touchesFocus ? 1.8 : 1}
                      className={cn(
                        "transition-opacity duration-150",
                        touchesFocus ? "text-foreground/75" : "text-border",
                        memberDim && "opacity-15",
                      )}
                    />
                  );
                })}

                {/* Nodes: pure geometry (Color = Member, Shape = Object) */}
                {nodes.map((node) => {
                  const pos = positioned[node.id];
                  if (!pos) return null;
                  const isSel = node.id === effectiveSelectedId;
                  const isHovered = node.id === hoveredId;
                  const isNeighbor = activeNeighbors.has(node.id);
                  const dimmed =
                    (filterMemberId && !isNodeVisibleByMember(node)) ||
                    (!hoveredId && Boolean(effectiveSelectedId) && !isNeighbor) ||
                    (Boolean(hoveredId) && !isNeighbor);

                  const gradId = `grad-${node.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
                  const singleMember = node.contributors[0]
                    ? memberMap[node.contributors[0]]
                    : undefined;
                  const memberColor = singleMember
                    ? isDark
                      ? singleMember.dark_color
                      : singleMember.light_color
                    : "var(--muted-foreground)";
                  const fillColor =
                    node.contributors.length >= 2 &&
                    node.contributors.filter((id) => memberMap[id]).length >= 2
                      ? `url(#${gradId})`
                      : memberColor;

                  return (
                    <g
                      key={node.id}
                      transform={`translate(${pos.x}, ${pos.y})`}
                      onClick={() => setSelectedId(node.id)}
                      onMouseEnter={() => setHoveredId(node.id)}
                      onMouseLeave={() => setHoveredId((prev) => (prev === node.id ? null : prev))}
                      tabIndex={0}
                      onFocus={() => setHoveredId(node.id)}
                      onBlur={() => setHoveredId((prev) => (prev === node.id ? null : prev))}
                      className={cn(
                        "cursor-pointer outline-none transition-opacity duration-150",
                        dimmed ? "opacity-25" : "opacity-100",
                      )}
                    >
                      {/* Generous invisible hit target for effortless hover/click */}
                      <circle r={compact ? 13 : 16} fill="transparent" />

                      {node.kind === "book" && (
                        <>
                          {isSel && (
                            <rect
                              x={compact ? -11 : -13}
                              y={compact ? -11 : -13}
                              width={compact ? 22 : 26}
                              height={compact ? 22 : 26}
                              rx={6}
                              className="fill-none stroke-foreground/70"
                              strokeWidth={1.3}
                            />
                          )}
                          <rect
                            x={compact ? -8 : -10}
                            y={compact ? -8 : -10}
                            width={compact ? 16 : 20}
                            height={compact ? 16 : 20}
                            rx={4}
                            className="fill-card stroke-foreground/65"
                            strokeWidth={isSel || isHovered ? 2 : 1.25}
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
                          {(isSel || isHovered) && (
                            <circle
                              r={compact ? 9.5 : 11.5}
                              className="fill-none stroke-foreground/80"
                              strokeWidth={1.5}
                            />
                          )}
                          <circle
                            r={compact ? 6 : 7.5}
                            fill={fillColor}
                            className="stroke-background"
                            strokeWidth={1.5}
                          />
                        </>
                      )}

                      {node.kind === "bounty" && (
                        <>
                          <circle
                            r={compact ? 7.5 : 9}
                            fill="var(--background)"
                            stroke={memberColor}
                            strokeWidth={isSel || isHovered ? 2 : 1.4}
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

              {/* Floating single-line hover label (replaces permanent gray text under nodes) */}
              {hoveredPos && (
                <div
                  style={{
                    left: `${Math.min(82, Math.max(18, (hoveredPos.x / width) * 100))}%`,
                    top: `${(hoveredPos.y / height) * 100}%`,
                  }}
                  className={cn(
                    "pointer-events-none absolute z-10 flex max-w-[230px] -translate-x-1/2 items-center gap-1.5 rounded-full border bg-popover/95 px-2.5 py-1 text-[11px] font-medium text-popover-foreground shadow-sm backdrop-blur-xs",
                    hoveredPos.y < height * 0.28
                      ? "translate-y-3.5"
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
                  <span className="truncate">{hoveredPos.node.label}</span>
                </div>
              )}
            </div>

            {selectedNode && (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/35 px-2.5 py-2">
                <div className="flex min-w-0 flex-1 items-center gap-2">
                  <Badge variant="outline" className="shrink-0 font-mono text-[10px]">
                    {selectedNode.kind === "book"
                      ? "教材"
                      : selectedNode.kind === "bounty"
                        ? "悬赏"
                        : "概念"}
                  </Badge>
                  <span className="truncate text-xs font-medium">
                    {selectedNode.label}
                  </span>
                  {selectedNode.citation && (
                    <Badge
                      variant="secondary"
                      className="hidden shrink-0 font-mono text-[10px] sm:inline-flex"
                    >
                      {shortLabel(selectedNode.citation, 24)}
                    </Badge>
                  )}
                  <div className="flex shrink-0 items-center gap-1">
                    {selectedNode.contributors.map((cid) => {
                      const m = memberMap[cid];
                      if (!m) return null;
                      return (
                        <span
                          key={cid}
                          title={m.display_name}
                          className="size-2 rounded-full"
                          style={{
                            background: isDark ? m.dark_color : m.light_color,
                          }}
                        />
                      );
                    })}
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-1.5">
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
                  {onAction && selectedNode.kind === "bounty" && (
                    <Button
                      variant="outline"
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
      </CardContent>
    </Card>
  );
}
