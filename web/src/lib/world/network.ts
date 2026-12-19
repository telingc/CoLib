import type { GraphLayout, GraphRoute, PositionedNode } from "../graphLayout";
import type { Point } from "./camera";
import { shareCorridors } from "./corridors";

// Only the pixel map has junctions. They are not graph nodes, and walking
// past a door on a shared stretch does not mean the two Wikis are linked.
export type Waypoint = Point & { junction?: boolean };
export type Road = GraphRoute & {
  segment?: { start: Waypoint; end: Waypoint; spur: boolean };
  shortcut?: boolean;
  role?: "trunk" | "access";
  members?: Set<string>;
};

function components(count: number) {
  const parent = Int32Array.from({ length: count }, (_, i) => i);
  function root(i: number) {
    while (parent[i] !== i) {
      parent[i] = parent[parent[i]];
      i = parent[i];
    }
    return i;
  }
  function join(a: number, b: number) {
    a = root(a);
    b = root(b);
    if (a === b) return false;
    parent[Math.max(a, b)] = Math.min(a, b);
    return true;
  }
  return { root, join };
}

const pair = (a: number, b: number) => Math.min(a, b) + "/" + Math.max(a, b);
const isTrail = (r: GraphRoute) => r.kind === "wikilink" || r.kind === "section";

