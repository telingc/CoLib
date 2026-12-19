import type { Road } from "./network";
import type { Point } from "./camera";
import type { createTerrain } from "./terrain";
import { Surface, type Survey, type Trail } from "./trails";

interface Mark extends Point {
  // Unit normal to the road.
  nx: number;
  ny: number;
  index: number;
  wet: boolean;
  steep: boolean;
  finish: Surface;
}

function ticks(guide: Point[], spacing: number, surface: Survey) {
  const result: Mark[] = [];
  let distance = 0;
  let previous: Surface | undefined;
  for (let i = 1; i < guide.length; i++) {
    const a = guide[i - 1],
      b = guide[i];
    const dx = b.x - a.x,
      dy = b.y - a.y;
    const length = Math.hypot(dx, dy);
    if (!length) continue;
    const nx = -dy / length,
      ny = dx / length;
    for (let j = Math.ceil(distance / spacing); j * spacing < distance + length; j++) {
      const u = (j * spacing - distance) / length;
      const x = a.x + dx * u,
        y = a.y + dy * u;
      // Use the centre and full-width crossings. A single shoulder
      // brushing the shadow of a parallel ledge does not climb it.
      const site = surface(x, y);
      const mid = site & ~Surface.Snow;
      const l = surface(x - nx * 2.6, y - ny * 2.6) & ~Surface.Snow;
      const r = surface(x + nx * 2.6, y + ny * 2.6) & ~Surface.Snow;
      const wet = mid === Surface.Water || (l === Surface.Water && r === Surface.Water);
      const steep =
        mid === Surface.Face ||
        (l === Surface.Face && r === Surface.Face) ||
        (previous !== undefined && mid !== previous && Math.max(mid, previous) >= Surface.Plateau);
      const finish =
        site & Surface.Snow
          ? Surface.Snow
          : mid === Surface.Shore
            ? Surface.Shore
            : mid === Surface.Plateau || mid === Surface.Ridge
              ? Surface.Plateau
              : Surface.Plain;
      result.push({ x, y, nx, ny, index: j, wet, steep, finish });
      previous = mid;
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

export function roadProfile(guide: Point[], kind: string, surface: Survey) {
  const marks = ticks(guide, kind === "section" ? 2.75 : 3.25, surface);
  // A road shoulder can touch the surf without needing two piers. Require
  // consecutive wet samples, then add one extra plank on either dry bank.
  const deckAt = (i: number) => marks[i]?.wet && (marks[i - 1]?.wet || marks[i + 1]?.wet);
  const material = marks.map((p, i) => {
    if (deckAt(i) || deckAt(i - 1) || deckAt(i + 1)) return Surface.Water;
    if (p.steep || marks[i - 1]?.steep || marks[i + 1]?.steep) return Surface.Face;
    return Surface.Plain;
  });
  // Suppress isolated speckles along the shore without changing a bridge
  // or flattening even a short, unavoidable flight of steps.
  const finish = marks.map((p, i) => {
    if (material[i] !== Surface.Plain || kind === "gap") return material[i];
    const left = marks[i - 1]?.finish,
      right = marks[i + 1]?.finish;
    return left !== undefined && left === right ? left : p.finish;
  });
  return { marks, material, finish };
}

// Group strokes by material. Repainting a selection doesn't retrace the
// individual stones, treads or planks.
function decorate(guide: Point[], kind: string, surface: Survey, width = 4.35) {
  const halfWidth = width / 2;
  const missing = kind === "gap";
  const section = kind === "section";
  const { marks, material, finish } = roadProfile(guide, kind, surface);
  const regions = new Map<Surface, { road: Path2D; shade: Path2D; light: Path2D }>();
  const stairs = new Path2D(),
    risers = new Path2D(),
    treads = new Path2D(),
    stones = new Path2D();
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
  let hasBridge = false,
    hasStairs = false;
  for (let i = 0; i < marks.length; i++) {
    const p = marks[i],
      prev = marks[i - 1],
      next = marks[i + 1];
    const { x, y, nx, ny, index } = p;
    const n = (Math.imul(index, 15731) ^ Math.imul(index + 31, 9211)) >>> 0;
    const first = material[i] !== material[i - 1];
    const last = material[i] !== material[i + 1];
    if (material[i] === Surface.Face) {
      if (first) stairs.moveTo(x, y);
      else stairs.lineTo(x, y);
      hasStairs = true;
      cross(risers, p, halfWidth + 1, 0.9);
      cross(treads, p, halfWidth + 0.58, -0.48);
      if (first || last || index % 4 === 0) {
        for (const sign of [-1, 1]) {
          const offset = sign * (halfWidth + 1.04);
          stones.rect(half(x + nx * offset) - 0.7, half(y + ny * offset) - 0.8, 1.4, 1.6);
        }
      }
      continue;
    }
    if (missing && material[i] === Surface.Plain) {
      if (index % 2) continue;
      // A sequence of separated, chamfered stepping stones leads to a ruin.
      const side = index % 4 ? 0.52 : -0.52;
      const sx = half(x + side * nx),
        sy = half(y + side * ny);
      const r = 1.7 + (n % 3) * 0.18;
      grit.roundRect(sx - r, sy - 1.6, r * 2, 3.35, 1);
      bright.rect(sx - 1.1, sy - 1.2, 1.65, 0.68);
      if (index % 3 === 1) verge.rect(half(x - nx * 3), half(y - ny * 3), 1.15, 1.05);
      continue;
    }

    if (material[i] === Surface.Plain && finish[i] !== Surface.Plain) {
      const style = finish[i];
      let coat = regions.get(style);
      if (!coat) {
        coat = { road: new Path2D(), shade: new Path2D(), light: new Path2D() };
        regions.set(style, coat);
      }
      const { road, shade, light } = coat;
      if (style !== finish[i - 1])
        road.moveTo(prev ? (prev.x + x) / 2 : x, prev ? (prev.y + y) / 2 : y);
      road.lineTo(x, y);
      if (style !== finish[i + 1] && next) road.lineTo((x + next.x) / 2, (y + next.y) / 2);
      if (style === Surface.Shore) {
        cross(shade, p, halfWidth);
        cross(light, p, halfWidth - 0.25, 0.72);
        if (!(index % 2)) shade.rect(half(x + nx * 2), half(y + ny * 2), 0.82, 0.82);
      } else if (style === Surface.Snow) {
        const side = index % 2 ? 0.85 : -0.85;
        const fx = half(x + nx * side),
          fy = half(y + ny * side);
        shade.rect(fx - 0.55, fy - 0.5, 1.35, 1.35);
        light.rect(fx - 0.55, fy + 0.85, 1.35, 0.55);
        if (index % 3 === 0) light.rect(half(x + nx * 3.2), half(y + ny * 3.2), 1.5, 0.9);
      } else {
        // Staggered paving follows the contour of the high ground.
        const side = index % 2 ? 0.8 : -0.8;
        cross(shade, p, halfWidth);
        shade.moveTo(x + nx * side, y + ny * side);
        shade.lineTo(x + nx * side + ny * 2.85, y + ny * side - nx * 2.85);
        light.rect(half(x - nx * side) - 0.75, half(y - ny * side) + 0.25, 1.65, 0.72);
      }
      continue;
    }
    if (material[i] === Surface.Water) {
      if (first) deck.moveTo(x, y);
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
      const side = index % 2 === 0 ? halfWidth + 0.6 : -halfWidth - 1;
      if (n % 7 !== 0) verge.rect(half(x + nx * side), half(y + ny * side), 1.15, 0.83);
    }
  }
  return {
    width,
    stairs,
    treads,
    risers,
    stones,
    hasStairs,
    regions,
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

type Stroke = (shape: Path2D, color: string, width: number) => void;

interface Ink {
  path: Path2D;
  details: Details;
  kind: string;
}

function paint(
  ctx: CanvasRenderingContext2D,
  layers: { ink: Ink; alpha: number }[],
  active: boolean,
  dark: boolean,
) {
  if (!layers.length) return;
  const stroke: Stroke = (shape, color, width) => {
    ctx.lineWidth = width;
    ctx.strokeStyle = color;
    ctx.stroke(shape);
  };
  ctx.save();
  ctx.lineJoin = ctx.lineCap = "round";
  // Lay all shoulders before filling the tracks. This leaves one continuous
  // dirt surface at a fork and keeps a later road from cutting a stairway.
  for (const {
    ink: {
      path,
      kind,
      details: { width },
    },
    alpha,
  } of layers) {
    ctx.globalAlpha = alpha;
    if (active) stroke(path, dark ? "#7ce3c984" : "#fffac3ad", width + 7);
    if (kind === "gap") continue;
    stroke(path, dark ? "#16283b94" : "#7357295c", width + 2.1);
    stroke(path, dark ? "#80545c" : kind === "section" ? "#b59b6e" : "#ce9854", width + 1.05);
  }
  for (const {
    ink: {
      path,
      kind,
      details: { width },
    },
    alpha,
  } of layers) {
    if (kind === "gap") continue;
    ctx.globalAlpha = alpha;
    const section = kind === "section";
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
      width,
    );
  }
  for (const { ink, alpha } of layers) {
    ctx.globalAlpha = alpha;
    paintDetails(ctx, stroke, ink.kind, active, dark, ink.details);
  }
  ctx.restore();
}

function paintDetails(
  ctx: CanvasRenderingContext2D,
  stroke: Stroke,
  kind: string,
  active: boolean,
  dark: boolean,
  d: Details,
) {
  const fill = (shape: Path2D, color: string) => {
    ctx.fillStyle = color;
    ctx.fill(shape);
  };
  const section = kind === "section";
  if (kind === "gap") {
    ctx.translate(0, 0.9);
    stroke(d.grit, dark ? "#14273c" : "#694834a6", 1.85);
    ctx.translate(0, -0.9);
    stroke(d.grit, dark ? "#493b49" : "#967348", 1.08);
    fill(d.grit, active ? "#fff6ab" : dark ? "#efbd92" : "#ffe2a1");
    fill(d.bright, dark ? "#fff1bf" : "#fff6d7");
    fill(d.verge, dark ? "#e2ae8785" : "#f3c87a");
  } else {
    fill(d.verge, dark ? "#426052" : "#92b854");
    if (section) stroke(d.grit, dark ? "#7b6068" : "#bc9967", 0.55);
    else fill(d.grit, dark ? "#966659" : "#dba258");
    fill(d.bright, dark ? "#e2a577" : "#ffe2a5");
  }
  const width = d.width;
  for (const [style, coat] of d.regions) {
    if (style === Surface.Shore) {
      stroke(coat.road, dark ? "#6e4f50" : "#a57b52", width + 1.9);
      stroke(coat.road, active ? "#ffe5ac" : dark ? "#b28a74" : "#e5b87c", width + 0.7);
      stroke(coat.shade, dark ? "#6e4e51" : "#a87c4d", 0.72);
      stroke(coat.light, dark ? "#dfb297" : "#ffe3ae", 0.59);
    } else if (style === Surface.Snow) {
      stroke(coat.road, dark ? "#455a78" : "#9dabb0", width + 2.1);
      stroke(coat.road, active ? "#fff3b6" : dark ? "#8098ad" : "#cddde0", width + 0.7);
      fill(coat.shade, dark ? "#526380" : "#8da0af");
      fill(coat.light, dark ? "#cbdeee" : "#fffefa");
    } else {
      stroke(coat.road, dark ? "#464557" : "#8f765e", width + 1.7);
      stroke(coat.road, active ? "#ffe6a3" : dark ? "#958389" : "#d8bc8b", width + 0.58);
      stroke(coat.shade, dark ? "#655661" : "#aa8a68", 0.68);
      fill(coat.light, dark ? "#c2a59b" : "#fae3bb");
    }
  }
  if (d.hasStairs) {
    // Cut stone follows the slope, with a dark riser and sunlit nosing.
    stroke(d.stairs, dark ? "#192336" : "#625346", width + 3.4);
    stroke(d.stairs, dark ? "#596071" : "#a09279", width + 2.12);
    stroke(d.stairs, active ? "#f8dc9b" : dark ? "#9293a3" : "#d4cbb2", width + 0.52);
    stroke(d.risers, dark ? "#424251" : "#8a7761", 1.26);
    stroke(d.treads, dark ? "#cec8c9" : "#fff3ce", 0.8);
    stroke(d.stones, dark ? "#353544" : "#7a6a53", 0.95);
    fill(d.stones, dark ? "#c3aa95" : "#f6dca6");
  }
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

export function roadPainter(dark: boolean, terrain: ReturnType<typeof createTerrain>) {
  const cache = new Map<Trail, Ink & { trace?: string; top: number; bottom: number }>();
  return (
    ctx: CanvasRenderingContext2D,
    roads: { route: Road; alpha: number }[],
    active: boolean,
    trace?: string[],
  ) => {
    const [lo, hi] = terrain.extent();
    const layers: { ink: Ink; alpha: number }[] = [];
    for (const { route, alpha } of roads) {
      for (const trail of terrain.trails(route, lo, hi)) {
        const top = Math.max(lo, trail.top),
          bottom = Math.min(hi, trail.bottom);
        let record = cache.get(trail);
        if (!record || record.kind !== route.kind || record.top > top || record.bottom < bottom) {
          const path = new Path2D();
          const points = trail.points;
          path.moveTo(points[0].x, points[0].y);
          for (let i = 1; i < points.length; i++) path.lineTo(points[i].x, points[i].y);
          const width =
            route.role === "trunk"
              ? 5.2
              : route.segment?.spur || route.role === "access"
                ? 3.35
                : 4.35;
          const details = decorate(points, route.kind, terrain.surface, width);
          record = { path, details, kind: route.kind, top, bottom };
          cache.set(trail, record);
          if (cache.size > 180) cache.delete(cache.keys().next().value!);
        }
        layers.push({ ink: record, alpha });
        if (trace) {
          record.trace ??=
            "M" + trail.points.map((p) => Math.round(p.x) + " " + Math.round(p.y)).join("L");
          trace.push(record.trace);
        }
      }
    }
    paint(ctx, layers, active, dark);
  };
}

// A single chamfered apron covers the stroke ends where three or more
// tracks share a gate. Crossings at unrelated positions remain independent.
export function paintJunction(
  ctx: CanvasRenderingContext2D,
  gate: Point,
  survey: Survey,
  dark: boolean,
  active: boolean,
) {
  const tile = survey(gate.x, gate.y);
  if (tile === Surface.Water || tile === Surface.Face) return;
  const cold = !!(tile & Surface.Snow);
  const high = tile === Surface.Plateau || tile === Surface.Ridge;
  const x = Math.round(gate.x),
    y = Math.round(gate.y);
  const base = active
    ? "#ffe59a"
    : cold
      ? dark
        ? "#8298b0"
        : "#cddde0"
      : high
        ? dark
          ? "#958489"
          : "#d8bc8b"
        : dark
          ? "#bf8969"
          : "#efc67d";
  const light = cold ? (dark ? "#c2d9e5" : "#fffefa") : dark ? "#edb88b" : "#ffe5aa";
  const shadow = cold ? (dark ? "#526380" : "#94adba") : dark ? "#815c60" : "#be8c51";
  ctx.fillStyle = base;
  ctx.fillRect(x - 4, y - 2, 9, 5);
  ctx.fillRect(x - 2, y - 4, 5, 9);
  ctx.fillStyle = shadow;
  ctx.fillRect(x - 2, y + 2, 4, 1);
  ctx.fillRect(x + 2, y - 1, 1, 2);
  ctx.fillRect(x - 3, y, 1, 1);
  ctx.fillStyle = light;
  ctx.fillRect(x - 1, y - 2, 3, 1);
  ctx.fillRect(x - 2, y - 1, 1, 1);
  ctx.fillRect(x + 3, y + 3, 1, 1);
}

export function paintRoadLegend(ctx: CanvasRenderingContext2D, kind: string, dark: boolean) {
  const guide = [
    { x: 3, y: 0 },
    { x: 57, y: 0 },
  ];
  const path = new Path2D();
  path.moveTo(3, 0);
  path.lineTo(57, 0);
  const details = decorate(guide, kind, (x) =>
    kind === "wikilink" && x > 12 && x < 48 ? Surface.Water : Surface.Plain,
  );
  paint(ctx, [{ ink: { path, kind, details }, alpha: ctx.globalAlpha }], false, dark);
}
