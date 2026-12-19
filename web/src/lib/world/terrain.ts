import { GRAPH_TOP, GRAPH_WIDTH, type GraphLayout } from "../graphLayout";
import { roadNetwork } from "./network";
import { nightFrame, seed, type Art } from "./art";
import { paintScenery } from "./scenery";
import { createTrails, ROAD_PAD, Surface, type Survey } from "./trails";

// In graph coordinates. Keep a handful of horizontal strips, never a bitmap
// as tall as the vault. Adjacent strips sample the same world noise and trees.
const LEFT = -84;
const BAND = 220;
const CELL = 4;
// A summit may be drawn across two strips. Include the entire search
// neighbourhood and its road clearance on both sides of every seam.
const PAD = 104;
const CACHE_SIZE = 8;
const PLATEAU = 0.64;
const RIDGE = 0.81;
const MAX_DROP = 14;

const day = [
  "#3289b3",
  "#3998ba",
  "#45aec5",
  "#62c9c9",
  "#88dcd0",
  "#ccf6d6",
  "#cd9960",
  "#eebd74",
  "#ffdb8b",
  "#ffe69f",
  "#fff2be",
  "#67534b",
  "#876047",
  "#a9764e",
  "#c5905a",
  "#e1b673",
  "#599850",
  "#74b352",
  "#89bf55",
  "#9bcb59",
  "#abd564",
  "#bddf73",
  "#d6e986",
  "#5d9f61",
  "#76b55b",
  "#c7da64",
  "#dfd563",
  // Amber pasture, then the alpine fringe through the snow line.
  "#abb951",
  "#c6bd56",
  "#dcbb55",
  "#efca68",
  "#f5d880",
  "#75b577",
  "#7fc39b",
  "#a5d9b9",
  "#bee4d5",
  "#d5f1e1",
  "#f1f8e6",
  // Wet sand, dunes, salt grass, meadow shade and the summit lip.
  "#e9b878",
  "#f5d98f",
  "#d5d876",
  "#7aad54",
  "#557f50",
  "#d6e897",
];
const night = [
  "#132f56",
  "#193e63",
  "#1c5075",
  "#226981",
  "#358994",
  "#7dd1c4",
  "#584660",
  "#79576a",
  "#9e7774",
  "#b18979",
  "#e7ba91",
  "#2f2b45",
  "#43344e",
  "#5d4360",
  "#806278",
  "#ad827a",
  "#1c4146",
  "#205953",
  "#286a5f",
  "#34745e",
  "#427e61",
  "#518967",
  "#699a6b",
  "#214d50",
  "#265c55",
  "#648b5f",
  "#819360",
  "#727441",
  "#807545",
  "#957749",
  "#ad8954",
  "#bd975a",
  "#266363",
  "#2e7378",
  "#48848c",
  "#5c95a7",
  "#7ba7b8",
  "#a2c3cc",
  "#967072",
  "#b48976",
  "#908e61",
  "#326553",
  "#223e43",
  "#7aaa89",
];

