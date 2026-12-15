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

  const width = compact ? 356 : 680;
  const height = compact ? 196 : 272;

  const positioned = useMemo(() => {
    const books = nodes.filter((n) => n.kind === "book");
    const concepts = nodes.filter((n) => n.kind === "concept");
    const bounties = nodes.filter((n) => n.kind === "bounty");

    const map: Record<string, PositionedNode> = {};
    const bookX = compact ? 42 : 76;
    books.forEach((node, idx) => {
      const y = ((idx + 1) / (books.length + 1)) * (height - 24) + 12;
      map[node.id] = { node, x: bookX, y };
    });

    const bountyX = compact ? width - 40 : width - 80;
    bounties.forEach((node, idx) => {
      const y = ((idx + 1) / (bounties.length + 1)) * (height - 28) + 14;
      map[node.id] = { node, x: bountyX, y };
    });

    const cx = compact ? width * 0.52 : width * 0.5;
    const cy = height * 0.5;
    const rx = compact ? 86 : 185;
    const ry = compact ? 70 : 98;
    const nCount = concepts.length;

    concepts.forEach((node, idx) => {
      if (nCount === 1) {
        map[node.id] = { node, x: cx, y: cy };
        return;
      }
      const ring = idx % 2 === 0 ? 1 : 0.54;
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
    if (!effectiveSelectedId) return set;
    set.add(effectiveSelectedId);
    for (const e of edges) {
      if (e.source === effectiveSelectedId) set.add(e.target);
      if (e.target === effectiveSelectedId) set.add(e.source);
    }
    return set;
  }, [edges, effectiveSelectedId]);

  const selectedNode = effectiveSelectedId
    ? positioned[effectiveSelectedId]?.node
    : undefined;

  const isNodeVisibleByMember = (node: DashboardGraphNode) => {
    if (!filterMemberId) return true;
    return node.contributors.includes(filterMemberId);
  };

  const conceptCount = nodes.filter((n) => n.kind === "concept").length;
  const bookCount = nodes.filter((n) => n.kind === "book").length;

  return (
    <Card className={cn("gap-0 overflow-hidden py-0", compact ? "shadow-none" : "shadow-xs")}>
      <CardHeader className={cn("border-b", compact ? "px-3.5 py-2.5" : "px-5 py-3.5")}>
        <CardTitle className="flex items-center justify-between text-xs font-semibold sm:text-sm">
          <span className="flex items-center gap-1.5">
            <Network className="size-3.5 text-muted-foreground" />
            <span>知识图谱</span>
          </span>
          <div className="flex items-center gap-1.5">
            <Badge variant="secondary" className="font-mono text-[10px] tabular-nums">
              {conceptCount} 概念
            </Badge>
            <Badge variant="outline" className="font-mono text-[10px] tabular-nums">
              {edges.length} 关联
            </Badge>
            {!compact && bookCount > 0 && (
              <Badge variant="outline" className="font-mono text-[10px] tabular-nums">
                {bookCount} 馆藏
              </Badge>
            )}
          </div>
        </CardTitle>
      </CardHeader>

      <CardContent className={cn("space-y-2.5", compact ? "p-2.5" : "p-4")}>
        {nodes.length === 0 ? (
          <div className="py-8 text-center text-xs text-muted-foreground">
            暂无知识节点
          </div>
        ) : (
          <>
            <div className="rounded-lg border bg-muted/25">
              <svg
                viewBox={`0 0 ${width} ${height}`}
                className={cn("w-full select-none", compact ? "h-[190px]" : "h-[268px]")}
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
                  const touchesSelected =
                    e.source === effectiveSelectedId || e.target === effectiveSelectedId;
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
                      strokeWidth={touchesSelected ? 1.7 : 1}
                      className={cn(
                        "transition-opacity",
                        touchesSelected
                          ? "text-foreground/75"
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
                  const isNeighbor = activeNeighbors.has(node.id);
                  const dimmed =
                    (filterMemberId && !isNodeVisibleByMember(node)) ||
                    (Boolean(effectiveSelectedId) && !isNeighbor);

                  const gradId = `grad-${node.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
                  const singleMember = node.contributors[0]
                    ? memberMap[node.contributors[0]]
                    : undefined;
                  const fillColor =
                    node.contributors.length >= 2 &&
                    node.contributors.filter((id) => memberMap[id]).length >= 2
                      ? `url(#${gradId})`
                      : singleMember
                        ? isDark
                          ? singleMember.dark_color
                          : singleMember.light_color
                        : "var(--muted-foreground)";

                  const showLabel =
                    !compact || isSel || node.kind !== "concept" || isNeighbor;

                  return (
                    <g
                      key={node.id}
                      transform={`translate(${pos.x}, ${pos.y})`}
                      onClick={() => setSelectedId(node.id)}
                      className={cn(
                        "cursor-pointer transition-opacity",
                        dimmed ? "opacity-25" : "opacity-100",
                      )}
                    >
                      <title>{node.label}</title>

                      {node.kind === "book" && (
                        <>
                          <rect
                            x={compact ? -8 : -10}
                            y={compact ? -8 : -10}
                            width={compact ? 16 : 20}
                            height={compact ? 16 : 20}
                            rx={4}
                            className={cn(
                              "fill-card stroke-foreground/60",
                              isSel && "stroke-foreground stroke-2",
                            )}
                            strokeWidth={isSel ? 2 : 1.2}
                          />
                          <text
                            textAnchor="middle"
                            dy="0.34em"
                            className="fill-foreground font-mono text-[8px] font-semibold"
                          >
                            B
                          </text>
                        </>
                      )}

                      {node.kind === "concept" && (
                        <>
                          {isSel && (
                            <circle
                              r={compact ? 9 : 11}
                              className="fill-none stroke-foreground"
                              strokeWidth={1.5}
                            />
                          )}
                          <circle
                            r={compact ? 5.5 : 7}
                            fill={fillColor}
                            className="stroke-background"
                            strokeWidth={1.5}
                          />
                        </>
                      )}

                      {node.kind === "bounty" && (
                        <>
                          <circle
                            r={compact ? 7 : 8.5}
                            className={cn(
                              "fill-destructive/15 stroke-destructive",
                              isSel && "stroke-2",
                            )}
                            strokeWidth={isSel ? 2 : 1.3}
                            strokeDasharray="3 2"
                          />
                          <text
                            textAnchor="middle"
                            dy="0.34em"
                            className="fill-destructive font-mono text-[8px] font-bold"
                          >
                            ?
                          </text>
                        </>
                      )}

                      {showLabel && (
                        <text
                          y={node.kind === "book" ? (compact ? 16 : 20) : (compact ? 14 : 18)}
                          textAnchor="middle"
                          className={cn(
                            "pointer-events-none fill-foreground text-[9px] sm:text-[10px]",
                            isSel ? "font-semibold" : "fill-muted-foreground",
                          )}
                        >
                          {shortLabel(node.label, compact ? 13 : 18)}
                        </text>
                      )}
                    </g>
                  );
                })}
              </svg>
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
