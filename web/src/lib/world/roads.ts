import { routeGuide, type GraphRoute } from "../graphLayout";
import type { Point } from "./camera";

type HeightAt = (x: number, y: number) => number;

interface Mark extends Point {
  x: number;
  y: number;
  // Unit normal to the road.
  nx: number;
  ny: number;
  index: number;
  wet: boolean;
}

function ticks(guide: Point[], spacing: number, top: number, bottom: number, elevation: HeightAt) {
  let distance = 0;
  const result: Mark[] = [];
  for (let i = 1; i < guide.length; i++) {
    const prev = guide[i - 1],
      next = guide[i];
    const dx = next.x - prev.x,
      dy = next.y - prev.y;
    const length = Math.hypot(dx, dy);
    if (!length) continue;
    // Clip by arc length before placing details. A selected link can span
    // thousands of rows but should only draw the part near this viewport.
    const a = (top - prev.y) / dy,
      b = (bottom - prev.y) / dy;
    const start = dy ? Math.max(0, Math.min(a, b)) : 0;
    const end = dy ? Math.min(1, Math.max(a, b)) : 1;
    const first = Math.ceil((distance + length * start) / spacing);
    const last = Math.ceil((distance + length * end) / spacing);
    for (let j = first; j < last; j++) {
      const u = (j * spacing - distance) / length;
      const x = prev.x + dx * u,
        y = prev.y + dy * u;
      result.push({
        x,
        y,
        nx: -dy / length,
        ny: dx / length,
        index: j,
        wet: elevation(x, y) < 0.18,
      });
    }
    distance += length;
  }
  return result;
}

const half = (n: number) => Math.round(n * 2) / 2;
function cross(path: Path2D, p: Mark, w: number, offset = 0) {
  const x = p.x + p.ny * offset,
    y = p.y - p.nx * offset;
  path.moveTo(x - p.nx * w, y - p.ny * w);
  path.lineTo(x + p.nx * w, y + p.ny * w);
}

// Group strokes by material, not by plank. This also keeps animated camera
// shifts and hover changes independent of the number of pebbles on the trail.
function decorate(guide: Point[], kind: string, top: number, bottom: number, elevation: HeightAt) {
  const missing = kind === "gap";
  const section = kind === "section";
  const marks = ticks(guide, missing ? 7 : section ? 2.75 : 3.5, top, bottom, elevation);
  const deck = new Path2D(),
    joints = new Path2D(),
    edges = new Path2D(),
    nails = new Path2D();
  const caps = new Path2D(),
    piles = new Path2D(),
    glints = new Path2D();
  const grit = new Path2D(),
    bright = new Path2D(),
    verge = new Path2D();
  let hasBridge = false;
  for (let i = 0; i < marks.length; i++) {
    const p = marks[i],
      prev = marks[i - 1],
      next = marks[i + 1];
    const { x, y, nx, ny, index } = p;
    const n = (Math.imul(index, 15731) ^ Math.imul(index + 31, 9211)) >>> 0;
    if (missing) {
      // A sequence of separated, chamfered stepping stones leads to a ruin.
      const side = index % 2 ? 0.52 : -0.52;
      const sx = half(x + side * nx),
        sy = half(y + side * ny);
      const r = 1.7 + (n % 3) * 0.18;
      grit.roundRect(sx - r, sy - 1.6, r * 2, 3.35, 1);
      bright.rect(sx - 1.1, sy - 1.2, 1.65, 0.68);
      if (index % 3 === 1) verge.rect(half(x - nx * 3), half(y - ny * 3), 1.15, 1.05);
      continue;
    }

    if (p.wet || prev?.wet || next?.wet) {
      const first = !prev || (!prev.wet && !p.wet && !!next?.wet);
      const last = !next || (!next.wet && !p.wet && !!prev?.wet);
      if (first || !hasBridge) deck.moveTo(x, y);
      else deck.lineTo(x, y);
      hasBridge = true;
      cross(joints, p, 3.5);
      cross(edges, p, 3.2, 0.66);
      for (const sign of [-1, 1]) {
        const boltX = half(x + sign * nx * 2.68),
          boltY = half(y + sign * ny * 2.68);
        nails.rect(boltX - 0.25, boltY - 0.25, 0.62, 0.62);
        if (
          first ||
          last ||
          (index % 5 === 0 && prev?.wet && next?.wet && marks[i + 2]?.wet && marks[i - 2]?.wet)
        ) {
          const px = half(x + sign * nx * 4.05),
            py = half(y + sign * ny * 4.05);
          piles.rect(px - 1.05, py - 1.85, 2.1, 3.95);
          caps.rect(px - 0.95, py - 2.03, 1.9, 1.6);
          glints.rect(px - 0.6, py - 1.9, 1.1, 0.52);
        }
      }
    } else {
      const lateral = (((n >>> 3) % 17) - 8) * 0.21;
      const px = half(x + nx * lateral),
        py = half(y + ny * lateral);
      if (section) {
        cross(grit, p, 2);
        bright.rect(px, py - 0.35, 1.05, 0.6);
      } else {
        grit.rect(px, py, (n >>> 5) % 3 === 0 ? 1.6 : 0.86, 0.76);
        if (index % 3 !== 0) bright.rect(half(x - nx * lateral), half(y - ny * lateral), 1.2, 0.68);
      }
      const side = index % 2 === 0 ? 3.05 : -3.55;
      if (n % 7 !== 0) verge.rect(half(x + nx * side), half(y + ny * side), 1.15, 0.83);
    }
  }
  return {
    top,
    bottom,
    deck,
    joints,
    edges,
    nails,
    grit,
    bright,
    verge,
    caps,
    piles,
    glints,
    hasBridge,
  };
}

