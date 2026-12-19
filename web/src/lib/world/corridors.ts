import type { GraphLayout, PositionedNode } from "../graphLayout";
import type { Point } from "./camera";
import type { Road, Waypoint } from "./network";

type Access = Road & { segment: NonNullable<Road["segment"]>; members: Set<string> };
type Stop = { node: PositionedNode; at: Waypoint; index: number; access: Access };
type Passage = { a: Stop; b: Stop; trunk: Road[] };

const OVERLAP_ROWS = 6;
const byHeight = (a: Road, b: Road) => a.first - b.first || a.last - b.last;

// Count the start positions of six-row windows crossed by three or more
// roads. The prefix sum keeps this linear even on a long, sparsely linked map.
function parallel(layout: GraphLayout, roads: Road[]) {
  const candidates = roads.filter((r) => r.last - r.first >= 9 * layout.rowStep);
  if (candidates.length < 3) return [];
  const overlap = new Int32Array(layout.rows.length + 1);
  for (const { from, to } of candidates) {
    overlap[Math.min(from.row, to.row)]++;
    overlap[Math.max(from.row, to.row) - OVERLAP_ROWS + 1]--;
  }
  let depth = 0,
    count = 0;
  for (let i = 0; i < overlap.length; i++) {
    depth += overlap[i];
    if (depth >= 3) count++;
    overlap[i] = count;
  }
  return candidates
    .filter(
      ({ from, to }) =>
        overlap[Math.max(from.row, to.row) - OVERLAP_ROWS] >
        (overlap[Math.min(from.row, to.row) - 1] ?? 0),
    )
    .sort(byHeight);
}

// Each original link keeps its own two exits and an interval on the trunk.
// Sharing a physical path never adds neighbours to the Wiki graph.
export function shareCorridors(layout: GraphLayout, roads: Road[]) {
  const passages = new Map<Road, Passage>();
  const pieces: Road[] = [];
  const permanent = roads.filter(
    (r) =>
      (r.kind === "wikilink" || r.kind === "section") &&
      r.from !== r.to &&
      r.from.node.kind === "concept" &&
      r.to.node.kind === "concept" &&
      !r.shortcut &&
      (!layout.dense || r.segment || r.last - r.first <= layout.blockHeight),
  );
  const lane = layout.width / 3;
  for (const side of [1, 2]) {
    const sameSide = permanent.filter((r) => {
      const middle = r.segment
        ? (r.segment.start.x + r.segment.end.x) / 2
        : (r.from.x + r.to.x) / 2 + (r.bypass?.offset ?? 0);
      return (middle >= layout.width / 2 ? 2 : 1) === side;
    });
    const busy = parallel(layout, sameSide);
    if (!busy.length) continue;
    const ordered = sameSide.sort(byHeight);
    let cursor = 0;
    for (let i = 0; i < busy.length; ) {
      const begin = i;
      let end = busy[i++].last;
      while (i < busy.length && busy[i].first <= end - OVERLAP_ROWS * layout.rowStep)
        end = Math.max(end, busy[i++].last);
      const group = busy.slice(begin, i);
      const axis = side * lane;
      // A side road that already crosses the trunk can use its junction
      // instead of tracing a second parallel staircase out of the same gate.
      const nearby = new Set(group);
      while (cursor < ordered.length && ordered[cursor].first <= end) {
        const r = ordered[cursor++];
        if (r.first < group[0].first || r.last > end || nearby.has(r)) continue;
        const a = (r.segment?.start.x ?? r.from.x) - axis;
        const b = (r.segment?.end.x ?? r.to.x) - axis;
        if (
          (a * b < 0 && (r.segment || r.last - r.first >= 4 * layout.rowStep)) ||
          (r.segment && Math.max(Math.abs(a), Math.abs(b)) < lane * 0.38)
        )
          nearby.add(r);
      }
      bundle([...nearby], axis, passages, pieces);
    }
  }

  function expand(paths: Set<Road>) {
    if (!passages.size) return paths;
    const result = new Set<Road>();
    for (const road of paths) {
      const p = passages.get(road);
      if (!p) {
        result.add(road);
        continue;
      }
      result.add(p.a.access);
      result.add(p.b.access);
      const end = Math.max(p.a.index, p.b.index);
      for (let j = Math.min(p.a.index, p.b.index); j < end; j++) result.add(p.trunk[j]);
    }
    return result;
  }
  return {
    visible: passages.size ? roads.filter((r) => !passages.has(r)).concat(pieces) : roads,
    expand,
  };
}

