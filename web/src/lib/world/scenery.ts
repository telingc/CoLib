import type { PositionedNode } from "../graphLayout";
import { seed, type Art } from "./art";
import { Surface, type Survey } from "./trails";

type Context = CanvasRenderingContext2D;
type Noise = (x: number, y: number) => number;
type Options = {
  points: PositionedNode[];
  top: number;
  bottom: number;
  width: number;
  dark: boolean;
  art: Art;
  survey: Survey;
  relief: Noise;
  elevation: Noise;
  climate: Noise;
  clear: (x: number, y: number, rx: number, ry: number) => boolean;
  random: Noise;
};

const twilightColors = new Map<string, string>();
function twilight(hex: string) {
  const cached = twilightColors.get(hex);
  if (cached) return cached;
  const value = Number.parseInt(hex.slice(1), 16);
  const color = `rgb(${Math.floor((value >> 16) * 0.61 + 5)} ${Math.floor(((value >> 8) & 255) * 0.68 + 5)} ${Math.floor((value & 255) * 0.77 + 17)})`;
  twilightColors.set(hex, color);
  return color;
}
function brush(ctx: Context, dark: boolean) {
  function rect(color: string, x: number, y: number, w = 1, h = 1) {
    ctx.fillStyle = dark ? twilight(color) : color;
    ctx.fillRect(x, y, w, h);
  }
  // Integer scan lines stay crisp, even at the maximum zoom.
  function oval(color: string, x: number, y: number, rx: number, ry: number) {
    ctx.fillStyle = dark ? twilight(color) : color;
    for (let j = -ry; j <= ry; j++) {
      const d = Math.round(rx * Math.sqrt(1 - (j / (ry + 0.35)) ** 2));
      ctx.fillRect(x - d, y + j, 2 * d + 1, 1);
    }
  }
  return { rect, oval };
}

type Brush = ReturnType<typeof brush>;

type Summit = { x: number; y: number; small: boolean; snowy: boolean };

// Pick the actual foot of a mountain, independently of the nearest building.
// Non-overlapping world-space cells let neighbouring strips reproduce the
// entire silhouette even if its snow cap and base land in different strips.
export function summitSites(options: Omit<Options, "art" | "dark" | "random">): Summit[] {
  const { top, bottom, width, elevation, relief, climate, survey, clear, points } = options;
  const sites: Summit[] = [];
  const lane = width / 3;
  const air = (x: number, y: number) => climate(x, y) + elevation(x, y) * 0.18;
  const first = Math.ceil((top - 36) / 88) * 88 + 8;
  for (let cy = first; cy <= bottom + 56; cy += 88) {
    for (let col = 0; col < 3; col++) {
      if (!points.some((p) => p.col === col && p.node.kind !== "gap" && Math.abs(p.y - cy) <= 88))
        continue;
      const cx = lane * (col + 0.5);
      const reach = lane >= 150 ? 68 : 28;
      let best: Summit | undefined;
      let score = -Infinity;
      for (let y = cy - 20; y <= cy + 20; y += 4) {
        for (let x = cx - reach; x <= cx + reach; x += 4) {
          const cold = air(x, y);
          const snowy = cold >= 0.78;
          // Warm peaks are exposed rock. Keep the lower green hills wooded.
          if (!snowy && (cold < 0.38 || relief(x, y) < 0.91)) continue;
          const level = survey(x, y);
          if (level !== Surface.Plateau && level !== Surface.Ridge) continue;
          for (const small of [false, true]) {
            if (!small && (lane < 150 || !snowy)) continue;
            const radius = small ? 18 : 28;
            const center = y - (small ? 9 : 13);
            const half = small ? 15 : 20;
            if (
              !clear(x, center, radius + 4, half + 4) ||
              points.some(
                (p) =>
                  Math.abs(p.x - x) < radius + (p.isHub ? 28 : 19) &&
                  Math.abs(p.y - center) < half + 21,
              )
            )
              continue;
            // The support must be on one terrace. A summit projecting over
            // the far horizon is fine, its base hanging over a cliff isn't.
            let supported = true;
            for (let dx = -radius; dx <= radius && supported; dx += 4) {
              for (let dy = -4; dy <= 4; dy += 4) {
                if (
                  survey(x + dx, y + dy) !== level ||
                  elevation(x + dx, y + dy) < 0.25 ||
                  (snowy && air(x + dx, y + dy) < 0.61)
                ) {
                  supported = false;
                  break;
                }
              }
            }
            if (!supported) continue;
            const rank = cold + 0.5 * relief(x, y) + 0.2 * elevation(x, y) + (small ? 0 : 0.19);
            if (rank > score) {
              score = rank;
              best = { x, y, small, snowy };
            }
            break;
          }
        }
      }
      if (best) sites.push(best);
    }
  }
  return sites;
}