type Details = ReturnType<typeof decorate>;

function paint(
  ctx: CanvasRenderingContext2D,
  path: Path2D,
  kind: string,
  active: boolean,
  dark: boolean,
  d: Details,
) {
  const stroke = (shape: Path2D, color: string, width: number) => {
    ctx.lineWidth = width;
    ctx.strokeStyle = color;
    ctx.stroke(shape);
  };
  const fill = (shape: Path2D, color: string) => {
    ctx.fillStyle = color;
    ctx.fill(shape);
  };
  const section = kind === "section";
  ctx.save();
  ctx.lineJoin = "round";
  if (active) stroke(path, dark ? "#7ce3c984" : "#fffac3ad", 12);
  if (kind === "gap") {
    ctx.translate(0, 0.9);
    stroke(d.grit, dark ? "#14273c" : "#694834a6", 1.85);
    ctx.translate(0, -0.9);
    stroke(d.grit, dark ? "#493b49" : "#967348", 1.08);
    fill(d.grit, active ? "#fff6ab" : dark ? "#efbd92" : "#ffe2a1");
    fill(d.bright, dark ? "#fff1bf" : "#fff6d7");
    fill(d.verge, dark ? "#e2ae8785" : "#f3c87a");
  } else {
    // A broken grassy shoulder, ochre earth and a lighter, trampled centre.
    stroke(path, dark ? "#16283b94" : "#7357295c", 7.25);
    stroke(path, dark ? "#80545c" : section ? "#b59b6e" : "#ce9854", 6.05);
    stroke(
      path,
      active
        ? "#ffe093"
        : dark
          ? section
            ? "#a38284"
            : "#bd8566"
          : section
            ? "#e9d3a3"
            : "#f2c67d",
      4.92,
    );
    fill(d.verge, dark ? "#426052" : "#92b854");
    if (section) stroke(d.grit, dark ? "#7b6068" : "#bc9967", 0.55);
    else fill(d.grit, dark ? "#966659" : "#dba258");
    fill(d.bright, dark ? "#e2a577" : "#ffe2a5");
    if (d.hasBridge) {
      // Timber crossings begin and end on dry ground. Shadow and piles stay
      // vertical in world space while each plank is normal to the shared curve.
      ctx.translate(0, 2.7);
      stroke(d.deck, dark ? "#07172b9c" : "#16465669", 9.15);
      ctx.translate(0, -1.55);
      stroke(d.deck, dark ? "#231c32" : "#67412f", 8.65);
      ctx.translate(0, -1.15);
      stroke(d.deck, dark ? "#332437" : "#805036", 8.35);
      stroke(d.deck, dark ? "#96635a" : "#cca069", 7.14);
      stroke(d.deck, active ? "#ffd78a" : dark ? "#bb8070" : "#ebbe80", 5.65);
      stroke(d.joints, dark ? "#5f4049" : "#99623d", 0.73);
      stroke(d.edges, dark ? "#e39c79" : "#ffda92", 0.54);
      fill(d.nails, dark ? "#453445" : "#8a5835");
      stroke(d.piles, dark ? "#201b2c" : "#5b392e", 1.35);
      fill(d.piles, dark ? "#764b56" : "#985c38");
      stroke(d.caps, dark ? "#453244" : "#623e2c", 1);
      fill(d.caps, dark ? "#ffba68" : "#f2bf75");
      fill(d.glints, dark ? "#fff29d" : "#ffefa9");
    }
  }
  ctx.restore();
}

export function roadPainter(
  dark: boolean,
  terrain: {
    elevation: HeightAt;
    extent: () => readonly [number, number];
  },
) {
  // Bounded independently from the size of a long Wiki. Unused geometry is
  // evicted while scrolling and never allocated for off-screen connections.
  const cache = new Map<GraphRoute, { path: Path2D; details: Details }>();
  return (ctx: CanvasRenderingContext2D, route: GraphRoute, active: boolean) => {
    const [lo, hi] = terrain.extent();
    const top = Math.max(lo, route.first);
    const bottom = Math.min(hi, route.last);
    let record = cache.get(route);
    if (!record || record.details.top > top || record.details.bottom < bottom) {
      record = {
        path: record?.path ?? new Path2D(route.d),
        details: decorate(routeGuide(route), route.kind, top, bottom, terrain.elevation),
      };
      cache.set(route, record);
      if (cache.size > 180) cache.delete(cache.keys().next().value!);
    }
    paint(ctx, record.path, route.kind, active, dark, record.details);
  };
}

export function paintRoadLegend(ctx: CanvasRenderingContext2D, kind: string, dark: boolean) {
  const guide = [
    { x: 3, y: 0 },
    { x: 57, y: 0 },
  ];
  const path = new Path2D();
  path.moveTo(3, 0);
  path.lineTo(57, 0);
  paint(
    ctx,
    path,
    kind,
    false,
    dark,
    decorate(guide, kind, -1, 1, (x) => (kind === "wikilink" && x > 12 && x < 48 ? 0 : 1)),
  );
}
