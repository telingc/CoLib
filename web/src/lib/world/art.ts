import { visualSeed as seed } from "../visualSeed";
export { seed };
import type { GraphLayout, PositionedNode } from "../graphLayout";

import atlas from "../../assets/world/sprites.png?inline";
import frames from "../../assets/world/sprites.json";

interface Sprite {
  width: number;
  height: number;
  draw: (ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) => void;
}

export type Art = Partial<Record<string, Sprite>>;

// Filtering the destination canvas for every tree also filters its shadow
// and may allocate an intermediate surface as large as the entire strip.
// Tint only the small atlas frames, once per decoration and rendered size.
const nightFrames = new WeakMap<Sprite, Map<string, HTMLCanvasElement>>();
export function nightFrame(sprite: Sprite, w: number, h: number) {
  let sizes = nightFrames.get(sprite);
  if (!sizes) {
    sizes = new Map();
    nightFrames.set(sprite, sizes);
  }
  const size = w + "x" + h;
  let tile = sizes.get(size);
  if (!tile) {
    tile = document.createElement("canvas");
    tile.width = w;
    tile.height = h;
    const brush = tile.getContext("2d", { willReadFrequently: true })!;
    brush.imageSmoothingEnabled = false;
    brush.filter = "brightness(.74) saturate(.85) hue-rotate(14deg)";
    sprite.draw(brush, 0, 0, w, h);
    sizes.set(size, tile);
  }
  return tile;
}

let ready: Art | undefined;
let loaded: Promise<Art> | undefined;
export const readyArt = () => ready;

export function loadArt(): Promise<Art> {
  return (loaded ??= decodeAtlas().then((art) => (ready = art)));
}

// Decode a single lossless sprite atlas. All frames share the same bitmap.
// No image URL, blob URL or external fetch is needed in a strict MCP host.
async function decodeAtlas(): Promise<Art> {
  if (typeof createImageBitmap !== "function") return {};
  try {
    const raw = atob(atlas.slice(atlas.indexOf(",") + 1));
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
    const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
    const art: Art = {};
    const atlasFrames = { ...frames, "pine-gold": frames.pine, "pine-snow": frames.pine };
    for (const [key, [left, top, width, height]] of Object.entries(atlasFrames)) {
      // Resample each size only once. Round coverage on transparent edges so
      // pine needles and roof lines use the same pixels as the terrain.
      const scales = new Map<number, HTMLCanvasElement>();
      art[key] = {
        width,
        height,
        draw: (ctx, x, y, w, h) => {
          if (w === width && h === height) {
            ctx.drawImage(bitmap, left, top, width, height, x, y, w, h);
            return;
          }
          const size = Math.round(h);
          let frame = scales.get(size);
          if (!frame) {
            frame = document.createElement("canvas");
            frame.width = Math.round(w);
            frame.height = size;
            const brush = frame.getContext("2d", { willReadFrequently: true })!;
            brush.imageSmoothingQuality = "high";
            brush.drawImage(bitmap, left, top, width, height, 0, 0, frame.width, size);
            const pixels = brush.getImageData(0, 0, frame.width, size);
            const px = pixels.data;
            // Restore roof edges lost to area filtering and use a limited
            // value ramp for distant firs. The same atlas supplies all seasons.
            const src = px.slice();
            const gold = key === "pine-gold",
              snow = key === "pine-snow";
            for (let i = 0; i < px.length; i += 4) {
              px[i + 3] = src[i + 3] < 108 ? 0 : 255;
              if (!px[i + 3]) continue;
              const lum = src[i] * 0.3 + src[i + 1] * 0.56 + src[i + 2] * 0.14;
              for (let c = i; c < i + 3; c++) {
                const step = frame.width * 4;
                const center = src[c];
                const avg =
                  ((src[c - 4] ?? center) +
                    (src[c + 4] ?? center) +
                    (src[c - step] ?? center) +
                    (src[c + step] ?? center)) *
                  0.25;
                px[c] =
                  Math.round((center + 0.55 * (center - avg) + 0.24 * (center - lum)) / 12) * 12;
              }
              if (key.startsWith("pine") && lum > 43 && src[i + 1] > src[i]) {
                const v = lum < 74 ? 0 : lum < 99 ? 1 : lum < 122 ? 2 : lum < 153 ? 3 : 4;
                const tone = gold
                  ? [0x793f30, 0xa9502b, 0xd4782c, 0xf2a536, 0xffde69]
                  : snow
                    ? [0x285363, 0x39757e, 0x8bbec5, 0xc6e3df, 0xfaffe9]
                    : [0x1f5252, 0x237057, 0x338d55, 0x68ae49, 0xabd45e];
                px[i] = tone[v] >> 16;
                px[i + 1] = (tone[v] >> 8) & 255;
                px[i + 2] = tone[v] & 255;
              }
            }
            brush.putImageData(pixels, 0, 0);
            scales.set(size, frame);
          }
          ctx.drawImage(frame, Math.round(x), Math.round(y));
        },
      };
    }
    return art;
  } catch {
    // Unsupported image decoders can still display interactive graph markers.
    return {};
  }
}

export function building(layout: GraphLayout, point: PositionedNode) {
  const { node, isHub } = point;
  if (node.kind === "gap") return "ruin";
  const hash = seed(node.id);
  const degree = layout.adjacency[node.id]?.length ?? 0;
  const color = (["yellow", "blue", "red", "purple"] as const)[hash % 4];
  const average = (2 * layout.routes.length) / layout.rows.length;
  if ((degree >= 3 && degree >= 1.6 * average) || (isHub && hash % 9 === 0))
    return hash % 2 ? "castle-red" : "castle-blue";
  if (isHub && (!layout.dense || (hash >>> 7) % 3 === 0)) return "tower-" + color;
  if (hash % 7 === 1) return "hut";
  if (hash % 7 === 2) return "lodge";
  return "house-" + color;
}
