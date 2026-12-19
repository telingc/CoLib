import { GRAPH_TOP, routeGuide, type GraphLayout } from "../graphLayout";
import type { Road, Waypoint } from "./network";
import type { Point } from "./camera";

// Align the search corridor with the graph. Each station can move sideways
// by up to 42 units. The extra margin covers the gate and the road shoulder.
const STEP = 8;
const LANES = 7;
const PITCH = 6;
export const ROAD_PAD = 60;

export const enum Surface {
  Water,
  Shore,
  Plain,
  Plateau,
  Ridge,
  Face,
  // Only the rasterizer sets this bit. Snow never changes route elevation.
  Snow = 8,
}
export type Survey = (x: number, y: number) => Surface;
export interface Trail {
  points: Point[];
  top: number;
  bottom: number;
}

// Keep anchors in the same place regardless of which Wiki linked to which.
// Roads meet at the front of buildings, curving around the lower one's roof.
function approaches(route: Road, resolve: (point: Waypoint) => Point) {
  if (route.segment) {
    const { spur } = route.segment;
    const start = resolve(route.segment.start),
      end = resolve(route.segment.end);
    const span = end.y - start.y;
    if (route.role === "access" && Math.abs(end.x - start.x) > 26) {
      // Leave the door nearly level and meet the main path on a diagonal.
      const dx = end.x - start.x;
      return [
        start,
        { x: start.x + dx * 0.28, y: start.y + span * 0.08 },
        { x: start.x + dx * 0.68, y: start.y + span * 0.48 },
        end,
      ];
    }
    if (spur || span < 58 || Math.abs(start.x - end.x) > 48) return [start, end];
    // A low-amplitude bend along a lane keeps the path off the roof line.
    // Keep the same endpoints when the trail is split across two bands.
    const sign = route.from.col === 2 ? -1 : 1;
    if (span > 280) {
      // A trunk can run for dozens of rows. Sketch soft bends in world
      // space before dividing it into bands and surveying the terrain.
      const bends = Math.min(12, Math.ceil(span / 160));
      const points = [start];
      for (let i = 1; i < bends * 6; i++) {
        const t = i / (bends * 6);
        points.push({
          x:
            start.x +
            (end.x - start.x) * t +
            sign * (7 * Math.sin(t * Math.PI) + 9 * Math.sin(t * bends * Math.PI)),
          y: start.y + span * t,
        });
      }
      return [...points, end];
    }
    const reach = sign * Math.min(15, span * 0.1);
    return [
      start,
      { x: start.x + reach, y: start.y + span * 0.34 },
      { x: end.x + reach * 0.65, y: end.y - span * 0.32 },
      end,
    ];
  }
  const guide = routeGuide(route);
  const lower = guide.at(-1)!;
  const door = route.to;
  const side = Math.sign(guide[0].x - lower.x || route.bypass?.offset || (door.col === 0 ? -1 : 1));
  const reach = door.isHub ? 28 : 19;
  const points = guide.filter(
    (p, i) => i === 0 || Math.hypot(p.x - lower.x, p.y - lower.y) > reach + 12,
  );
  for (const p of points) p.y += 10;
  if (Math.abs(points.at(-1)!.x - lower.x) < reach) {
    points.push({ x: lower.x + reach * side, y: lower.y - 11 });
  }
  points.push({ x: lower.x + reach * side, y: lower.y + 11 });
  return points;
}

function sliceGuide(guide: Point[], top: number, bottom: number) {
  const result: Point[] = [];
  for (let i = 1; i < guide.length; i++) {
    const a = guide[i - 1],
      b = guide[i];
    if (b.y <= top || a.y >= bottom) continue;
    const at = (y: number) => ({ x: a.x + ((b.x - a.x) * (y - a.y)) / (b.y - a.y), y });
    if (!result.length) result.push(a.y < top ? at(top) : a);
    result.push(b.y > bottom ? at(bottom) : b);
  }
  return result;
}

const distance = (a: Point, b: Point) => Math.hypot(b.y - a.y, b.x - a.x);

