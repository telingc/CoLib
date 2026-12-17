import type { DashboardGraph, DashboardGraphNode } from "./types";

export const GRAPH_WIDTH = 600;
export const GRAPH_TOP = 24;

export interface PositionedNode {
  node: DashboardGraphNode;
  row: number;
  col: number;
  x: number;
  y: number;
  isHub: boolean;
  laneIndex: number;
}

const COLS = 3;
const LOCAL_ROWS = 10;
const COL_TIE_ORDER = [1, 0, 2];

function crossColBezier(x1: number, y1: number, x2: number, y2: number): string {
  const midY = (y1 + y2) * 0.5;
  return `M ${x1.toFixed(1)} ${y1.toFixed(1)} C ${x1.toFixed(1)} ${midY.toFixed(1)}, ${x2.toFixed(1)} ${midY.toFixed(1)}, ${x2.toFixed(1)} ${y2.toFixed(1)}`;
}

// Direct links stay vertical. If another card occupies that lane, bend
// around it so the route cannot be mistaken for two shorter links.
function routePath(from: PositionedNode, to: PositionedNode, laneWidth: number, rowStep: number) {
  const { x, y } = from;
  if (from.col !== to.col) return { d: crossColBezier(x, y, to.x, to.y) };
  if (Math.abs(from.laneIndex - to.laneIndex) <= 1) return { d: "M " + x + " " + y + " V " + to.y };
  const offset = (from.col === 0 ? -1 : 1) * laneWidth * 0.44;
  const bend = Math.sign(to.y - y) * Math.min(rowStep * 1.5, Math.abs(to.y - y) / 2);
  const outer = x + offset;
  return {
    d:
      "M " +
      x +
      " " +
      y +
      " Q " +
      outer +
      " " +
      y +
      " " +
      outer +
      " " +
      (y + bend) +
      " V " +
      (to.y - bend) +
      " Q " +
      outer +
      " " +
      to.y +
      " " +
      x +
      " " +
      to.y,
    bypass: { offset, rise: Math.abs(bend) },
  };
}

function edgeWeight(kind: string): number {
  if (kind === "wikilink") return 3;
  if (kind === "section") return 2;
  return 1;
}

function day(value?: string | null) {
  return value && /^\d{4}-\d{2}-\d{2}(?:T|$)/.test(value) ? value.slice(0, 10) : "";
}

// Legacy snapshots have the Wiki day in meta and a human-readable reference
// count for gaps. Never sort a count or an original note's age as an edit.
function lastDay(node: DashboardGraphNode) {
  return (
    day(node.updated_at) ||
    (node.kind === "concept" && day(node.meta)) ||
    day(node.active_dates?.at(-1)) ||
    day(node.created_at)
  );
}

