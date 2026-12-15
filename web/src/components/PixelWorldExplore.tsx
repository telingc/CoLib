import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeft,
  BookOpen,
  Compass,
  Loader2,
  Maximize2,
  Minus,
  Pause,
  Play,
  Plus,
  PlusCircle,
  Sparkles,
  X,
} from "lucide-react";
import { NoteCompareView } from "@/components/NoteCompareView";
import { PdfViewer } from "@/components/PdfViewer";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type {
  BountyEntry,
  DashboardData,
  DashboardGraphNode,
  DashboardMember,
  InspectPayload,
  PdfViewPayload,
  RawNoteView,
} from "@/lib/types";
import { cn } from "@/lib/utils";

interface PixelWorldExploreProps {
  data: DashboardData;
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  focusSlug?: string;
  onExitExplore: () => void;
  onLoadNote?: (path: string) => Promise<InspectPayload>;
  onFetchRaw?: (path: string) => Promise<RawNoteView>;
  onLoadPdf?: (bookSlug: string, page?: number) => Promise<PdfViewPayload>;
  onFetchPdfPage?: (bookSlug: string, page: number) => Promise<string>;
  onDownloadBook?: (bookSlug: string) => void;
  onOpenGapBounty?: (
    gapSlug: string,
    title: string,
    citation?: string,
  ) => Promise<void>;
  onClaimBounty?: (bountyId: string) => void;
  onAttachContext?: (label: string, text: string) => void;
}

interface PlacedLandmark {
  node: DashboardGraphNode;
  wx: number;
  wy: number;
  degree: number;
  bornDate: string;
}

interface WorldLayout {
  landmarks: PlacedLandmark[];
  byId: Record<string, PlacedLandmark>;
  minTx: number;
  minTy: number;
  cols: number;
  rows: number;
  landMask: Uint8Array;
  elevation: Float32Array;
  decorations: Array<{ tx: number; ty: number; kind: "pine" | "flower" | "rock" }>;
}

const TILE = 16;
const PX = 2;