// Dynamic programming on a narrow strip around the original centreline.
// A small bend costs less than following a cliff, fording a bay or crossing
// a third building. Only a short flight of steps is needed at a forced pass.
function plan(layout: GraphLayout, route: Road, guide: Point[], survey: Survey) {
  const start = guide[0],
    end = guide.at(-1)!;
  const length = [0];
  for (let i = 1; i < guide.length; i++) {
    length.push(length[i - 1] + distance(guide[i - 1], guide[i]));
  }
  const total = length.at(-1)!;
  if (!total) return [start, end];
  const count = Math.max(1, Math.ceil(total / STEP));
  const nx = (start.y - end.y) / distance(start, end);
  const ny = (end.x - start.x) / distance(start, end);
  const stride = LANES * 2 + 1;
  const parents = new Uint8Array((count + 1) * stride);
  const levels = new Uint8Array(parents.length);
  const score = new Float32Array(parents.length).fill(Infinity);
  const line: Point[] = [start];
  score[LANES] = 0;
  levels[LANES] = survey(start.x, start.y);
  for (let i = 1, j = 1; i <= count; i++) {
    const s = (i * total) / count;
    while (j < guide.length - 1 && length[j] < s) j++;
    const a = guide[j - 1],
      b = guide[j];
    const u = (s - length[j - 1]) / (length[j] - length[j - 1] || 1);
    const point = { x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u };
    line.push(point);
    const span = Math.min(LANES, i, count - i);
    for (let lane = LANES - span; lane <= LANES + span; lane++) {
      const d = (lane - LANES) * PITCH;
      const x = point.x + nx * d,
        y = point.y + ny * d;
      const k = i * stride + lane;
      const level = survey(x, y);
      levels[k] = level;
      let cost = d * d * 0.0017;
      if (level !== Surface.Face && level !== Surface.Water) {
        const left = survey(x - nx * 3, y - ny * 3);
        const right = survey(x + nx * 3, y + ny * 3);
        if (left === Surface.Face || right === Surface.Face) cost += 4;
        else if (left !== right && Math.max(left, right) >= Surface.Plateau) cost += 2;
      }
      if (level === Surface.Face) cost += 12;
      else if (level === Surface.Water) cost += 8;
      else if (level === Surface.Shore) cost += 1.6;
      else if (level === Surface.Ridge) cost += 1;
      const house = layout.rows[Math.round((y - GRAPH_TOP) / layout.rowStep)];
      if (
        house &&
        (route.segment
          ? !route.segment.spur || house !== route.from
          : house !== route.from && house !== route.to) &&
        Math.abs(house.x - x) < (house.isHub ? 29 : 20) &&
        Math.abs(house.y - y) < 21
      ) {
        cost += 80;
      }
      for (let q = Math.max(0, lane - 1); q <= Math.min(stride - 1, lane + 1); q++) {
        const prev = (i - 1) * stride + q;
        const other = levels[prev];
        const climb =
          level === other
            ? 0
            : Math.min(level, other) === Surface.Water
              ? 8
              : Math.max(level, other) > Surface.Plain
                ? 4
                : 0;
        const candidate = score[prev] + cost + climb + (q === lane ? 0 : 1.6);
        if (candidate < score[k]) {
          score[k] = candidate;
          parents[k] = q;
        }
      }
    }
  }
  let lane = LANES;
  for (let i = count; i > 0; i--) {
    const d = (lane - LANES) * PITCH;
    line[i].x += nx * d;
    line[i].y += ny * d;
    lane = parents[i * stride + lane];
  }
  // Ease the discrete bends into the verge. Keep both ends pinned so that
  // a different viewport or a cache eviction cannot move the junctions.
  const points = line.map((p, i) => {
    if (!i) return start;
    if (i === count) return end;
    const a = line[i - 1],
      b = line[i + 1];
    return { x: (a.x + 2 * p.x + b.x) / 4, y: (a.y + 2 * p.y + b.y) / 4 };
  });
  for (let i = 1; i < count; i++) {
    if (survey(points[i].x, points[i].y) !== Surface.Water) continue;
    const first = i - 1;
    while (i < count && survey(points[i].x, points[i].y) === Surface.Water) i++;
    // A timber span runs straight between its two banks.
    const a = points[first],
      b = points[i];
    for (let k = first + 1; k < i; k++) {
      const t = (k - first) / (i - first);
      points[k] = { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t };
    }
  }
  return points;
}