// The graph and map share coordinates. Highlighting a member or hovering
// a node preserves all landmarks and routes.
export function layoutGraph(graph?: DashboardGraph, compact = false) {
  const wikiNodes = (graph?.nodes ?? []).filter((n) => n.kind === "concept" || n.kind === "gap");
  const days = new Map(wikiNodes.map((n) => [n.id, lastDay(n)]));
  const wikiEdges = (graph?.edges ?? []).filter((e) => days.has(e.source) && days.has(e.target));
  const width = compact ? 300 : GRAPH_WIDTH;
  const sorted = wikiNodes.sort((a, b) => {
    const da = days.get(a.id)!;
    const db = days.get(b.id)!;
    if (db !== da) return da > db ? -1 : 1;
    const order = (b.revision ?? 0) - (a.revision ?? 0);
    if (order) return order;
    if (a.kind !== b.kind) return a.kind === "concept" ? -1 : 1;
    return a.label.localeCompare(b.label) || a.id.localeCompare(b.id);
  });

  const colXs = [width / 6, width / 2, (width * 5) / 6];
  const rowStep = compact ? 40 : 44;
  const topPad = GRAPH_TOP;
  const height = Math.max(60, topPad + Math.max(0, sorted.length - 1) * rowStep + topPad);

  // Adjacency lookup for lane-affinity placement
  const adj: Record<string, Array<{ other: string; weight: number }>> = Object.create(null);
  for (const e of wikiEdges) {
    const w = edgeWeight(e.kind);
    (adj[e.source] ??= []).push({ other: e.target, weight: w });
    (adj[e.target] ??= []).push({ other: e.source, weight: w });
  }

  const colCounts = [0, 0, 0];
  const map: Record<string, PositionedNode> = Object.create(null);
  const colNodes: number[][] = [[], [], []];
  const byPath = new Map<string, PositionedNode>();

  sorted.forEach((node, idx) => {
    const minLoad = Math.min(...colCounts);

    let prefCol: number | null = null;
    let bestScore = -1;
    let bestRowDist = Infinity;
    for (const nb of adj[node.id] ?? []) {
      const neighbor = map[nb.other];
      // A vertical line through a third card looks like a false link.
      // Prefer the last node in a lane when choosing a straight connection.
      if (!neighbor || colNodes[neighbor.col].at(-1) !== neighbor.y) continue;
      const rowDist = topPad + idx * rowStep - neighbor.y;
      if (nb.weight > bestScore || (nb.weight === bestScore && rowDist < bestRowDist)) {
        bestScore = nb.weight;
        bestRowDist = rowDist;
        prefCol = neighbor.col;
      }
    }

    let col: number;
    if (prefCol !== null && colCounts[prefCol] <= minLoad + 1) {
      col = prefCol;
    } else {
      col = COL_TIE_ORDER.reduce((best, c) => (colCounts[c] < colCounts[best] ? c : best));
    }

    colCounts[col] += 1;

    const x = colXs[col];
    const y = topPad + idx * rowStep;
    const isHub = (adj[node.id]?.length ?? 0) >= 3 || node.contributors.length >= 2;
    map[node.id] = { node, row: idx, col, x, y, isHub, laneIndex: colNodes[col].length };
    colNodes[col].push(y);
    const path = node.path || (node.slug ? "wiki/" + node.slug + ".md" : undefined);
    if (path) byPath.set(path.toLowerCase(), map[node.id]);
  });

  const rails: Array<{ x: number; y1: number; y2: number }> = [];
  for (let c = 0; c < COLS; c++) {
    const list = colNodes[c];
    if (list.length >= 2) {
      rails.push({
        x: colXs[c],
        y1: list[0],
        y2: list[list.length - 1],
      });
    }
  }

  // In dense graphs, hundreds of long routes can cross a single viewport.
  // Keep nearby links in the overview and reveal all direct links on focus.
  const routes = wikiEdges.map(({ source, target, kind }) => {
    const from = map[source];
    const to = map[target];
    return {
      from,
      to,
      kind,
      first: Math.min(from.y, to.y),
      last: Math.max(from.y, to.y),
      ...routePath(from, to, width / COLS, rowStep),
    };
  });

  const incident: Record<string, typeof routes> = Object.create(null);
  const blockHeight = LOCAL_ROWS * rowStep;
  const dense = routes.length > 96;
  // Nearby routes cross at most two blocks. Long links live only in the
  // per-node index, where selection exposes them regardless of distance.
  const blocks = new Map<number, typeof routes>();
  for (const route of routes) {
    (incident[route.from.node.id] ??= []).push(route);
    (incident[route.to.node.id] ??= []).push(route);
    if (dense && route.last - route.first <= blockHeight) {
      const block = Math.floor(route.first / blockHeight);
      const list = blocks.get(block);
      if (list) list.push(route);
      else blocks.set(block, [route]);
    }
  }
  return {
    rows: sorted.map((node) => map[node.id]),
    gapCount: sorted.filter((node) => node.kind === "gap").length,
    rowStep,
    width,
    dense,
    blocks,
    blockHeight,
    incident,
    routes,
    positioned: map,
    byPath,
    svgHeight: height,
    railSegments: rails,
    adjacency: adj,
  };
}

export type GraphLayout = ReturnType<typeof layoutGraph>;