function hashStr(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function hash2D(ix: number, iy: number): number {
  let h = Math.imul(ix, 374761393) + Math.imul(iy, 668265263);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
}

function smoothNoise(x: number, y: number): number {
  const ix = Math.floor(x);
  const iy = Math.floor(y);
  const fx = x - ix;
  const fy = y - iy;
  const ux = fx * fx * (3 - 2 * fx);
  const uy = fy * fy * (3 - 2 * fy);
  const a = hash2D(ix, iy);
  const b = hash2D(ix + 1, iy);
  const c = hash2D(ix, iy + 1);
  const d = hash2D(ix + 1, iy + 1);
  return a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy;
}

function fbm(x: number, y: number): number {
  return (
    0.65 * smoothNoise(x, y) +
    0.25 * smoothNoise(x * 2.1 + 17.3, y * 2.1 - 9.7) +
    0.1 * smoothNoise(x * 4.3 - 5.1, y * 4.3 + 11.9)
  );
}

interface Palette {
  deepSea: string;
  shallowSea: string;
  foam: string;
  sand: string;
  grassA: string;
  grassB: string;
  highland: string;
  road: string;
  roadEdge: string;
  bridge: string;
  bridgeRail: string;
  stone: string;
  stoneDark: string;
  wood: string;
  roofDefault: string;
  windowGlow: string;
  fogA: string;
  fogB: string;
  treeLeaf: string;
  treeDark: string;
  flower: string;
  ink: string;
}

function getPalette(isDark: boolean): Palette {
  if (isDark) {
    return {
      deepSea: "#121f33",
      shallowSea: "#1d3352",
      foam: "#3b5f8c",
      sand: "#4a463d",
      grassA: "#223b31",
      grassB: "#264337",
      highland: "#1b302a",
      road: "#52576b",
      roadEdge: "#393c4d",
      bridge: "#6e4e37",
      bridgeRail: "#9c7250",
      stone: "#6e748a",
      stoneDark: "#424759",
      wood: "#7c573c",
      roofDefault: "#4a6fa5",
      windowGlow: "#ffd166",
      fogA: "rgba(186, 206, 232, 0.36)",
      fogB: "rgba(222, 236, 255, 0.24)",
      treeLeaf: "#1c5442",
      treeDark: "#143d30",
      flower: "#f59e0b",
      ink: "#e2e8f0",
    };
  }
  return {
    deepSea: "#3a78ad",
    shallowSea: "#66b2d6",
    foam: "#a7ddf2",
    sand: "#dfd0a6",
    grassA: "#73b550",
    grassB: "#7dc059",
    highland: "#5d9941",
    road: "#d8caa8",
    roadEdge: "#b8a782",
    bridge: "#a67346",
    bridgeRail: "#734d2c",
    stone: "#94a3b8",
    stoneDark: "#64748b",
    wood: "#8f5f39",
    roofDefault: "#d97757",
    windowGlow: "#fef08a",
    fogA: "rgba(255, 255, 255, 0.62)",
    fogB: "rgba(226, 232, 240, 0.45)",
    treeLeaf: "#3d8538",
    treeDark: "#2b6127",
    flower: "#fde047",
    ink: "#1e293b",
  };
}

function buildWorldLayout(data: DashboardData): WorldLayout {
  const rawNodes = data.graph?.nodes ?? [];
  const edges = data.graph?.edges ?? [];
  const deg: Record<string, number> = {};
  for (const e of edges) {
    deg[e.source] = (deg[e.source] || 0) + 1;
    deg[e.target] = (deg[e.target] || 0) + 1;
  }

  const ordered = [...rawNodes].sort((a, b) => {
    const da = a.created_at || a.meta || "9999-99-99";
    const db = b.created_at || b.meta || "9999-99-99";
    if (da !== db) return da.localeCompare(db);
    return a.id.localeCompare(b.id);
  });

  const landmarks: PlacedLandmark[] = [];
  const byId: Record<string, PlacedLandmark> = {};

  const concepts = ordered.filter((n) => n.kind === "concept");
  const books = ordered.filter((n) => n.kind === "book");
  const gaps = ordered.filter((n) => n.kind === "gap");
  const bounties = ordered.filter((n) => n.kind === "bounty");

  // Place concepts in golden-angle outward expansion by age
  concepts.forEach((node, idx) => {
    const h = hashStr(node.slug || node.id);
    const angle = idx * 2.39996 + ((h % 100) / 100) * 0.45;
    const radius = idx === 0 ? 0 : 76 + Math.sqrt(idx) * 86;
    const wx = Math.round(Math.cos(angle) * radius);
    const wy = Math.round(Math.sin(angle) * radius * 0.85);
    const lm: PlacedLandmark = {
      node,
      wx,
      wy,
      degree: deg[node.id] || 0,
      bornDate: node.created_at || data.today,
    };
    landmarks.push(lm);
    byId[node.id] = lm;
  });

  // Place books on northern/western highland ridge
  books.forEach((node, idx) => {
    const h = hashStr(node.id);
    const angle = -Math.PI * 0.72 + idx * 0.65 + ((h % 40) / 40) * 0.25;
    const radius = 138 + idx * 44;
    const lm: PlacedLandmark = {
      node,
      wx: Math.round(Math.cos(angle) * radius),
      wy: Math.round(Math.sin(angle) * radius * 0.85),
      degree: deg[node.id] || 0,
      bornDate: node.created_at || data.today,
    };
    landmarks.push(lm);
    byId[node.id] = lm;
  });

  // Place fogged gap ruins near citing concepts' frontier
  gaps.forEach((node, idx) => {
    const citing = edges
      .filter((e) => e.target === node.id || e.source === node.id)
      .map((e) => (e.target === node.id ? byId[e.source] : byId[e.target]))
      .filter(Boolean);
    const h = hashStr(node.id);
    let wx = 120 + (idx % 3) * 80;
    let wy = -60 + idx * 60;
    if (citing.length > 0) {
      const avgX = citing.reduce((s, p) => s + p.wx, 0) / citing.length;
      const avgY = citing.reduce((s, p) => s + p.wy, 0) / citing.length;
      const dir = Math.atan2(avgY || 0.2, avgX || 0.8) + (((h % 60) - 30) * Math.PI) / 180;
      wx = Math.round(avgX + Math.cos(dir) * 105);
      wy = Math.round(avgY + Math.sin(dir) * 95);
    }
    const lm: PlacedLandmark = {
      node,
      wx,
      wy,
      degree: deg[node.id] || 0,
      bornDate: node.created_at || data.today,
    };
    landmarks.push(lm);
    byId[node.id] = lm;
  });

  // Place bounty notice posts next to linked targets
  bounties.forEach((node, idx) => {
    const linked = edges
      .filter((e) => e.source === node.id || e.target === node.id)
      .map((e) => (e.source === node.id ? byId[e.target] : byId[e.source]))
      .filter(Boolean);
    const h = hashStr(node.id);
    const a = ((h % 360) * Math.PI) / 180;
    let wx = Math.round(Math.cos(a) * (120 + idx * 40));
    let wy = Math.round(Math.sin(a) * (100 + idx * 35));
    if (linked.length > 0) {
      wx = Math.round(linked[0].wx + Math.cos(a) * 68);
      wy = Math.round(linked[0].wy + Math.sin(a) * 64);
    }
    const lm: PlacedLandmark = {
      node,
      wx,
      wy,
      degree: deg[node.id] || 0,
      bornDate: node.created_at || data.today,
    };
    landmarks.push(lm);
    byId[node.id] = lm;
  });

  // Repulsion pass so no two landmarks ever overlap
  const minSep = 86;
  for (let pass = 0; pass < 32; pass++) {
    for (let i = 0; i < landmarks.length; i++) {
      for (let j = i + 1; j < landmarks.length; j++) {
        const a = landmarks[i];
        const b = landmarks[j];
        let dx = b.wx - a.wx;
        let dy = b.wy - a.wy;
        let dist = Math.hypot(dx, dy);
        if (dist < 1) {
          dx = 1;
          dy = 0.5;
          dist = Math.hypot(dx, dy);
        }
        if (dist < minSep) {
          const push = (minSep - dist) * 0.52;
          const nx = (dx / dist) * push;
          const ny = (dy / dist) * push;
          a.wx -= nx;
          a.wy -= ny;
          b.wx += nx;
          b.wy += ny;
        }
      }
    }
  }
  for (const lm of landmarks) {
    lm.wx = Math.round(lm.wx);
    lm.wy = Math.round(lm.wy);
  }

  let minX = -180;
  let maxX = 180;
  let minY = -140;
  let maxY = 140;
  for (const lm of landmarks) {
    if (lm.wx < minX) minX = lm.wx;
    if (lm.wx > maxX) maxX = lm.wx;
    if (lm.wy < minY) minY = lm.wy;
    if (lm.wy > maxY) maxY = lm.wy;
  }

  const marginTiles = 9;
  const minTx = Math.floor(minX / TILE) - marginTiles;
  const maxTx = Math.ceil(maxX / TILE) + marginTiles;
  const minTy = Math.floor(minY / TILE) - marginTiles;
  const maxTy = Math.ceil(maxY / TILE) + marginTiles;
  const cols = maxTx - minTx + 1;
  const rows = maxTy - minTy + 1;

  const landMask = new Uint8Array(cols * rows);
  const elevation = new Float32Array(cols * rows);
  const decorations: Array<{ tx: number; ty: number; kind: "pine" | "flower" | "rock" }> = [];

  for (let r = 0; r < rows; r++) {
    const ty = minTy + r;
    const py = (ty + 0.5) * TILE;
    for (let c = 0; c < cols; c++) {
      const tx = minTx + c;
      const px = (tx + 0.5) * TILE;
      let influence = 0;
      for (const lm of landmarks) {
        const d2 = (px - lm.wx) ** 2 + (py - lm.wy) ** 2;
        const spread = lm.node.kind === "book" ? 9600 : 12800;
        const val = Math.exp(-d2 / spread);
        if (val > influence) influence = val;
      }
      if (landmarks.length === 0) {
        const d2 = px * px + py * py;
        influence = Math.exp(-d2 / 22000);
      }
      const n = fbm(tx * 0.16 + 3.1, ty * 0.16 - 4.7);
      const elev = influence * 0.78 + n * 0.34;
      const idx = r * cols + c;
      elevation[idx] = elev;
      landMask[idx] = elev >= 0.43 ? 1 : 0;

      if (elev >= 0.48) {
        const nearLandmark = landmarks.some(
          (lm) => Math.hypot(px - lm.wx, py - lm.wy) < 34,
        );
        if (!nearLandmark) {
          const rHash = hash2D(tx * 3 + 7, ty * 5 - 13);
          if (elev >= 0.72 && rHash > 0.84) {
            decorations.push({ tx, ty, kind: "pine" });
          } else if (elev < 0.72 && rHash > 0.91) {
            decorations.push({ tx, ty, kind: "flower" });
          } else if (elev >= 0.68 && rHash < 0.04) {
            decorations.push({ tx, ty, kind: "rock" });
          }
        }
      }
    }
  }

  return {
    landmarks,
    byId,
    minTx,
    minTy,
    cols,
    rows,
    landMask,
    elevation,
    decorations,
  };
}

function buildTerrainCanvas(layout: WorldLayout, pal: Palette): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = layout.cols * TILE;
  canvas.height = layout.rows * TILE;
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;
  ctx.imageSmoothingEnabled = false;

  const { cols, rows, elevation, landMask, minTx, minTy, decorations } = layout;

  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const idx = r * cols + c;
      const e = elevation[idx];
      const x = c * TILE;
      const y = r * TILE;
      let color = pal.deepSea;
      if (e >= 0.72) {
        color = pal.highland;
      } else if (e >= 0.43) {
        color = (c + r) % 2 === 0 ? pal.grassA : pal.grassB;
      } else if (e >= 0.37) {
        color = pal.sand;
      } else if (e >= 0.24) {
        color = pal.shallowSea;
      }
      ctx.fillStyle = color;
      ctx.fillRect(x, y, TILE, TILE);

      // Coastal foam highlight when water borders land
      if (landMask[idx] === 0 && e >= 0.22) {
        const hasLandNeighbor =
          (c > 0 && landMask[idx - 1] === 1) ||
          (c + 1 < cols && landMask[idx + 1] === 1) ||
          (r > 0 && landMask[idx - cols] === 1) ||
          (r + 1 < rows && landMask[idx + cols] === 1);
        if (hasLandNeighbor) {
          ctx.fillStyle = pal.foam;
          ctx.fillRect(x + 2, y + 2, 4, 2);
          ctx.fillRect(x + 10, y + 12, 4, 2);
        }
      }
    }
  }

  // Pixel decorations (pines, flowers, stones)
  for (const dec of decorations) {
    const x = (dec.tx - minTx) * TILE;
    const y = (dec.ty - minTy) * TILE;
    if (dec.kind === "pine") {
      ctx.fillStyle = pal.wood;
      ctx.fillRect(x + 7, y + 11, 2, 4);
      ctx.fillStyle = pal.treeDark;
      ctx.fillRect(x + 3, y + 7, 10, 4);
      ctx.fillStyle = pal.treeLeaf;
      ctx.fillRect(x + 4, y + 5, 8, 4);
      ctx.fillRect(x + 6, y + 2, 4, 3);
    } else if (dec.kind === "flower") {
      ctx.fillStyle = pal.flower;
      ctx.fillRect(x + 5, y + 6, 2, 2);
      ctx.fillRect(x + 10, y + 10, 2, 2);
    } else {
      ctx.fillStyle = pal.stoneDark;
      ctx.fillRect(x + 4, y + 9, 7, 4);
      ctx.fillStyle = pal.stone;
      ctx.fillRect(x + 5, y + 8, 5, 3);
    }
  }

  return canvas;
}