export function createTrails(layout: GraphLayout, survey: Survey) {
  // Set each fork on a level patch once, before any of the incident paths
  // are drawn. Use the immutable terrain survey, independent of pan order.
  const forks = new WeakMap<Waypoint, Point>();
  function junction(p: Waypoint): Point {
    if (!p.junction) return p;
    const cached = forks.get(p);
    if (cached) return cached;
    let best: Point = p,
      cost = Infinity;
    for (const dx of [0, -7, 7, -14, 14]) {
      for (const dy of [0, -6, 6, -12, 12]) {
        const x = p.x + dx,
          y = p.y + dy;
        const level = survey(x, y);
        let score = dx * dx + dy * dy;
        if (score >= cost) continue;
        if (level === Surface.Face || level === Surface.Water) score += 2000;
        for (const sign of [-1, 1]) {
          if (survey(x + sign * 8, y) !== level) score += 360;
          if (survey(x, y + sign * 8) !== level) score += 360;
        }
        if (score < cost) {
          best = dx || dy ? { x, y } : p;
          cost = score;
        }
      }
      if (cost === 0) break;
    }
    forks.set(p, best);
    return best;
  }
  const cache = new Map<string, Trail>();
  function trace(route: Road, top: number, bottom: number) {
    if (route.from.y > route.to.y) route = { ...route, from: route.to, to: route.from };
    const count = Math.max(1, Math.ceil((route.last - route.first) / 640));
    const step = (route.last - route.first) / count || 1;
    const trails: Trail[] = [];
    const first = Math.max(0, Math.floor((top - ROAD_PAD - route.first) / step));
    const last = Math.min(count - 1, Math.floor((bottom + ROAD_PAD - route.first) / step));
    let path: Point[] | undefined;
    for (let i = first; i <= last; i++) {
      // A single doorway can feed a corridor on either side of its column.
      const prefix = route.role
        ? route.role + route.segment!.end.x + "/"
        : route.segment
          ? "r"
          : "g";
      const key = prefix + route.from.row + "/" + route.to.row + "/" + i;
      let trail = cache.get(key);
      if (!trail) {
        path ??= approaches(route, junction);
        const low = route.first + i * step,
          high = low + step;
        const guide =
          count === 1
            ? path
            : sliceGuide(path, i ? low : -Infinity, i === count - 1 ? Infinity : high);
        const points = plan(layout, route, guide, survey);
        if (!route.segment && i === count - 1) {
          const door = route.to;
          // Round the last turn into the doorway instead of adding a sharp
          // right angle. Stay within the cleared apron at the foot of the house.
          const end = points.at(-1)!;
          const prev = points.at(-2)!;
          if (points.length > 2 && survey(end.x, end.y) === Surface.Plain) {
            const dx = Math.sign(door.x - end.x) * 6;
            points.pop();
            points.push(
              { x: (prev.x + end.x) / 2, y: (prev.y + end.y) / 2 },
              { x: end.x + (prev.x - end.x) / 8 + dx / 4, y: end.y + (prev.y - end.y) / 8 },
              { x: end.x + dx, y: end.y },
            );
          }
          points.push({ x: door.x, y: door.y + 10 });
        }
        trail = { points, top: low - ROAD_PAD, bottom: high + ROAD_PAD };
      }
      cache.delete(key);
      cache.set(key, trail);
      if (cache.size > 240) cache.delete(cache.keys().next().value!);
      trails.push(trail);
    }
    return trails;
  }
  return Object.assign(trace, { junction });
}