function random(x: number, y: number) {
  let h = Math.imul(x, 374761393) + Math.imul(y, 668265263);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

function noise(x: number, y: number) {
  const i = Math.floor(x),
    j = Math.floor(y);
  const u = x - i,
    v = y - j;
  const a = u * u * (3 - 2 * u),
    b = v * v * (3 - 2 * v);
  return (
    (random(i, j) * (1 - a) + random(i + 1, j) * a) * (1 - b) +
    (random(i, j + 1) * (1 - a) + random(i + 1, j + 1) * a) * b
  );
}

function sample(grid: Float32Array, x: number, y: number, stride: number) {
  // Samples are aligned to integer pixels within a four-pixel grid.
  const i = Math.floor(x / CELL) + Math.floor(y / CELL) * stride;
  const u = (x & (CELL - 1)) / CELL,
    v = (y & (CELL - 1)) / CELL;
  return (
    (grid[i] * (1 - u) + grid[i + 1] * u) * (1 - v) +
    (grid[i + stride] * (1 - u) + grid[i + stride + 1] * u) * v
  );
}

// Only nearby landmarks can influence the coast. A low resolution height
// field is interpolated at individual pixels, with a second field for meadows.
function fields(layout: GraphLayout, top: number) {
  const { rows, rowStep } = layout;
  const width = layout.width - 2 * LEFT;
  const stride = width / CELL + 1;
  const start = Math.max(0, Math.floor((top - PAD - 162 - GRAPH_TOP) / rowStep));
  const end = Math.ceil((top + BAND + PAD + 162 - GRAPH_TOP) / rowStep) + 1;
  const points = rows.slice(start, Math.max(0, end));
  const nRows = (BAND + 2 * PAD) / CELL + 1;
  const height = new Float32Array(stride * nRows);
  const grass = new Float32Array(height.length);
  const climate = new Float32Array(height.length);
  const relief = new Float32Array(height.length);
  // Stamp a bounded ellipse per landmark. Distant hills cannot change
  // this strip, and large areas of ocean require no distance evaluation.
  height.fill(3);
  const widthScale = Math.sqrt(layout.width / GRAPH_WIDTH);
  for (const { x, y, node } of points) {
    const h = seed(node.id);
    const rx = (98 + (h % 21)) * widthScale,
      ry = 73 + ((h >>> 8) % 18);
    const skew = (((h >>> 16) % 13) - 6) * 0.028;
    const firstCol = Math.max(0, Math.floor((x - LEFT - rx * 1.82) / CELL));
    const endCol = Math.min(stride, Math.ceil((x - LEFT + rx * 1.82) / CELL) + 1);
    const firstRow = Math.max(0, Math.floor((y - top + PAD - ry * 1.74) / CELL));
    const endRow = Math.min(nRows, Math.ceil((y - top + PAD + ry * 1.74) / CELL) + 1);
    for (let j = firstRow; j < endRow; j++) {
      const dy = (top - PAD + j * CELL - y) / ry;
      const row = j * stride;
      for (let i = firstCol; i < endCol; i++) {
        const dx = (LEFT + i * CELL - x) / rx + skew * dy;
        // A smooth union makes a saddle or isthmus where two headlands
        // meet instead of a pinched intersection of two circles.
        const d = dx * dx + dy * dy;
        const old = height[row + i];
        const join = Math.max(0.73 - Math.abs(d - old), 0);
        height[row + i] = Math.min(d, old) - 0.34 * join * join;
      }
    }
  }
  let index = 0;
  for (let y = top - PAD; y <= top + BAND + PAD; y += CELL) {
    for (let x = LEFT; x <= LEFT + width; x += CELL) {
      const nearest = height[index];
      if (nearest >= 3) {
        height[index++] = -1;
        continue;
      }
      const broad = noise(x / 58, y / 50);
      const local = noise((x + 130) / 23, (y + 140) / 21);
      const fine = noise(x / 8, y / 9);
      const inland =
        1 -
        Math.sqrt(Math.max(0, nearest)) +
        (broad - 0.5) * 0.46 +
        (local - 0.5) * 0.24 +
        (fine - 0.5) * 0.075;
      height[index] = inland;
      // The shoreline follows the knowledge clusters. Longer ridges sweep
      // across them independently, leaving both low plains and rocky capes.
      const ridge = noise((x + 188) / 137, (y + 103) / 119);
      const altitude =
        ridge * 0.72 +
        Math.min(0.59, inland) * 0.35 +
        (broad - 0.5) * 0.27 +
        (local - 0.5) * 0.15 +
        (fine - 0.5) * 0.04;
      relief[index] = altitude;
      // The climate gradient crosses both land and band boundaries. Vary the
      // snow line with elevation so it follows ridges rather than a straight cut.
      climate[index] =
        Math.sin((x / layout.width - 0.5) * 3.45 + y / 169 - 0.49) * 0.64 +
        (altitude - 0.48) * 0.83 +
        (local - 0.5) * 0.39 +
        (fine - 0.5) * 0.23 +
        (broad - 0.5) * 0.31;
      grass[index++] = broad * 0.53 + local * 0.3 + fine * 0.17;
    }
  }
  return { height, grass, climate, relief, points, stride };
}

// A trail may need to inspect the next band before it is painted. Share the
// coarse fields with the rasterizer. Surveying a road never draws a canvas.
function terrainSurvey(layout: GraphLayout) {
  const cache = new Map<number, ReturnType<typeof fields>>();
  function field(top: number) {
    let grid = cache.get(top);
    if (!grid) {
      grid = fields(layout, top);
      cache.set(top, grid);
      if (cache.size > CACHE_SIZE + 4) cache.delete(cache.keys().next().value!);
    }
    return grid;
  }
  function survey(x: number, y: number) {
    if (x < LEFT || x >= layout.width - LEFT) return Surface.Water;
    const top = Math.floor(y / BAND) * BAND;
    const { height, relief, stride } = field(top);
    const index = Math.round((x - LEFT) / CELL) + Math.round((y - top + PAD) / CELL) * stride;
    const h = height[index];
    if (h < 0.018) return Surface.Water;
    if (h > 0.24 && relief[index] >= RIDGE) return Surface.Ridge;
    const high = h > 0.16 && relief[index] >= PLATEAU;
    // Southern faces project down onto lower ground. Prefer a route over a
    // nearby saddle, keeping the exact per-pixel test for the final brush.
    for (let j = 1; j <= 3; j++) {
      const above = index - j * stride;
      if (height[above] > 0.24 && relief[above] >= RIDGE) return Surface.Face;
      if (!high && j < 3 && height[above] > 0.16 && relief[above] >= PLATEAU) return Surface.Face;
    }
    return high ? Surface.Plateau : h < 0.11 ? Surface.Shore : Surface.Plain;
  }
  return { field, survey };
}

// One work surface per scene. Narrow maps only rasterize the three compact
// lanes and their shoreline. All strips retain the same world-space origin.
function createGround(
  layout: GraphLayout,
  dark: boolean,
  field: ReturnType<typeof terrainSurvey>["field"],
) {
  const width = layout.width - 2 * LEFT;
  const palette = dark ? night : day;
  const pixels = palette.map((hex) => {
    const value = parseInt(hex.slice(1), 16);
    return (255 << 24) | ((value & 255) << 16) | (value & 65280) | (value >> 16);
  });
  const data = new ImageData(width, BAND);
  const columns = width / CELL + 1;
  const hLine = new Float32Array(columns),
    gLine = new Float32Array(columns),
    rLine = new Float32Array(columns),
    airLine = new Float32Array(columns);
  const rgba = new Uint32Array(data.data.buffer);
  // Last exposed rim per column. Overlapping the upper band by the maximum
  // drop keeps the shaded faces continuous at every cache boundary.
  const rim = new Int16Array(width);
  const drop = new Uint8Array(width);
  return (top: number) => {
    const { height, grass, climate, relief, points, stride } = field(top);
    const surfaces = new Uint8Array(width * BAND);
    rgba.fill(0);
    rim.fill(-MAX_DROP - 1);
    drop.fill(0);
    for (let row = -MAX_DROP; row < BAND; row++) {
      const y = top + row;
      const gy = row + PAD,
        f = (gy & 3) * 0.25;
      const base = (gy >> 2) * stride;
      // Interpolate a scan line once. The open ocean, often most of the
      // outer bands, is already painted by the repeating water texture.
      let first = stride,
        last = -1;
      for (let k = 0; k < stride; k++) {
        const idx = base + k;
        const z = height[idx] * (1 - f) + height[idx + stride] * f;
        hLine[k] = z;
        if (z > -0.41) {
          first = Math.min(first, k);
          last = k;
        }
        gLine[k] = grass[idx] * (1 - f) + grass[idx + stride] * f;
        rLine[k] = relief[idx] * (1 - f) + relief[idx + stride] * f;
        airLine[k] = climate[idx] * (1 - f) + climate[idx + stride] * f;
      }
      const stop = Math.min(width, (last + 1) * CELL);
      for (let col = Math.max(0, (first - 1) * CELL); col < stop; col++) {
        const k = col >> 2,
          t = (col & 3) * 0.25;
        const z = hLine[k] * (1 - t) + hLine[k + 1] * t;
        if (z < -0.41) continue;
        const x = col + LEFT,
          r = random(x, y);
        const h = z + (r - 0.5) * 0.018;
        const g = gLine[k] * (1 - t) + gLine[k + 1] * t;
        const altitude = rLine[k] * (1 - t) + rLine[k + 1] * t;
        const high = altitude >= PLATEAU && h > 0.16;
        const summit = altitude >= RIDGE && h > 0.24;
        // Gentle slopes break the escarpment into headlands. A single
        // vertical ledge per column lets a high shelf shade a lower one.
        const depth = row - rim[col];
        const face = drop[col];
        const inShadow = depth <= face && !summit && (!high || face >= 10);
        if (!inShadow && high) {
          rim[col] = row;
          drop[col] = summit ? 10 + Math.floor(g * 4) : 3 + Math.floor(g * 6);
        }
        if (row < 0) continue;
        surfaces[row * width + col] = inShadow
          ? Surface.Face
          : h < 0
            ? Surface.Water
            : summit
              ? Surface.Ridge
              : high
                ? Surface.Plateau
                : Surface.Plain;
        let color = 0;
        if (inShadow) {
          const facet = random(Math.floor((x + (y >> 3)) / 5), Math.floor(y / 23));
          const ledge = Math.floor(facet * 2.6 + r * 0.55);
          if (depth === 1) color = 42;
          else if (depth < 3) color = 14 + (facet > 0.4 ? 1 : 0);
          else if (depth === face) color = h < 0.05 ? 4 : h < 0.18 ? 6 : 42;
          else if (depth === face - 1) color = 11 + (facet > 0.65 ? 1 : 0);
          else color = 12 + Math.min(2, ledge) - (depth === 6 && r > 0.3 ? 1 : 0);
        } else if (h > 0) {
          // Beach width varies with exposure. Blend through a broken band of
          // salt grass instead of a hard outline around every patch of land.
          const bank = 0.13 + (g - 0.48) * 0.16 + (r - 0.5) * 0.036;
          if (!high && h < bank + 0.076) {
            if (h < 0.013) color = 10;
            else if (h < 0.035) color = 38;
            else if (h < bank * 0.63) color = r < 0.075 ? 7 : 9;
            else if (h < bank) color = r > 0.79 ? 8 : 39;
            else if (h < bank + 0.038) color = r < 0.19 ? 39 : 40;
            else color = r < 0.26 ? 40 : 20;
          } else {
            const light = Math.floor(g * 5.7 + r * 0.11 + altitude * 0.55);
            color = Math.max(17, Math.min(21, 16 + light));
            if (g < 0.36) color = g < 0.255 ? 23 : 24;
            if (g > 0.69) color = g > 0.79 ? 26 : 25;
            const air = airLine[k] * (1 - t) + airLine[k + 1] * t;
            if (air < -0.45) color = 27 + Math.min(4, Math.floor((-air - 0.45) * 6));
            else if (air > 0.46) color = 32 + Math.min(5, Math.floor((air - 0.46 + h * 0.18) * 8));
            else if (high && altitude < PLATEAU + 0.018) color = 43;
            else if (high && color < 22) color++;
            else if (color < 22 && r > 0.994) color++;
            if (!high && depth <= face + 2) color = 41;
          }
        } else if (h > -0.03) color = h > -0.013 || r > 0.73 ? 5 : 4;
        else if (h > -0.095) color = 4;
        else if (h > -0.185) color = 3;
        else if (h > -0.29) color = 2;
        else if (h > -0.4) color = 1;
        // Share the visible beach and snow line with the road painter.
        // Keep the cliff/elevation bits so a change of climate cannot add steps.
        if (color >= 34 && color <= 37) surfaces[row * width + col] |= Surface.Snow;
        else if (!inShadow && h > 0 && (color === 9 || color === 7 || color === 8 || color === 39))
          surfaces[row * width + col] = Surface.Shore;
        rgba[row * width + col] = color ? pixels[color] : 0;
      }
    }
    return { data, height, grass, climate, relief, points, stride, surfaces };
  };
}

// A coarse summed-area mask covers exactly the same paths as the road brush.
// Tree and scenery clearance is constant time even at a busy junction.
function clearance(
  layout: GraphLayout,
  top: number,
  stride: number,
  trails: ReturnType<typeof createTrails>,
) {
  const minY = top - PAD;
  const maxY = top + BAND + PAD;
  const rows = (maxY - minY) / CELL + 1;
  const mask = new Uint16Array(stride * rows);
  const routes = roadNetwork(layout).visible(minY - ROAD_PAD, maxY + ROAD_PAD);
  for (const { points: path } of routes.flatMap((route) => trails(route, minY, maxY))) {
    for (let i = 1; i < path.length; i++) {
      const a = path[i - 1],
        b = path[i];
      if (Math.min(a.y, b.y) > maxY || Math.max(a.y, b.y) < minY) continue;
      const dx = b.x - a.x,
        dy = b.y - a.y;
      const steps = Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) / CELL);
      if (!steps) continue;
      const lo = dy ? ((minY - a.y) * steps) / dy : 0,
        hi = dy ? ((maxY - a.y) * steps) / dy : steps;
      const start = Math.max(0, Math.ceil(Math.min(lo, hi)));
      const end = Math.min(steps, Math.floor(Math.max(lo, hi)));
      for (let j = start; j <= end; j++) {
        const col = Math.round((a.x + (dx * j) / steps - LEFT) / CELL);
        const row = Math.round((a.y + (dy * j) / steps - minY) / CELL);
        mask[row * stride + col] = 1;
      }
    }
  }
  for (let y = 1; y < rows; y++) {
    let total = 0;
    for (let x = 1; x < stride; x++) {
      const i = y * stride + x;
      total += mask[i];
      mask[i] = total + mask[i - stride];
    }
  }
  return (x: number, y: number, rx: number, ry: number) => {
    const a = Math.max(0, Math.floor((x - rx - LEFT) / CELL) - 1),
      b = Math.min(stride - 1, Math.ceil((x + rx - LEFT) / CELL));
    const c = Math.max(0, Math.floor((y - ry - minY) / CELL) - 1) * stride,
      d = Math.min(rows - 1, Math.ceil((y + ry - minY) / CELL)) * stride;
    return mask[d + b] - mask[d + a] === mask[c + b] - mask[c + a];
  };
}