// Each connected component gets its own road system. Pick nearby junctions
// in the three fixed graph lanes (at most 3 candidates per landmark). The
// minimum spanning tree favours actual short links; a few local crossings
// prevent a detour across the entire continent to reach the next lane.
function build(layout: GraphLayout) {
  const { rows, routes, blockHeight } = layout;
  const groups = components(rows.length);
  const links = new Map<string, GraphRoute>();
  const degree = new Uint32Array(rows.length);
  const travel = new Float64Array(rows.length);
  const separate: Road[] = [];
  for (const route of routes) {
    const a = route.from.row,
      b = route.to.row;
    if (!isTrail(route) || route.from.node.kind !== "concept" || route.to.node.kind !== "concept") {
      separate.push(route);
      continue;
    }
    const key = pair(a, b);
    const previous = links.get(key);
    if (!previous) {
      groups.join(a, b);
      degree[a]++;
      degree[b]++;
      travel[a] += Math.abs(a - b);
    }
    if (!previous || route.kind === "wikilink") links.set(key, route);
  }
  const regions = new Map<number, PositionedNode[]>();
  for (const p of rows) {
    if (!degree[p.row]) continue;
    const id = groups.root(p.row);
    const region = regions.get(id);
    if (region) region.push(p);
    else regions.set(id, [p]);
  }
  const spurs = new Map<number, Road>();
  const roads = new Map<number, Road[]>();
  const forest = components(rows.length);
  const remember = (row: number, road: Road) => {
    const list = roads.get(row);
    if (list) list.push(road);
    else roads.set(row, [road]);
  };
  for (const points of regions.values()) {
    // A connected group has to span the distance from its first row to
    // its last at least once. Any extra travel crosses those rows again.
    // Even three houses can send two parallel roads down a whole hillside.
    const span = points.at(-1)!.row - points[0].row;
    const crowded = span >= 8 && points.reduce((sum, p) => sum + travel[p.row], 0) >= span + 6;
    const dense =
      points.length >= 6 &&
      (points.some((p) => degree[p.row] >= 5) ||
        points.reduce((sum, p) => sum + degree[p.row], 0) >= 2.6 * points.length);
    if (!dense && !crowded) continue;
    const last: (PositionedNode | undefined)[] = [];
    const candidates: { road: Road; cost: number; direct: boolean }[] = [];
    for (const p of points) {
      // Keep a shared junction beside the house, with one short driveway.
      const dir = p.col === 2 ? -1 : 1;
      const gate = { x: p.x + dir * (p.isHub ? 35 : 29), y: p.y + 13 };
      spurs.set(p.row, {
        from: p,
        to: p,
        first: p.y,
        last: p.y,
        d: "",
        kind: "wikilink",
        segment: { start: { x: p.x, y: p.y + 10 }, end: gate, spur: true },
      });
      for (const other of last) {
        if (!other) continue;
        const start = spurs.get(other.row)!.segment!.end;
        const link = links.get(pair(other.row, p.row));
        const cost = Math.hypot(start.x - gate.x, start.y - gate.y) * (link ? 0.74 : 1);
        const road: Road = {
          from: other,
          to: p,
          first: other.y,
          last: p.y,
          d: "",
          kind: link?.kind ?? "wikilink",
          segment: { start, end: gate, spur: false },
        };
        candidates.push({ road, cost, direct: !!link });
      }
      last[p.col] = p;
    }
    candidates.sort(
      (a, b) => a.cost - b.cost || a.road.first - b.road.first || a.road.last - b.road.last,
    );
    const crossings = new Map<number, Set<number>>();
    for (const { road } of candidates) {
      const { from: a, to: b } = road;
      road.shortcut = !forest.join(a.row, b.row);
      if (road.shortcut || a.col === b.col) continue;
      for (let lane = Math.min(a.col, b.col); lane < Math.max(a.col, b.col); lane++) {
        const used = crossings.get(lane) ?? new Set<number>();
        used.add(Math.floor((a.row + b.row) / 2));
        crossings.set(lane, used);
      }
    }
    for (const { road, direct } of candidates) {
      const { from: a, to: b } = road;
      if (road.shortcut && (!direct || a.col === b.col || b.row - a.row > 4)) continue;
      if (a.col !== b.col) {
        const y = Math.floor((a.row + b.row) / 2);
        const banks = [Math.min(a.col, b.col)];
        if (Math.abs(a.col - b.col) === 2) banks.push(1);
        if (
          road.shortcut &&
          banks.some((lane) => {
            const occupied = crossings.get(lane)!;
            for (let i = y - 5; i <= y + 5; i++) if (occupied.has(i)) return true;
            return false;
          })
        )
          continue;
        for (const lane of banks) crossings.get(lane)!.add(y);
      }
      separate.push(road);
      remember(a.row, road);
      remember(b.row, road);
    }
  }
  for (const link of links.values()) if (!spurs.has(link.from.row)) separate.push(link);
  separate.push(...spurs.values());
  const corridors = shareCorridors(layout, separate);

  // A pan only visits nearby blocks. Very long links on sparse maps retain
  // the same focus-only behaviour as the graph, without indexing every row.
  const blocks = new Map<number, Road[]>();
  const long: Road[] = [];
  for (const r of corridors.visible) {
    if (r.last - r.first > blockHeight) {
      long.push(r);
      continue;
    }
    const index = Math.floor(r.first / blockHeight);
    const list = blocks.get(index);
    if (list) list.push(r);
    else blocks.set(index, [r]);
  }
  function visible(top: number, bottom: number, detail = true, focus: string | null = null) {
    const found: Road[] = [];
    for (let i = Math.floor(top / blockHeight) - 1; i <= Math.floor(bottom / blockHeight); i++) {
      for (const r of blocks.get(i) ?? []) {
        if (r.last >= top && r.first <= bottom && (detail || !r.shortcut)) found.push(r);
      }
    }
    for (const r of long) {
      if (
        r.last >= top &&
        r.first <= bottom &&
        (!layout.dense || r.segment || r.from.node.id === focus || r.to.node.id === focus)
      )
        found.push(r);
    }
    return found;
  }

  // Resolve all real neighbours together in one traversal. The path union
  // highlights a shared bridge just once even when a hub has many links.
  let cached: { id: string; detail: boolean; paths: Set<Road> } | undefined;
  function active(id: string, detail = true) {
    if (cached?.id === id && cached.detail === detail) return cached.paths;
    const paths = new Set<Road>();
    const start = layout.positioned[id]?.row;
    const targets = new Set<number>();
    for (const link of layout.incident[id] ?? []) {
      const other = link.from.row === start ? link.to.row : link.from.row;
      if (!isTrail(link) || !spurs.has(start) || !spurs.has(other)) {
        paths.add(isTrail(link) ? (links.get(pair(start, other)) ?? link) : link);
      } else targets.add(other);
    }
    if (targets.size) {
      paths.add(spurs.get(start)!);
      const previous = new Map<number, Road>();
      const queue = [start];
      for (let i = 0; i < queue.length && targets.size; i++) {
        const row = queue[i];
        for (const road of roads.get(row) ?? []) {
          if (!detail && road.shortcut) continue;
          const next = road.from.row === row ? road.to.row : road.from.row;
          if (next === start || previous.has(next)) continue;
          previous.set(next, road);
          queue.push(next);
          if (!targets.delete(next)) continue;
          paths.add(spurs.get(next)!);
          let pos = next;
          while (pos !== start) {
            const step = previous.get(pos)!;
            if (paths.has(step)) break;
            paths.add(step);
            pos = step.from.row === pos ? step.to.row : step.from.row;
          }
        }
      }
    }
    cached = { id, detail, paths: corridors.expand(paths) };
    return cached.paths;
  }
  return { visible, active };
}

const networks = new WeakMap<GraphLayout, ReturnType<typeof build>>();
export function roadNetwork(layout: GraphLayout) {
  let network = networks.get(layout);
  if (!network) {
    network = build(layout);
    networks.set(layout, network);
  }
  return network;
}