// Detail is lit from the upper left, just like the atlas. Peaks overlap in
// depth. A few snow channels continue below the main snow line.
function ridge({ rect, oval }: Brush, { x, y, small, snowy }: Summit, random: Noise) {
  function peak(cx: number, base: number, height: number, lean: number) {
    const summit = base - height;
    for (let i = 0; i <= height; i++) {
      const a = i / height;
      const axis = cx + Math.floor(lean * (1 - a) + Math.sin(i / 3) * 1.5);
      const half = i === 0 ? 0 : Math.floor(1 + i * 0.62 + random(cx, i) * 1.7);
      const l = axis - half;
      const r = axis + half;
      const snow = snowy && a < 0.42;
      const shade = a > 0.76;
      const line = summit + i;
      rect("#475665", l - 1, line, half * 2 + 3);
      rect(snow ? "#c2d8de" : shade ? "#50616a" : "#677888", axis, line, half + 1);
      rect(snow ? "#fffcee" : shade ? "#929587" : "#aeaba0", l, line, half + 1);
      if (i > 1) {
        const fold = Math.floor(half * 0.48);
        rect(
          snow ? "#deebed" : shade ? "#6f7c7b" : "#808993",
          l + fold,
          line,
          Math.max(1, fold - 1),
        );
        rect(snow ? "#eef8ff" : "#87929b", r - fold, line, Math.max(1, fold >> 1));
        rect(snow ? "#ffffff" : shade ? "#c0ae86" : "#ead8b2", l, line, 2);
        if (snowy && !snow && a < 0.62) {
          rect("#eaf2ea", l + 2, line, Math.ceil((0.62 - a) * 20));
          rect("#bfd5df", axis, line, a < 0.53 ? 2 : 1);
        }
        if (shade && i % 3 !== 0) rect("#56666c", axis + 1, line, Math.floor(half * 0.52));
      }
    }
    rect(snowy ? "#779099" : "#707664", cx - 6, base + 1, 13);
  }
  oval(snowy ? "#7fa8b2" : "#577d48", x, y, small ? 18 : 26, 5);
  if (small) {
    peak(x - 7, y - 2, 14, -1);
    peak(x + 2, y, snowy ? 23 : 17, 1);
    peak(x + 9, y + 1, 10, 0);
  } else {
    peak(x + 11, y - 4, 19, 1);
    peak(x - 9, y - 2, 23, -1);
    peak(x, y, 32, 2);
    peak(x + 12, y + 2, 14, 0);
  }
  if (snowy) {
    for (const dx of small ? [-9, 2, 10] : [-16, -5, 1, 15]) {
      oval("#c1dce0", x + dx, y + 2, 6, 2);
      oval("#f4fff4", x + dx - 1, y + 1, 5, 1);
    }
  }
  for (const offset of small ? [-13, -8, 5, 12] : [-16, -11, -7, 3, 12, 18]) {
    const h = 4 + Math.floor(random(x + offset, y) * 7);
    const px = x + offset;
    const base = y + 2 + Math.floor(random(y, px) * 3);
    rect("#555942", px, base - h, 1, h + 1);
    for (let i = 0; i < h - 1; i++) {
      const r = Math.floor(i * 0.4);
      rect("#255955", px - r, base - h + i, 2 * r + 1);
      rect("#438657", px - r, base - h + i, r + 1);
      if (i % 3 === 0) rect(snowy ? "#deeff1" : "#87b959", px - r, base - h + i, r + 1);
    }
  }
}