function makeBand(
  layout: GraphLayout,
  top: number,
  dark: boolean,
  art: Art,
  ground: ReturnType<typeof createGround>,
  survey: Survey,
  trails: ReturnType<typeof createTrails>,
) {
  const { data, height, grass, climate, relief, points, stride, surfaces } = ground(top);
  const width = data.width;
  const strip = document.createElement("canvas");
  strip.width = width;
  strip.height = BAND;
  const ctx = strip.getContext("2d", { willReadFrequently: true })!;
  ctx.imageSmoothingEnabled = false;
  ctx.putImageData(data, 0, 0);
  ctx.translate(-LEFT, -top);
  const clear = clearance(layout, top, stride, trails);
  const elevation = (x: number, y: number) => sample(height, x - LEFT, y - top + PAD, stride);
  const grassLight = dark ? "#73a47a" : "#dcf37a";
  const grassShade = dark ? "#23554f" : "#6caf49";
  // Small tufts, flowers, shore stones and glints have a separate, fine grid.
  for (let j = Math.floor((top - 5) / 5); j * 5 < top + BAND + 5; j++) {
    for (let i = 0; i < width - 6; i += 6) {
      const n = random(i + 988, j);
      if (n >= 0.3) continue;
      const x = LEFT + i + Math.floor(random(i, j + 45) * 6);
      const y = j * 5 + Math.floor(random(i + 2, j) * 5);
      const h = elevation(x, y);
      if (h > 0.22) {
        const air = sample(climate, x - LEFT, y - top + PAD, stride);
        const frozen = air + h * 0.23 > 0.84;
        ctx.fillStyle = frozen
          ? dark
            ? "#497689"
            : "#8ac2bf"
          : air < -0.5
            ? dark
              ? "#795732"
              : "#c18e3a"
            : grassShade;
        ctx.fillRect(x, y, 3, 1);
        ctx.fillRect(x - 1, y - 1, 1, 1);
        ctx.fillStyle = frozen
          ? dark
            ? "#9dc3dd"
            : "#feffef"
          : air < -0.5
            ? dark
              ? "#ccaa60"
              : "#ffeb87"
            : grassLight;
        ctx.fillRect(x + 1, y - 1, 1, 1);
        ctx.fillRect(x + 2, y - 2, 1, 1);
        if (!frozen && n < 0.031) {
          ctx.fillStyle = n < 0.011 ? "#ff7362" : n < 0.022 ? "#fffbd6" : "#ffc85b";
          ctx.fillRect(x + 1, y - 3, 2, 2);
        }
      } else if (h > 0.032 && h < 0.117 && n < 0.2) {
        ctx.fillStyle = dark ? "#6e4b62" : "#e4ae66";
        ctx.fillRect(x, y, 2, 1);
      } else if (h > -0.35 && h < -0.035 && n < 0.099) {
        ctx.fillStyle = dark ? "#94e8f280" : "#ecffffb0";
        ctx.fillRect(x, y, 2 + Math.floor(n * 35), 1);
        if (n < 0.03) ctx.fillRect(x + 3, y - 1, 3, 1);
      }
    }
  }

  const reserved = paintScenery(ctx, {
    points,
    top,
    bottom: top + BAND,
    width: layout.width,
    art,
    survey,
    relief: (x, y) => sample(relief, x - LEFT, y - top + PAD, stride),
    climate: (x, y) => sample(climate, x - LEFT, y - top + PAD, stride),
    dark,
    elevation,
    clear,
    random,
  });
  // The base of every object is sampled in world space, including a margin
  // above and below the band. A tree crossing a seam is identical on both sides.
  for (let j = Math.floor((top - 8) / 11); j * 11 < top + BAND + 34; j++) {
    for (let i = 0; i < width - 14; i += 14) {
      const x = LEFT + i + Math.floor(random(i + 33, j) * 13);
      const y = j * 11 + Math.floor(random(i, j + 303) * 7);
      const h = elevation(x, y);
      const r = random(i, j + 277);
      if (h < -0.36 || (h < 0.24 && r > 0.047)) continue;
      let key: string;
      let size: number;
      const a = random(i, j + 506),
        k = random(i, j + 372);
      if (h < 0.015) {
        key = k > 0.66 ? "reef" : "outcrop";
        size = a < 0.6 ? 7 : 11;
      } else if (h < 0.22) {
        key = "stone";
        size = a < 0.4 ? 4 : 6;
      } else if (sample(grass, x - LEFT, y - top + PAD, stride) < 0.46 && r < 0.69) {
        const air = sample(climate, x - LEFT, y - top + PAD, stride);
        key = air < -0.5 ? "pine-gold" : air > 0.72 ? "pine-snow" : "pine";
        size = a < 0.35 ? 17 : a < 0.7 ? 23 : 30;
      } else if (r < 0.22) {
        key =
          k < 0.28
            ? "shrub"
            : k < 0.47
              ? "fern"
              : k < 0.64
                ? "stone"
                : k < 0.79
                  ? "mushroom"
                  : k < 0.885
                    ? "pumpkin"
                    : "sheep";
        size = key === "sheep" ? 10 : key === "shrub" ? (a < 0.5 ? 8 : 11) : a < 0.5 ? 6 : 8;
      } else continue;
      if (!clear(x, y - 8, 10, 10) || reserved(x, y)) continue;
      if (points.some((p) => Math.abs(p.x - x) < (p.isHub ? 31 : 24) && Math.abs(p.y - y - 6) < 30))
        continue;
      const sprite = art[key];
      if (!sprite) continue;
      const w = Math.round((size * sprite.width) / sprite.height);
      if (h >= 0.22) {
        ctx.fillStyle = dark ? "#141b2f68" : "#30543445";
        ctx.fillRect(x - Math.floor(w / 2), y - 2, w, 3);
        ctx.fillRect(x - Math.floor(w / 3), y + 1, Math.floor(w * 0.75), 1);
      }
      const left = x - Math.round(w / 2);
      if (dark) ctx.drawImage(nightFrame(sprite, w, size), left, y - size);
      else sprite.draw(ctx, left, y - size, w, size);
    }
  }
  return { strip, surfaces };
}