// New pages can sort above the current viewport. Preserve the nearest
// surviving landmark, with a small search radius for removals and filled gaps.
export function verticalShift(before: GraphLayout, after: GraphLayout, y: number) {
  if (before === after || !before.rows.length) return 0;
  const row = Math.min(
    before.rows.length - 1,
    Math.max(0, Math.round((y - GRAPH_TOP) / before.rowStep)),
  );
  // An edit can move the exact page under the pointer all the way to the
  // top. Neighbouring pages give a stable anchor for the reader in that case.
  const deltas: number[] = [];
  for (const offset of [0, -1, 1, -2, 2]) {
    const point = before.rows[row + offset];
    if (!point) continue;
    const next =
      after.positioned[point.node.id] ?? after.byPath.get(point.node.path?.toLowerCase() ?? "");
    if (next) deltas.push(next.y - point.y);
  }
  if (deltas.length < 3) return deltas[0] ?? 0;
  return deltas.sort((a, b) => a - b)[Math.floor(deltas.length / 2)];
}
export type GraphRoute = GraphLayout["routes"][number];

export function visibleRoutes(
  layout: GraphLayout,
  focusId: string | null,
  top: number,
  bottom: number,
) {
  const intersects = (r: GraphRoute) => r.last >= top && r.first <= bottom;
  if (!layout.dense) return layout.routes.filter(intersects);
  if (focusId) return (layout.incident[focusId] ?? []).filter(intersects);
  const { blocks, blockHeight } = layout;
  const visible: GraphRoute[] = [];
  for (let i = Math.floor(top / blockHeight) - 1; i <= Math.floor(bottom / blockHeight); i++) {
    for (const road of blocks.get(i) ?? []) if (intersects(road)) visible.push(road);
  }
  return visible;
}

export function findNodes(layout: GraphLayout, query: string) {
  const needle = query.trim().toLowerCase();
  if (!needle) return [];
  // Keep chronological order within each match quality. An exact slug or
  // title should always beat a passing mention in a textbook reference.
  const groups: PositionedNode[][] = [[], [], [], []];
  for (const p of layout.rows) {
    const title = p.node.label.toLowerCase();
    const slug = p.node.slug?.toLowerCase();
    if (title === needle || slug === needle) groups[0].push(p);
    else if (title.startsWith(needle) || slug?.startsWith(needle)) groups[1].push(p);
    else if (title.includes(needle) || slug?.includes(needle)) groups[2].push(p);
    else if (p.node.citation?.toLowerCase().includes(needle)) groups[3].push(p);
  }
  return groups.flat();
}

export function nextPoint(points: PositionedNode[], id: string | null, key: string) {
  if (!points.length) return;
  const index = points.findIndex((p) => p.node.id === id);
  if (index < 0) return points[0];
  if (key === "ArrowLeft" || key === "ArrowRight") {
    const direction = key === "ArrowLeft" ? -1 : 1;
    const from = points[index];
    let best: PositionedNode | undefined;
    let distance = Infinity;
    for (const p of points) {
      if ((p.col - from.col) * direction <= 0) continue;
      const d = Math.abs(p.y - from.y) + Math.abs(p.x - from.x) * 0.35;
      if (d < distance) {
        distance = d;
        best = p;
      }
    }
    if (best) return best;
  }
  const step = key === "ArrowDown" || key === "ArrowRight" ? 1 : -1;
  return points[(index + step + points.length) % points.length];
}

// Sample the same cubic, straight and bypass paths used by the graph. The
// centreline still uses route.d. These points orient stones and planks along it.
export function routeGuide(route: GraphRoute) {
  const { from, to, bypass } = route;
  const guide = [{ x: from.x, y: from.y }];
  const dx = to.x - from.x,
    dy = to.y - from.y;
  if (bypass) {
    const { offset, rise } = bypass;
    const bend = Math.sign(dy) * rise;
    for (let i = 1; i <= 16; ++i) {
      const t = i / 16;
      guide.push({ x: from.x + offset * t * (2 - t), y: from.y + bend * t * t });
    }
    for (let i = 16; i > 0; --i) {
      const t = i / 16;
      guide.push({ x: to.x + offset * t * (2 - t), y: to.y - bend * t * t });
    }
  } else if (dx) {
    for (let i = 1; i < 48; ++i) {
      const t = i / 48;
      guide.push({
        x: from.x + dx * t * t * (3 - 2 * t),
        y: from.y + dy * t * (1.5 + t * (t - 1.5)),
      });
    }
  }
  guide.push({ x: to.x, y: to.y });
  return guide;
}