function isTileLand(layout: WorldLayout, tx: number, ty: number): boolean {
  const c = tx - layout.minTx;
  const r = ty - layout.minTy;
  if (c < 0 || c >= layout.cols || r < 0 || r >= layout.rows) return false;
  return layout.landMask[r * layout.cols + c] === 1;
}

function drawPixelRoad(
  ctx: CanvasRenderingContext2D,
  layout: WorldLayout,
  pal: Palette,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  kind: string,
  originX: number,
  originY: number,
) {
  const steps = Math.max(8, Math.ceil((Math.abs(x2 - x1) + Math.abs(y2 - y1)) / 6));
  const midX = x2;
  const midY = y1;
  const dashed = kind === "gap" || kind === "bounty";

  for (let i = 0; i <= steps; i++) {
    if (dashed && i % 3 !== 0) continue;
    const t = i / steps;
    let px: number;
    let py: number;
    if (t < 0.5) {
      const k = t * 2;
      px = x1 + (midX - x1) * k;
      py = y1 + (midY - y1) * k;
    } else {
      const k = (t - 0.5) * 2;
      px = midX + (x2 - midX) * k;
      py = midY + (y2 - midY) * k;
    }
    const sx = Math.round(px - originX);
    const sy = Math.round(py - originY);
    const tx = Math.floor(px / TILE);
    const ty = Math.floor(py / TILE);
    const onLand = isTileLand(layout, tx, ty);

    if (onLand) {
      ctx.fillStyle = dashed ? pal.stone : pal.roadEdge;
      ctx.fillRect(sx - 2, sy - 2, 5, 5);
      ctx.fillStyle = dashed ? pal.roadEdge : pal.road;
      ctx.fillRect(sx - 1, sy - 1, 3, 3);
    } else {
      ctx.fillStyle = pal.bridgeRail;
      ctx.fillRect(sx - 3, sy - 3, 6, 6);
      ctx.fillStyle = pal.bridge;
      ctx.fillRect(sx - 2, sy - 2, 4, 4);
    }
  }
}