function cropland({ rect, oval }: Brush, x: number, y: number, random: Noise) {
  const left = x - 16;
  const top = y - 10;
  oval("#95b447", x, y, 19, 12);
  rect("#c3cd5c", left - 2, top - 2, 37, 23);
  rect("#9a6740", left, top, 33, 20);
  for (let row = 0; row < 5; row++) {
    const py = top + row * 4;
    rect("#6f4d40", left, py + 3, 33);
    rect("#c18c51", left, py, 33);
    for (let i = 1; i < 33; i += 3) {
      const px = left + i;
      const wheat = i < 19;
      const h = Math.floor(random(px, py) * 2);
      rect(wheat ? "#c17833" : "#406c40", px - 1, py, 3, 3);
      rect(wheat ? "#efac38" : "#72ab38", px - 1, py - 1 - h, 2, 3 + h);
      rect(wheat ? "#fff08f" : "#c9e65f", px, py - 2 - h, 1, 2);
      rect(wheat ? "#ffdf69" : "#a8cb42", px + 1, py - h, 1, 2);
    }
  }
  for (const start of [left - 1, left + 21]) {
    rect("#71442f", start, y + 10, 14, 2);
    rect("#ffe0a2", start, y + 10, 14);
    for (let i = 0; i < 14; i += 6) {
      rect("#70412f", start + i, y + 8, 2, 6);
      rect("#c8894a", start + i, y + 8, 1, 5);
      rect("#ffe6ad", start + i, y + 8, 2);
    }
  }
  for (const [px, py] of [
    [x + 15, y + 4],
    [x + 10, y + 7],
    [x + 17, y + 8],
  ]) {
    oval("#90503a", px, py, 3, 2);
    oval("#ec7c32", px, py - 1, 3, 2);
    rect("#ffcc53", px - 2, py - 2, 2, 2);
    rect("#577544", px, py - 4, 1, 2);
  }
}

function pool({ rect, oval }: Brush, x: number, y: number) {
  for (const [i, bank] of [
    "#b2d862",
    "#648e44",
    "#7b6448",
    "#f5df91",
    "#7ee5cf",
    "#40bebc",
    "#2999ad",
  ].entries()) {
    oval(bank, x, y + Math.floor(i / 3), 17 - i, 11 - i);
    oval(bank, x + 9, y - 4 + Math.floor(i / 3), 11 - i, 8 - i);
  }
  rect("#267b9e", x - 7, y - 1, 13);
  rect("#3aa9af", x - 8, y, 9);
  for (const [dx, dy] of [
    [-7, 4],
    [5, 0],
    [10, -6],
    [-1, -3],
    [-11, 1],
  ]) {
    rect("#dbfff1", x + dx, y + dy, 3);
    rect("#8af8db", x + dx + 2, y + dy - 1, 4);
  }
  for (const [dx, dy] of [
    [-5, -2],
    [-9, -1],
    [5, 6],
    [10, 5],
  ]) {
    oval("#35785b", x + dx, y + dy, 3, 1);
    oval("#a2d555", x + dx - 1, y + dy - 1, 2, 1);
    if (dx % 2 === 0 || dx === -5) {
      rect("#fc8ba2", x + dx - 2, y + dy - 3, 3, 2);
      rect("#fffbc9", x + dx - 1, y + dy - 4, 1, 2);
    }
  }
  for (const [dx, dy] of [
    [-12, 9],
    [9, -9],
    [-14, 7],
    [14, -8],
    [17, 3],
  ]) {
    rect("#569249", x + dx, y + dy - 4, 1, 6);
    rect("#e8ea65", x + dx - 1, y + dy - 3, 1, 4);
    rect("#955733", x + dx, y + dy - 7, 1, 3);
  }
}

function orchard({ rect, oval }: Brush, x: number, y: number, random: Noise) {
  for (const [dx, dy] of [
    [0, -5],
    [10, 0],
    [-11, 3],
    [1, 9],
  ]) {
    const px = x + dx,
      py = y + dy;
    const gold = random(px, py) > 0.55;
    oval("#50773c", px + 2, py, 8, 2);
    rect("#614234", px - 1, py - 9, 3, 10);
    rect("#a16c41", px - 1, py - 8, 1, 8);
    oval("#475938", px, py - 9, 8, 6);
    oval(gold ? "#b56635" : "#557f35", px, py - 11, 8, 7);
    for (const [bx, by] of [
      [-4, -10],
      [3, -11],
      [-1, -15],
    ]) {
      oval(gold ? "#dd8830" : "#87aa36", px + bx, py + by, 5, 4);
      oval(gold ? "#f7b63f" : "#aacb42", px + bx - 1, py + by - 2, 4, 2);
      rect(gold ? "#ffe879" : "#ddef68", px + bx - 3, py + by - 3, 3);
      rect("#ac4127", px + bx, py + by, 2, 3);
      rect("#ff7251", px + bx, py + by, 2, 2);
      rect("#ffed96", px + bx, py + by);
    }
  }
}