export function createTerrain(layout: GraphLayout, dark: boolean, art: Art) {
  const cache = new Map<number, ReturnType<typeof makeBand>>();
  const { field, survey } = terrainSurvey(layout);
  const trails = createTrails(layout, survey);
  const onScreen = new Map<number, Uint8Array>();
  function surface(x: number, y: number): Surface {
    const index = Math.floor(y / BAND);
    const cells = onScreen.get(index);
    if (!cells) return survey(x, y);
    if (x < LEFT || x >= layout.width - LEFT) return Surface.Water;
    return cells[Math.floor(y - index * BAND) * (layout.width - 2 * LEFT) + Math.floor(x - LEFT)];
  }
  const ground = createGround(layout, dark, field);
  const last = Math.floor((layout.svgHeight + 140) / BAND);
  let min = 0,
    max = 0;
  let cancelIdle: (() => void) | undefined;

  function band(index: number) {
    const strip =
      cache.get(index) ?? makeBand(layout, index * BAND, dark, art, ground, survey, trails);
    cache.delete(index);
    cache.set(index, strip);
    if (cache.size > CACHE_SIZE) cache.delete(cache.keys().next().value!);
    return strip;
  }

  function pause() {
    cancelIdle?.();
    cancelIdle = undefined;
  }

  function prefetch(indices: number[]) {
    if (cancelIdle || document.hidden || typeof requestIdleCallback !== "function") return;
    const index = indices.find((i) => i >= -1 && i <= last && !cache.has(i));
    if (index === undefined) return;
    const task = requestIdleCallback(() => {
      cancelIdle = undefined;
      if (document.hidden) return;
      band(index);
      prefetch(indices);
    });
    cancelIdle = () => cancelIdleCallback(task);
  }

  function range(minY: number, maxY: number) {
    min = Math.max(-1, Math.floor(minY / BAND));
    max = layout.rows.length ? Math.min(last, Math.floor(maxY / BAND)) : min - 1;
  }

  // Anticipate a deliberate hover/focus, one strip per idle period. Real
  // input cancels this queue before drawing the live viewport.
  function prepare(minY: number, maxY: number) {
    pause();
    range(minY, maxY);
    const center = (min + max) / 2;
    const indices = [];
    for (let i = min; i <= max; i++) indices.push(i);
    prefetch(
      indices.sort((a, b) => Math.abs(a - center) - Math.abs(b - center)).slice(0, CACHE_SIZE),
    );
    return pause;
  }

  function draw(ctx: CanvasRenderingContext2D, minY: number, maxY: number) {
    pause();
    range(minY, maxY);
    onScreen.clear();
    for (let i = min; i <= max; i++) {
      const { strip, surfaces } = band(i);
      onScreen.set(i, surfaces);
      ctx.drawImage(strip, LEFT, i * BAND);
    }
    if (min <= max && max - min + 3 <= CACHE_SIZE) prefetch([max + 1, min - 1]);
  }

  return {
    draw,
    prepare,
    pause,
    surface,
    trails,
    extent: () => [min * BAND, (max + 1) * BAND] as const,
  };
}