function drawLandmarkSprite(
  ctx: CanvasRenderingContext2D,
  lm: PlacedLandmark,
  sx: number,
  sy: number,
  pal: Palette,
  memberMap: Record<string, DashboardMember>,
  isDark: boolean,
  tick: number,
  selected: boolean,
  hovered: boolean,
  dimmed: boolean,
  isNewBirth: boolean,
) {
  const { node, degree } = lm;
  const colors = node.contributors
    .map((id) => memberMap[id])
    .filter(Boolean)
    .map((m) => (isDark ? m.dark_color : m.light_color));
  const primaryCol = colors[0] || pal.roofDefault;
  const secondaryCol = colors[1] || primaryCol;
  const wave = tick % 2 === 0 ? 0 : 1;

  ctx.save();
  ctx.globalAlpha = dimmed ? 0.25 : 1;

  // Ground shadow
  ctx.fillStyle = "rgba(0,0,0,0.22)";
  ctx.fillRect(sx - 11, sy + 7, 22, 5);

  if (selected || hovered) {
    ctx.strokeStyle = isDark ? "#f8fafc" : "#0f172a";
    ctx.lineWidth = 2;
    ctx.strokeRect(sx - 16, sy - 18, 32, 32);
  }

  if (node.kind === "book") {
    // Ancient pixel book tower
    ctx.fillStyle = pal.stoneDark;
    ctx.fillRect(sx - 8, sy - 10, 16, 19);
    ctx.fillStyle = pal.stone;
    ctx.fillRect(sx - 6, sy - 8, 12, 16);
    // Pointed roof
    ctx.fillStyle = primaryCol;
    ctx.fillRect(sx - 9, sy - 13, 18, 4);
    ctx.fillRect(sx - 6, sy - 16, 12, 3);
    ctx.fillRect(sx - 2, sy - 19, 4, 3);
    // Door + glowing book crest
    ctx.fillStyle = pal.wood;
    ctx.fillRect(sx - 3, sy + 2, 6, 7);
    ctx.fillStyle = pal.windowGlow;
    ctx.fillRect(sx - 3, sy - 5, 6, 4);
  } else if (node.kind === "gap") {
    // Crumbled mossy ruins shrouded in drifting fog puffs
    ctx.fillStyle = pal.stoneDark;
    ctx.fillRect(sx - 9, sy - 2, 5, 11);
    ctx.fillRect(sx + 4, sy - 5, 5, 14);
    ctx.fillStyle = pal.stone;
    ctx.fillRect(sx - 8, sy - 1, 3, 9);
    ctx.fillRect(sx + 5, sy - 4, 3, 11);
    ctx.fillRect(sx - 3, sy + 4, 6, 4);

    // Animated drifting pixel fog squares
    const drift = Math.round(Math.sin(tick * 0.45 + lm.wx * 0.05) * 3);
    ctx.fillStyle = pal.fogA;
    ctx.fillRect(sx - 13 + drift, sy - 10, 14, 7);
    ctx.fillRect(sx - 2 - drift, sy - 6, 15, 7);
    ctx.fillStyle = pal.fogB;
    ctx.fillRect(sx - 9 - drift, sy - 13, 12, 5);

    // Subtle ? beacon above mist
    const bob = tick % 4 < 2 ? 0 : -1;
    ctx.fillStyle = pal.ink;
    ctx.fillRect(sx - 1, sy - 18 + bob, 3, 2);
    ctx.fillRect(sx + 1, sy - 16 + bob, 2, 2);
    ctx.fillRect(sx - 1, sy - 14 + bob, 2, 2);
    ctx.fillRect(sx - 1, sy - 11 + bob, 2, 2);
  } else if (node.kind === "bounty") {
    // Pixel notice board
    ctx.fillStyle = pal.wood;
    ctx.fillRect(sx - 1, sy - 2, 3, 11);
    ctx.fillStyle = pal.roadEdge;
    ctx.fillRect(sx - 8, sy - 12, 16, 11);
    ctx.fillStyle = pal.road;
    ctx.fillRect(sx - 6, sy - 10, 12, 7);
    // Exclamation mark in author color
    ctx.fillStyle = primaryCol;
    ctx.fillRect(sx - 1, sy - 10, 2, 4);
    ctx.fillRect(sx - 1, sy - 5, 2, 2);
  } else if (colors.length >= 2 || degree >= 3) {
    // Co-authored / hub citadel with dual-color waving flags
    ctx.fillStyle = pal.stoneDark;
    ctx.fillRect(sx - 11, sy - 7, 22, 16);
    ctx.fillStyle = pal.stone;
    ctx.fillRect(sx - 9, sy - 5, 18, 13);
    // Battlements
    ctx.fillStyle = pal.stoneDark;
    ctx.fillRect(sx - 12, sy - 10, 5, 4);
    ctx.fillRect(sx + 7, sy - 10, 5, 4);
    ctx.fillStyle = primaryCol;
    ctx.fillRect(sx - 6, sy - 10, 12, 4);
    // Arched door + warm window lanterns
    ctx.fillStyle = pal.wood;
    ctx.fillRect(sx - 3, sy + 2, 6, 7);
    ctx.fillStyle = pal.windowGlow;
    ctx.fillRect(sx - 7, sy - 2, 3, 3);
    ctx.fillRect(sx + 4, sy - 2, 3, 3);
    // Twin waving pixel flags
    ctx.fillStyle = pal.ink;
    ctx.fillRect(sx - 10, sy - 19, 1, 9);
    ctx.fillRect(sx + 9, sy - 19, 1, 9);
    ctx.fillStyle = primaryCol;
    ctx.fillRect(sx - 9, sy - 19, 5, 3);
    ctx.fillRect(sx - 4, sy - 18 + wave, 2, 2);
    ctx.fillStyle = secondaryCol;
    ctx.fillRect(sx + 10, sy - 19, 5, 3);
    ctx.fillRect(sx + 15, sy - 18 + (1 - wave), 2, 2);
  } else {
    // Concept cottage / observatory + single colored waving flag
    ctx.fillStyle = pal.stoneDark;
    ctx.fillRect(sx - 9, sy - 3, 18, 12);
    ctx.fillStyle = pal.road;
    ctx.fillRect(sx - 7, sy - 1, 14, 9);
    // Colored roof
    ctx.fillStyle = primaryCol;
    ctx.fillRect(sx - 10, sy - 6, 20, 4);
    ctx.fillRect(sx - 7, sy - 9, 14, 3);
    // Door + lit window
    ctx.fillStyle = pal.wood;
    ctx.fillRect(sx - 2, sy + 2, 4, 7);
    ctx.fillStyle = pal.windowGlow;
    ctx.fillRect(sx + 3, sy + 1, 3, 3);
    // Flag pole & animated banner
    ctx.fillStyle = pal.ink;
    ctx.fillRect(sx + 6, sy - 16, 1, 8);
    ctx.fillStyle = primaryCol;
    ctx.fillRect(sx + 7, sy - 16, 5, 3);
    ctx.fillRect(sx + 12, sy - 15 + wave, 2, 2);
  }

  // Birth celebration pixel stars on replay tick
  if (isNewBirth) {
    const spark = tick % 2 === 0 ? 0 : 2;
    ctx.fillStyle = "#fde047";
    ctx.fillRect(sx - 14, sy - 14 - spark, PX, PX);
    ctx.fillRect(sx + 12, sy - 16 + spark, PX, PX);
    ctx.fillRect(sx, sy - 22 - spark, PX, PX);
  }

  ctx.restore();
}