function outlet(brush: Brush, x: number, y: number, drop: number, steep: boolean) {
  const { rect, oval } = brush;
  // Both a gentle stream and a short waterfall drain from the same tarn.
  oval("#5f9144", x - 4, y - 19, 11, 9);
  oval("#308a91", x - 4, y - 19, 10, 7);
  oval("#40bad0", x - 4, y - 18, 9, 6);
  rect("#a6f4df", x - 9, y - 21, 5);
  for (const [dx, dy] of [
    [-11, -26],
    [-5, -28],
    [2, -25],
    [8, -22],
    [-12, -16],
  ]) {
    oval("#485c60", x + dx, y + dy, 4, 3);
    oval("#798c8d", x + dx, y + dy - 1, 4, 2);
    rect("#d4d7af", x + dx - 2, y + dy - 3, 4);
  }
  for (let i = 0; i <= 19; i++) {
    const cx = x + Math.round(-3 + 3 * Math.sin(i * 0.2));
    const cy = y - 18 + i;
    const w = i > 14 ? 6 : 5;
    rect("#679343", cx - w - 2, cy, 2 * w + 5);
    rect("#efda88", cx - w - 1, cy, 2 * w + 3);
    rect("#72e3d4", cx - w, cy, 2 * w + 1);
    rect("#36b2c5", cx - w + 2, cy, 2 * w - 2);
    if (i % 4 === 0) rect("#deffeb", cx - 3, cy, 3);
  }
  const px = x - 4;
  if (!steep) {
    for (let i = 0; i <= drop; i++) {
      const bend = Math.round(Math.sin(i / 4) * 3);
      const cx = px + bend;
      const radius = 4 + Math.floor((i * 3) / drop);
      if (i < drop - 2) rect("#e7d17f", cx - radius - 2, y + i, radius * 2 + 4);
      rect(i < drop / 2 ? "#62d3c5" : "#8cddd1", cx - radius, y + i, radius * 2);
      if (i < drop - 1) rect(i < drop / 2 ? "#3fb1bc" : "#63c5c8", cx - 2, y + i, 6);
      if (i % 5 === 2) rect("#d1fae1", cx - radius + 1, y + i, 4);
    }
    return;
  }
  oval("#287f9e", px + 2, y + drop + 1, 12, 4);
  oval("#68d7da", px, y + drop, 11, 3);
  rect("#286e88", px - 7, y, 15, drop);
  rect("#67d3ea", px - 6, y, 12, drop);
  for (const i of [-5, -4, -1, 2, 5]) {
    rect(i % 2 === 0 ? "#cffbf3" : "#379aca", px + i, y, 1, drop);
    rect("#e3ffef", px + i, y + 5 + i, 1, 4);
  }
  rect("#eaffee", px - 6, y, 12, 2);
  for (const i of [-8, -4, 0, 4, 7]) {
    oval("#93efe7", px + i, y + drop, 4, 2);
    oval("#ebfff0", px + i, y + drop - 1, 3, 1 + Math.abs(i % 3));
    rect("#effffa", px + i * 2, y + drop + 2, 2);
    rect("#effffa", px + i, y + drop - 5 - Math.abs(i % 3));
  }
}

const headings = ["w", "se", "sw", "e", "ne", "nw"] as const;

// Leave a short, broken wake behind the stern. All six ship frames are
// drawn at native resolution on the same pixel grid as the coast.
function ship(ctx: Context, pen: Brush, options: Options, x: number, y: number) {
  const dir = headings[Math.floor(options.random(x + 517, y) * headings.length)];
  const sprite = options.art["ship-" + dir];
  if (!sprite) return;
  const dx = dir.endsWith("e") ? -1 : 1;
  const dy = dir.startsWith("n") ? 1 : dir.startsWith("s") ? -1 : 0;
  pen.oval("#216f94", x, y, 7, 2);
  pen.rect("#85d7df", x - 7, y + 1, 14);
  for (let i = 5; i < 18; i++) {
    const cy = y + Math.round(dy * i * 0.46);
    if (options.random(x + i, y) * 22 < i) continue;
    pen.rect(i < 9 ? "#e6ffff" : "#91d6df", x + i * dx, cy + 1 + (i >> 3), 2);
    pen.rect("#77c6d5", x + i * dx, cy - 1 - (i >> 3), 2);
  }
  ctx.globalAlpha = options.dark ? 0.76 : 1;
  sprite.draw(ctx, x - 8, y - 13, 16, 16);
  ctx.globalAlpha = 1;
}