// Repeated in world space, including beyond the end of the graph.
export function ocean(dark: boolean) {
  const water = document.createElement("canvas");
  water.width = 384;
  water.height = 304;
  const ctx = water.getContext("2d", { willReadFrequently: true })!;
  ctx.fillStyle = (dark ? night : day)[0];
  ctx.fillRect(0, 0, water.width, water.height);
  for (let j = 0; j < 20; j++) {
    for (let i = 0; i < 12; i++) {
      const n = random(i + 11, j);
      if (n < 0.27) continue;
      const x = 3 + i * 32 + Math.floor(random(i + 77, j) * 17);
      const y = 2 + j * 15 + Math.floor(random(i, j + 777) * 10);
      ctx.fillStyle = n > 0.93 ? "#eafffe88" : n > 0.64 ? "#b4f9ff39" : "#095b802e";
      ctx.fillRect(x, y, 5, 1);
      ctx.fillRect(x + 4, y - 1, 3, 1);
      if (n > 0.93) ctx.fillRect(x + 2, y - 2, 1, 4);
      else if (n > 0.74) ctx.fillRect(x + 7, y, 3, 1);
      else if (n > 0.5) ctx.fillRect(x - 3, y - 1, 3, 1);
    }
  }
  return ctx.createPattern(water, "repeat")!;
}