export function PixelWorldExplore({
  data,
  memberMap,
  isDark,
  focusSlug,
  onExitExplore,
  onLoadNote,
  onFetchRaw,
  onLoadPdf,
  onFetchPdfPage,
  onDownloadBook,
  onOpenGapBounty,
  onClaimBounty,
  onAttachContext,
}: PixelWorldExploreProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  const [filterMemberId, setFilterMemberId] = useState<string | null>(null);
  const [hoveredMemberId, setHoveredMemberId] = useState<string | null>(null);
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [hoverScreen, setHoverScreen] = useState<{ x: number; y: number } | null>(null);

  // Camera state
  const [zoom, setZoom] = useState<number>(1.35);
  const camRef = useRef<{ x: number; y: number; zoom: number }>({
    x: 0,
    y: 0,
    zoom: 1.35,
  });
  const dragRef = useRef<{
    active: boolean;
    startX: number;
    startY: number;
    camX: number;
    camY: number;
    moved: boolean;
  }>({ active: false, startX: 0, startY: 0, camX: 0, camY: 0, moved: false });

  // Timeline replay ("文明建造史")
  const timelineDates = useMemo(() => {
    const set = new Set<string>();
    for (const n of data.graph?.nodes ?? []) {
      if (n.created_at) set.add(n.created_at);
    }
    for (const d of data.heatmap ?? []) {
      if (d.entries.length > 0) set.add(d.date);
    }
    if (data.today) set.add(data.today);
    const list = Array.from(set).sort();
    return list.length > 0 ? list : [data.today || "2026-12-15"];
  }, [data]);

  const [replayIdx, setReplayIdx] = useState<number>(() => timelineDates.length - 1);
  const [playing, setPlaying] = useState<boolean>(false);

  useEffect(() => {
    setReplayIdx(timelineDates.length - 1);
    setPlaying(false);
  }, [timelineDates.length]);

  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => {
      setReplayIdx((cur) => {
        if (cur >= timelineDates.length - 1) {
          setPlaying(false);
          return cur;
        }
        return cur + 1;
      });
    }, 680);
    return () => window.clearInterval(id);
  }, [playing, timelineDates.length]);

  const activeReplayDate =
    timelineDates[Math.min(replayIdx, timelineDates.length - 1)] ?? data.today;
  const isReplaying = replayIdx < timelineDates.length - 1;

  // Slide-over drawer state
  const [drawerNodeId, setDrawerNodeId] = useState<string | null>(null);
  const [drawerLoading, setDrawerLoading] = useState<boolean>(false);
  const [drawerError, setDrawerError] = useState<string | null>(null);
  const [drawerNote, setDrawerNote] = useState<InspectPayload | null>(null);
  const [drawerPdf, setDrawerPdf] = useState<PdfViewPayload | null>(null);
  const [gapTitle, setGapTitle] = useState<string>("");
  const [gapCitation, setGapCitation] = useState<string>("");
  const [gapSubmitting, setGapSubmitting] = useState<boolean>(false);

  const layout = useMemo(() => buildWorldLayout(data), [data]);
  const pal = useMemo(() => getPalette(isDark), [isDark]);
  const terrainCanvas = useMemo(() => buildTerrainCanvas(layout, pal), [layout, pal]);

  // Center camera on focusSlug or world center on mount
  const resetCamera = useCallback(
    (targetSlug?: string) => {
      const target = targetSlug
        ? layout.landmarks.find(
            (lm) =>
              lm.node.slug === targetSlug ||
              lm.node.id === targetSlug ||
              lm.node.path === targetSlug,
          )
        : undefined;
      if (target) {
        camRef.current = { x: target.wx, y: target.wy, zoom: 1.65 };
        setZoom(1.65);
        setSelectedId(target.node.id);
      } else {
        camRef.current = { x: 0, y: 0, zoom: 1.35 };
        setZoom(1.35);
      }
    },
    [layout],
  );

  useEffect(() => {
    resetCamera(focusSlug);
  }, [focusSlug, resetCamera]);

  // Animation tick (flags, fog drift, birth sparkles)
  const tickRef = useRef<number>(0);
  useEffect(() => {
    const id = window.setInterval(() => {
      tickRef.current = (tickRef.current + 1) % 6000;
    }, 340);
    return () => window.clearInterval(id);
  }, []);

  const activeMember = hoveredMemberId ?? filterMemberId;

  const visibleLandmarks = useMemo(
    () =>
      layout.landmarks.filter((lm) => !isReplaying || lm.bornDate <= activeReplayDate),
    [layout.landmarks, isReplaying, activeReplayDate],
  );

  const visibleCountStats = useMemo(() => {
    let buildings = 0;
    let fogs = 0;
    for (const lm of visibleLandmarks) {
      if (lm.node.kind === "gap") fogs += 1;
      else if (lm.node.kind === "concept" || lm.node.kind === "book") buildings += 1;
    }
    return { buildings, fogs };
  }, [visibleLandmarks]);

  // Canvas render loop
  useEffect(() => {
    let raf = 0;
    const render = () => {
      const canvas = canvasRef.current;
      const wrap = containerRef.current;
      if (canvas && wrap) {
        const rect = wrap.getBoundingClientRect();
        const dpr = Math.min(2, window.devicePixelRatio || 1);
        const w = Math.max(320, Math.floor(rect.width));
        const h = Math.max(240, Math.floor(rect.height));
        if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
          canvas.width = Math.floor(w * dpr);
          canvas.height = Math.floor(h * dpr);
        }
        const ctx = canvas.getContext("2d");
        if (ctx) {
          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
          ctx.imageSmoothingEnabled = false;
          ctx.fillStyle = pal.deepSea;
          ctx.fillRect(0, 0, w, h);

          const cam = camRef.current;
          ctx.save();
          ctx.translate(Math.round(w / 2), Math.round(h / 2));
          ctx.scale(cam.zoom, cam.zoom);

          const originX = layout.minTx * TILE;
          const originY = layout.minTy * TILE;
          const terrainOffsetX = Math.round(originX - cam.x);
          const terrainOffsetY = Math.round(originY - cam.y);
          ctx.drawImage(terrainCanvas, terrainOffsetX, terrainOffsetY);

          // Draw stone roads & bridges for edges whose endpoints are both visible
          const visibleSet = new Set(visibleLandmarks.map((l) => l.node.id));
          for (const e of data.graph?.edges ?? []) {
            if (!visibleSet.has(e.source) || !visibleSet.has(e.target)) continue;
            const s = layout.byId[e.source];
            const t = layout.byId[e.target];
            if (!s || !t) continue;
            const memberDim =
              Boolean(activeMember) &&
              !s.node.contributors.includes(activeMember!) &&
              !t.node.contributors.includes(activeMember!);
            ctx.save();
            ctx.globalAlpha = memberDim ? 0.2 : 0.92;
            drawPixelRoad(
              ctx,
              layout,
              pal,
              s.wx,
              s.wy,
              t.wx,
              t.wy,
              e.kind,
              cam.x,
              cam.y,
            );
            ctx.restore();
          }

          // Depth sort landmarks by wy so southern sprites overlap northern ones naturally
          const sortedVisible = [...visibleLandmarks].sort((a, b) => a.wy - b.wy);
          const tick = tickRef.current;
          for (const lm of sortedVisible) {
            const sx = Math.round(lm.wx - cam.x);
            const sy = Math.round(lm.wy - cam.y);
            const dimmed = Boolean(
              activeMember && !lm.node.contributors.includes(activeMember),
            );
            drawLandmarkSprite(
              ctx,
              lm,
              sx,
              sy,
              pal,
              memberMap,
              isDark,
              tick,
              lm.node.id === (drawerNodeId ?? selectedId),
              lm.node.id === hoveredId,
              dimmed,
              isReplaying && lm.bornDate === activeReplayDate,
            );
          }

          ctx.restore();
        }
      }
      raf = window.requestAnimationFrame(render);
    };
    raf = window.requestAnimationFrame(render);
    return () => window.cancelAnimationFrame(raf);
  }, [
    layout,
    terrainCanvas,
    pal,
    data.graph?.edges,
    visibleLandmarks,
    activeMember,
    memberMap,
    isDark,
    selectedId,
    drawerNodeId,
    hoveredId,
    isReplaying,
    activeReplayDate,
  ]);

  const hitTest = useCallback(
    (clientX: number, clientY: number): PlacedLandmark | null => {
      const wrap = containerRef.current;
      if (!wrap) return null;
      const rect = wrap.getBoundingClientRect();
      const cam = camRef.current;
      const worldX = (clientX - rect.left - rect.width / 2) / cam.zoom + cam.x;
      const worldY = (clientY - rect.top - rect.height / 2) / cam.zoom + cam.y;
      let best: PlacedLandmark | null = null;
      let bestDist = 26;
      for (const lm of visibleLandmarks) {
        const d = Math.hypot(worldX - lm.wx, worldY - lm.wy);
        if (d < bestDist) {
          bestDist = d;
          best = lm;
        }
      }
      return best;
    },
    [visibleLandmarks],
  );

  const openLandmarkDrawer = useCallback(
    async (lm: PlacedLandmark) => {
      setSelectedId(lm.node.id);
      setDrawerNodeId(lm.node.id);
      setDrawerError(null);
      setDrawerNote(null);
      setDrawerPdf(null);

      if (lm.node.kind === "gap") {
        const slug = lm.node.slug ?? lm.node.label;
        setGapTitle(`补充概念页：${slug}`);
        setGapCitation("");
        return;
      }

      if (lm.node.kind === "concept" && lm.node.path && onLoadNote) {
        setDrawerLoading(true);
        try {
          const note = await onLoadNote(lm.node.path);
          setDrawerNote(note);
        } catch (e) {
          setDrawerError(e instanceof Error ? e.message : String(e));
        } finally {
          setDrawerLoading(false);
        }
      } else if (lm.node.kind === "book" && onLoadPdf) {
        const slug = lm.node.slug ?? lm.node.id.replace(/^book:/, "");
        setDrawerLoading(true);
        try {
          const pdf = await onLoadPdf(slug);
          setDrawerPdf(pdf);
        } catch (e) {
          setDrawerError(e instanceof Error ? e.message : String(e));
        } finally {
          setDrawerLoading(false);
        }
      }
    },
    [onLoadNote, onLoadPdf],
  );

  const handleLoadNoteInDrawer = useCallback(
    async (path: string) => {
      if (!onLoadNote) return;
      setDrawerLoading(true);
      setDrawerError(null);
      setDrawerPdf(null);
      try {
        const note = await onLoadNote(path);
        setDrawerNote(note);
      } catch (e) {
        setDrawerError(e instanceof Error ? e.message : String(e));
      } finally {
        setDrawerLoading(false);
      }
    },
    [onLoadNote],
  );

  const handleLoadPdfInDrawer = useCallback(
    async (bookSlug: string, page?: number) => {
      if (!onLoadPdf) return;
      setDrawerLoading(true);
      setDrawerError(null);
      setDrawerNote(null);
      try {
        const pdf = await onLoadPdf(bookSlug, page);
        setDrawerPdf(pdf);
      } catch (e) {
        setDrawerError(e instanceof Error ? e.message : String(e));
      } finally {
        setDrawerLoading(false);
      }
    },
    [onLoadPdf],
  );

  const drawerLandmark = drawerNodeId ? layout.byId[drawerNodeId] : undefined;
  const hoveredLandmark = hoveredId ? layout.byId[hoveredId] : undefined;

  const citingConceptsForGap = useMemo(() => {
    if (!drawerLandmark || drawerLandmark.node.kind !== "gap") return [];
    const gid = drawerLandmark.node.id;
    return (data.graph?.edges ?? [])
      .filter((e) => e.target === gid || e.source === gid)
      .map((e) => (e.target === gid ? layout.byId[e.source] : layout.byId[e.target]))
      .filter((lm): lm is PlacedLandmark => Boolean(lm && lm.node.kind === "concept"));
  }, [drawerLandmark, data.graph?.edges, layout.byId]);

  const matchingBounty: BountyEntry | undefined = useMemo(() => {
    if (!drawerLandmark || drawerLandmark.node.kind !== "bounty") return undefined;
    const bid = drawerLandmark.node.slug ?? drawerLandmark.node.id.replace(/^bounty:/, "");
    return (data.bounties ?? []).find((b) => b.id === bid);
  }, [drawerLandmark, data.bounties]);

  return (
    <div
      ref={containerRef}
      className="relative h-screen w-screen overflow-hidden bg-background text-foreground select-none"
    >
      <canvas
        ref={canvasRef}
        className="block h-full w-full cursor-grab active:cursor-grabbing"
        onPointerDown={(e) => {
          dragRef.current = {
            active: true,
            startX: e.clientX,
            startY: e.clientY,
            camX: camRef.current.x,
            camY: camRef.current.y,
            moved: false,
          };
          (e.target as HTMLElement).setPointerCapture?.(e.pointerId);
        }}
        onPointerMove={(e) => {
          if (dragRef.current.active) {
            const dx = e.clientX - dragRef.current.startX;
            const dy = e.clientY - dragRef.current.startY;
            if (Math.hypot(dx, dy) > 4) {
              dragRef.current.moved = true;
            }
            camRef.current.x = dragRef.current.camX - dx / camRef.current.zoom;
            camRef.current.y = dragRef.current.camY - dy / camRef.current.zoom;
            setHoveredId(null);
            return;
          }
          const hit = hitTest(e.clientX, e.clientY);
          setHoveredId(hit?.node.id ?? null);
          if (hit && containerRef.current) {
            const rect = containerRef.current.getBoundingClientRect();
            setHoverScreen({
              x: e.clientX - rect.left,
              y: e.clientY - rect.top,
            });
          } else {
            setHoverScreen(null);
          }
        }}
        onPointerUp={(e) => {
          const wasMoved = dragRef.current.moved;
          dragRef.current.active = false;
          if (!wasMoved) {
            const hit = hitTest(e.clientX, e.clientY);
            if (hit) {
              void openLandmarkDrawer(hit);
            } else {
              setSelectedId(null);
            }
          }
        }}
        onWheel={(e) => {
          e.preventDefault();
          const factor = e.deltaY < 0 ? 1.12 : 0.89;
          const nextZoom = Math.max(0.75, Math.min(3.0, Number((camRef.current.zoom * factor).toFixed(2))));
          camRef.current.zoom = nextZoom;
          setZoom(nextZoom);
        }}
      />

      {/* Top-Left HUD: Member filters */}
      <div className="pointer-events-none absolute top-3 left-3 z-20 flex flex-wrap items-center gap-1.5">
        <div className="pointer-events-auto flex flex-wrap items-center gap-1.5 rounded-xl bg-background/85 px-2.5 py-1.5 shadow-sm backdrop-blur-xs">
          <button
            type="button"
            onClick={() => setFilterMemberId(null)}
            onMouseEnter={() => setHoveredMemberId(null)}
            className={cn(
              "cursor-pointer rounded-full px-2 py-0.5 text-[11px] font-medium transition-colors",
              filterMemberId === null
                ? "bg-primary text-primary-foreground"
                : "text-muted-foreground hover:bg-muted hover:text-foreground",
            )}
          >
            全部
          </button>
          {(data.members || []).map((m) => {
            const active = filterMemberId === m.id;
            const col = isDark ? m.dark_color : m.light_color;
            return (
              <button
                key={m.id}
                type="button"
                onClick={() => setFilterMemberId(active ? null : m.id)}
                onMouseEnter={() => setHoveredMemberId(m.id)}
                onMouseLeave={() => setHoveredMemberId(null)}
                className={cn(
                  "inline-flex cursor-pointer items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium transition-colors",
                  active
                    ? "bg-primary text-primary-foreground"
                    : "text-foreground/85 hover:bg-muted",
                )}
              >
                <span className="size-2 rounded-full" style={{ background: col }} />
                <span>{m.display_name}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Top-Right HUD: Camera zoom + back to board */}
      <div className="absolute top-3 right-3 z-20 flex items-center gap-1.5 rounded-xl bg-background/85 px-2 py-1.5 shadow-sm backdrop-blur-xs">
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="缩小"
          onClick={() => {
            const nz = Math.max(0.75, Number((camRef.current.zoom - 0.25).toFixed(2)));
            camRef.current.zoom = nz;
            setZoom(nz);
          }}
        >
          <Minus className="size-3.5" />
        </Button>
        <span className="w-10 text-center font-mono text-[10px] text-muted-foreground tabular-nums">
          {Math.round(zoom * 100)}%
        </span>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="放大"
          onClick={() => {
            const nz = Math.min(3.0, Number((camRef.current.zoom + 0.25).toFixed(2)));
            camRef.current.zoom = nz;
            setZoom(nz);
          }}
        >
          <Plus className="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="重置视角"
          onClick={() => resetCamera()}
        >
          <Maximize2 className="size-3.5" />
        </Button>
        <Button
          variant="secondary"
          size="xs"
          className="ml-1 h-7 gap-1 px-2.5 text-xs"
          onClick={onExitExplore}
        >
          <ArrowLeft className="size-3.5" />
          切回看板
        </Button>
      </div>

      {/* Hover nameplate tooltip */}
      {hoveredLandmark && hoverScreen && (
        <div
          style={{ left: hoverScreen.x, top: Math.max(54, hoverScreen.y - 24) }}
          className="pointer-events-none fixed z-30 flex max-w-[240px] -translate-x-1/2 -translate-y-full items-center gap-1.5 rounded-lg bg-popover/95 px-2.5 py-1.5 text-xs font-medium text-popover-foreground shadow-md backdrop-blur-xs"
        >
          <div className="flex shrink-0 items-center gap-0.5">
            {hoveredLandmark.node.contributors.map((cid) => {
              const m = memberMap[cid];
              if (!m) return null;
              return (
                <span
                  key={cid}
                  className="size-2 rounded-full"
                  style={{ background: isDark ? m.dark_color : m.light_color }}
                />
              );
            })}
          </div>
          <span className="truncate">
            {hoveredLandmark.node.kind === "gap"
              ? `迷雾废墟 · ${hoveredLandmark.node.label}`
              : hoveredLandmark.node.label}
          </span>
        </div>
      )}

      {/* Bottom-Center HUD: 文明建造史 Timeline Replay */}
      <div className="pointer-events-none absolute right-3 bottom-3 left-3 z-20 flex justify-center">
        <div className="pointer-events-auto flex w-full max-w-xl items-center gap-3 rounded-xl bg-background/88 px-3 py-2 shadow-sm backdrop-blur-xs">
          <Button
            variant="secondary"
            size="icon-xs"
            aria-label={playing ? "暂停回放" : "播放文明建造史"}
            onClick={() => {
              if (!playing && replayIdx >= timelineDates.length - 1) {
                setReplayIdx(0);
              }
              setPlaying((p) => !p);
            }}
          >
            {playing ? <Pause className="size-3.5" /> : <Play className="size-3.5" />}
          </Button>
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <div className="flex items-center justify-between text-[11px]">
              <span className="flex items-center gap-1.5 font-medium">
                <Compass className="size-3 text-muted-foreground" />
                <span>文明建造史</span>
                <span className="font-mono text-muted-foreground">
                  {activeReplayDate}
                </span>
              </span>
              <span className="font-mono text-[10px] text-muted-foreground tabular-nums">
                已建 {visibleCountStats.buildings} 座 · 迷雾 {visibleCountStats.fogs} 处
              </span>
            </div>
            <input
              type="range"
              min={0}
              max={Math.max(0, timelineDates.length - 1)}
              value={replayIdx}
              onChange={(e) => {
                setPlaying(false);
                setReplayIdx(Number(e.target.value));
              }}
              className="h-1.5 w-full cursor-pointer accent-primary"
            />
          </div>
        </div>
      </div>

      {/* Right-Side Slide-Over Drawer (stays in Explore Mode!) */}
      {drawerLandmark && (
        <aside className="absolute top-3 right-3 bottom-3 z-30 flex w-[calc(100%-24px)] max-w-md flex-col overflow-hidden rounded-2xl bg-background/95 shadow-xl backdrop-blur-md">
          <div className="flex items-center justify-between gap-2 px-4 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <Badge variant="secondary" className="shrink-0 font-mono text-[10px]">
                {drawerLandmark.node.kind === "book"
                  ? "古书塔"
                  : drawerLandmark.node.kind === "gap"
                    ? "迷雾废墟"
                    : drawerLandmark.node.kind === "bounty"
                      ? "悬赏告示"
                      : "概念建筑"}
              </Badge>
              <span className="truncate text-sm font-semibold">
                {drawerLandmark.node.label}
              </span>
            </div>
            <div className="flex shrink-0 items-center gap-1">
              {onAttachContext && (
                <Button
                  variant="ghost"
                  size="xs"
                  className="h-7 gap-1 px-2 text-[11px]"
                  onClick={() =>
                    onAttachContext(
                      drawerLandmark.node.label,
                      drawerLandmark.node.kind === "gap"
                        ? `CoLib 迷雾缺口：\`${drawerLandmark.node.slug ?? drawerLandmark.node.label}\``
                        : `CoLib 地标：${drawerLandmark.node.label}${drawerLandmark.node.path ? ` (\`${drawerLandmark.node.path}\`)` : ""}`,
                    )
                  }
                >
                  <Sparkles className="size-3" />
                  挂上下文
                </Button>
              )}
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label="关闭抽屉"
                onClick={() => {
                  setDrawerNodeId(null);
                  setDrawerNote(null);
                  setDrawerPdf(null);
                }}
              >
                <X className="size-4" />
              </Button>
            </div>
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto px-3.5 pb-4">
            {drawerLoading && (
              <div className="flex items-center justify-center gap-2 py-12 text-xs text-muted-foreground">
                <Loader2 className="size-4 animate-spin" />
                <span>正在加载详情…</span>
              </div>
            )}

            {drawerError && (
              <div className="rounded-lg bg-destructive/10 px-3 py-2 text-xs text-destructive">
                {drawerError}
              </div>
            )}

            {!drawerLoading && drawerNote && (
              <NoteCompareView
                payload={drawerNote}
                isDark={isDark}
                canGoBack={false}
                onBack={() => setDrawerNodeId(null)}
                onSelectRelated={(path) => void handleLoadNoteInDrawer(path)}
                onOpenPdf={(bookSlug, page) => void handleLoadPdfInDrawer(bookSlug, page)}
                onFetchRaw={onFetchRaw}
              />
            )}

            {!drawerLoading && drawerPdf && onFetchPdfPage && (
              <PdfViewer
                payload={drawerPdf}
                fetchPage={onFetchPdfPage}
                canGoBack={false}
                onBack={() => setDrawerNodeId(null)}
                onDownloadBook={onDownloadBook}
              />
            )}

            {/* Read-only / fallback concept or book info when server tool callbacks aren't present */}
            {!drawerLoading &&
              !drawerNote &&
              !drawerPdf &&
              (drawerLandmark.node.kind === "concept" ||
                drawerLandmark.node.kind === "book") && (
                <div className="space-y-3 rounded-xl bg-card/70 p-3.5 text-xs">
                  <div className="flex flex-wrap items-center gap-1.5">
                    {drawerLandmark.node.contributors.map((cid) => {
                      const m = memberMap[cid];
                      if (!m) return null;
                      return (
                        <Badge key={cid} variant="secondary" className="gap-1.5">
                          <span
                            className="size-2 rounded-full"
                            style={{
                              background: isDark ? m.dark_color : m.light_color,
                            }}
                          />
                          {m.display_name}
                        </Badge>
                      );
                    })}
                    {drawerLandmark.node.created_at && (
                      <span className="font-mono text-[11px] text-muted-foreground">
                        建于 {drawerLandmark.node.created_at}
                      </span>
                    )}
                  </div>
                  {drawerLandmark.node.citation && (
                    <p className="font-mono text-[11px] text-muted-foreground">
                      出处：{drawerLandmark.node.citation}
                    </p>
                  )}
                  {drawerLandmark.node.path && (
                    <p className="font-mono text-[11px] text-muted-foreground">
                      路径：{drawerLandmark.node.path}
                    </p>
                  )}
                  {drawerLandmark.node.kind === "book" && onDownloadBook && (
                    <Button
                      variant="secondary"
                      size="xs"
                      className="gap-1.5"
                      onClick={() =>
                        onDownloadBook(
                          drawerLandmark.node.slug ??
                            drawerLandmark.node.id.replace(/^book:/, ""),
                        )
                      }
                    >
                      <BookOpen className="size-3.5" />
                      下载 PDF
                    </Button>
                  )}
                </div>
              )}

            {/* Fogged gap ruin -> open bounty right here */}
            {drawerLandmark.node.kind === "gap" && (
              <div className="space-y-3 rounded-xl bg-card/75 p-3.5">
                <p className="text-xs leading-relaxed text-muted-foreground">
                  此位置尚未沉淀共享 Wiki 页面（{drawerLandmark.node.meta ?? "待补充"}）。
                  发起悬赏后，待小组补充并提交对应概念页，此处迷雾将自动散开并落成新建筑。
                </p>

                {citingConceptsForGap.length > 0 && (
                  <div className="space-y-1.5">
                    <span className="text-[11px] font-medium text-muted-foreground">
                      引用该缺口的建筑：
                    </span>
                    <div className="flex flex-wrap gap-1.5">
                      {citingConceptsForGap.map((c) => (
                        <Button
                          key={c.node.id}
                          variant="outline"
                          size="xs"
                          className="h-6 px-2 text-[11px]"
                          onClick={() => void openLandmarkDrawer(c)}
                        >
                          {c.node.label}
                        </Button>
                      ))}
                    </div>
                  </div>
                )}

                {onOpenGapBounty && (
                  <div className="space-y-2 pt-1">
                    <div className="text-xs font-semibold">在此废墟发起悬赏</div>
                    <input
                      type="text"
                      value={gapTitle}
                      onChange={(e) => setGapTitle(e.target.value)}
                      placeholder="输入悬赏问题描述"
                      className="w-full rounded-lg bg-muted/65 px-2.5 py-1.5 text-xs outline-none focus:ring-1 focus:ring-ring"
                    />
                    <input
                      type="text"
                      value={gapCitation}
                      onChange={(e) => setGapCitation(e.target.value)}
                      placeholder="可选参考出处（如 《Griffiths 4e》§3.1）"
                      className="w-full rounded-lg bg-muted/65 px-2.5 py-1.5 text-xs outline-none focus:ring-1 focus:ring-ring"
                    />
                    <Button
                      variant="default"
                      size="sm"
                      disabled={gapSubmitting || !gapTitle.trim()}
                      className="w-full gap-1.5 text-xs"
                      onClick={async () => {
                        setGapSubmitting(true);
                        try {
                          await onOpenGapBounty(
                            drawerLandmark.node.slug ?? drawerLandmark.node.label,
                            gapTitle.trim(),
                            gapCitation.trim() || undefined,
                          );
                          setDrawerNodeId(null);
                        } finally {
                          setGapSubmitting(false);
                        }
                      }}
                    >
                      <PlusCircle className="size-3.5" />
                      {gapSubmitting ? "发布中…" : "发布悬赏"}
                    </Button>
                  </div>
                )}
              </div>
            )}

            {/* Bounty signpost */}
            {drawerLandmark.node.kind === "bounty" && (
              <div className="space-y-3 rounded-xl bg-card/75 p-3.5 text-xs">
                <p className="font-medium leading-snug">
                  {matchingBounty?.title ?? drawerLandmark.node.label}
                </p>
                {(matchingBounty?.citation || drawerLandmark.node.citation) && (
                  <p className="font-mono text-[11px] text-muted-foreground">
                    出处：{matchingBounty?.citation || drawerLandmark.node.citation}
                  </p>
                )}
                {onClaimBounty && matchingBounty && matchingBounty.status !== "solved" && (
                  <Button
                    variant="secondary"
                    size="sm"
                    className="w-full text-xs"
                    onClick={() => onClaimBounty(matchingBounty.id)}
                  >
                    接榜解答 {matchingBounty.id}
                  </Button>
                )}
              </div>
            )}
          </div>
        </aside>
      )}
    </div>
  );
}