export function paintScenery(ctx: Context, options: Options) {
  const { points, top, bottom, width, dark, elevation, clear, random } = options;
  const pen = brush(ctx, dark);
  const zones: { x: number; y: number; w: number; h: number }[] = [];
  const reserve = (x: number, y: number, w: number, h: number) => zones.push({ x, y, w, h });
  const overlap = (x: number, y: number, w: number, h: number) =>
    zones.some((p) => Math.abs(p.x - x) < p.w + w && Math.abs(p.y - y) < p.h + h);
  // A fixed margin on both sides of a band makes its neighbours reach the
  // same decision for features crossing a seam, in either rendering order.
  const onLand = (x: number, y: number, w: number, h: number) =>
    elevation(x, y) > 0.28 &&
    elevation(x - w, y) > 0.19 &&
    elevation(x + w, y) > 0.19 &&
    elevation(x, y - h) > 0.2 &&
    elevation(x, y + h) > 0.19;
  const vacant = (x: number, y: number, rx: number, ry: number) =>
    clear(x, y, rx + 6, ry + 5) &&
    !points.some(
      (p) => Math.abs(p.x - x) < rx + (p.isHub ? 27 : 16) && Math.abs(p.y - y) < ry + 20,
    );
  ctx.save();
  for (const site of summitSites(options)) {
    ridge(pen, site, random);
    reserve(site.x, site.y - (site.small ? 9 : 13), site.small ? 19 : 28, site.small ? 15 : 20);
  }

  // Water reaches a beach along a shallow channel, or drops over an
  // exposed headland. Check the mouth, not just the centre of the stream.
  for (let x = 48; x < width - 8; x += 200) {
    for (let y = top - 26; y <= bottom + 40; y += 2) {
      if (elevation(x, y) < 0.165 || elevation(x, y + 2) >= 0.165 || elevation(x, y + 18) > 0.01)
        continue;
      const steep = options.relief(x, y) >= 0.64;
      if (options.climate(x, y) > 0.78 || (!steep && random(x, Math.floor(y / 220)) < 0.4))
        continue;
      if (
        !onLand(x - 5, y - 22, 16, 9) ||
        !vacant(x - 4, y - 8, 19, 25) ||
        overlap(x - 4, y - 8, 21, 27)
      )
        continue;
      let drop = 9;
      while (drop < 18 && elevation(x - 4, y + drop) > 0.01) drop++;
      if (elevation(x - 4, y + drop) > 0.03) continue;
      outlet(pen, x, y, drop, steep);
      reserve(x - 4, y - 8, 21, 27);
    }
  }
  const scenes = [orchard, orchard, cropland, pool];
  for (const p of points) {
    if (p.y < top - 32 || p.y > bottom + 52) continue;
    const hash = seed(p.node.id);
    const index = (hash >>> 3) % scenes.length;
    const beside = points.some((q) => q.col === p.col && Math.abs(q.row - p.row) === 1);
    const side = beside ? (p.col === 2 ? 1 : -1) : hash % 2 ? 1 : -1;
    const large = width >= 500;
    if (p.node.kind === "gap") continue;
    if (beside && p.laneIndex % 2 && scenes[index] !== orchard) continue;
    const y = p.y + ((hash >>> 6) % 12) - 5;
    for (const dx of beside ? [side] : [side, -side]) {
      const x = p.x + dx * (large ? 55 : 40);
      if (
        !onLand(x, y, 17, 11) ||
        !vacant(x, y, 17, 14) ||
        overlap(x, y, 20, 17) ||
        options.climate(x, y) + elevation(x, y) * 0.18 > 0.68 ||
        options.relief(x, y) > 0.81
      )
        continue;
      scenes[index](pen, x, y, random);
      reserve(x, y, 19, 16);
      break;
    }
  }
  // A full tile and its wake must clear the shallows and every road.
  if (options.art["ship-w"]) {
    const spacing = 186;
    const first = 126;
    const spread = 47;
    const start = Math.ceil((top - 10 - first - spread) / spacing);
    for (let row = start; row * spacing + first <= bottom + 14; row++) {
      for (let col = -1; col * 210 < width; col++) {
        const x = col * 210 + 40 + Math.floor(100 * random(row, col + 5));
        const y = row * spacing + first + Math.floor(spread * random(row + 112, col));
        if (
          x < -52 ||
          x > width + 52 ||
          y < top - 10 ||
          y > bottom + 14 ||
          elevation(x, y) > -0.27 ||
          elevation(x - 14, y) > -0.19 ||
          elevation(x + 14, y) > -0.19 ||
          elevation(x, y - 12) > -0.18 ||
          elevation(x, y + 9) > -0.18 ||
          !clear(x, y - 4, 18, 12)
        )
          continue;
        ship(ctx, pen, options, x, y);
        reserve(x, y - 5, 15, 9);
      }
    }
  }
  ctx.restore();
  return (x: number, y: number) => overlap(x, y - 5, 5, 10);
}