function bundle(group: Road[], axis: number, passages: Map<Road, Passage>, pieces: Road[]) {
  const stops = new Map<number, Stop>();
  const trunk: Road[] = [];
  function entrance(node: PositionedNode, other: PositionedNode, gate?: Point) {
    const known = stops.get(node.row);
    if (known) return known;
    const start = gate ?? { x: node.x, y: node.y + 10 };
    const dx = Math.abs(start.x - axis);
    const y = start.y + Math.sign(other.row - node.row) * Math.min(36, dx * 0.52);
    const at: Waypoint = { x: axis + Math.sin(y / 110) * 11, y, junction: true };
    const access: Access = {
      from: node,
      to: node,
      first: Math.min(start.y, at.y),
      last: Math.max(start.y, at.y),
      d: "",
      kind: "section",
      role: "access",
      segment: { start, end: at, spur: !gate },
      members: new Set(),
    };
    const stop: Stop = { node, at, index: 0, access };
    stops.set(node.row, stop);
    pieces.push(access);
    return stop;
  }
  for (const road of group) {
    const a = entrance(road.from, road.to, road.segment?.start);
    const b = entrance(road.to, road.from, road.segment?.end);
    passages.set(road, { a, b, trunk });
  }
  // One stable meeting point per fork. Store an interval, rather than a
  // copy of every shared section, even when a link spans hundreds of rows.
  const ordered = [...stops.values()].sort((a, b) => a.node.row - b.node.row);
  const joints = [ordered[0]];
  for (const b of ordered.slice(1)) {
    const a = joints.at(-1)!;
    if (b.at.y - a.at.y < 30) {
      const access = b.access;
      const start = access.segment.start;
      b.at = a.at;
      access.segment.end = b.at;
      access.first = Math.min(start.y, b.at.y);
      access.last = Math.max(start.y, b.at.y);
    } else joints.push(b);
    b.index = joints.length - 1;
  }
  // Contributor filters follow the original endpoints of each crossing,
  // independent of the particular building closest to a fork.
  const changes = joints.map(() => new Map<string, number>());
  const links = new Int32Array(joints.length);
  for (const r of group) {
    const { a, b } = passages.get(r)!;
    if (r.kind === "wikilink") {
      a.access.kind = b.access.kind = "wikilink";
      links[Math.min(a.index, b.index)]++;
      links[Math.max(a.index, b.index)]--;
    }
    const enter = changes[Math.min(a.index, b.index)],
      exit = changes[Math.max(a.index, b.index)];
    for (const m of [...r.from.node.contributors, ...r.to.node.contributors]) {
      a.access.members.add(m);
      b.access.members.add(m);
      enter.set(m, (enter.get(m) ?? 0) + 1);
      exit.set(m, (exit.get(m) ?? 0) - 1);
    }
  }
  const present = new Map<string, number>();
  let linkCount = 0;
  for (let i = 1; i < joints.length; i++) {
    linkCount += links[i - 1];
    for (const [m, delta] of changes[i - 1]) {
      const n = (present.get(m) ?? 0) + delta;
      if (n) present.set(m, n);
      else present.delete(m);
    }
    const a = joints[i - 1],
      b = joints[i];
    const road: Road = {
      from: a.node,
      to: b.node,
      first: a.at.y,
      last: b.at.y,
      d: "",
      kind: linkCount ? "wikilink" : "section",
      role: "trunk",
      segment: { start: a.at, end: b.at, spur: false },
      members: new Set(present.keys()),
    };
    trunk.push(road);
    pieces.push(road);
  }
}
