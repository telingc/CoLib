import { GRAPH_TOP, type GraphLayout } from "../graphLayout";

export interface Point {
  x: number;
  y: number;
}
export interface Camera extends Point {
  scale: number;
}
export interface Size {
  width: number;
  height: number;
}

export const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

export function project(point: Point, cam: Camera, size: Size) {
  return {
    x: size.width / 2 + (point.x - cam.x) * cam.scale,
    y: size.height / 2 + (point.y - cam.y) * cam.scale,
  };
}

function minimumScale(size: Size, layout: GraphLayout) {
  const overview = Math.min(
    0.77,
    (size.width / layout.width) * 0.77,
    (size.height - 164) / (layout.rowStep * 7 + 48),
  );
  return Math.max(0.55, overview, size.height / 1100);
}

export function limitCamera(cam: Camera, size: Size, layout: GraphLayout): Camera {
  const scale = clamp(cam.scale, minimumScale(size, layout), 5);
  return {
    scale,
    x: clamp(
      cam.x,
      layout.width / 6 - (size.width * 0.1) / scale,
      (layout.width * 5) / 6 + (size.width * 0.1) / scale,
    ),
    y: clamp(
      cam.y,
      GRAPH_TOP - (size.height * 0.1) / scale,
      layout.svgHeight - GRAPH_TOP + (size.height * 0.1) / scale,
    ),
  };
}

export function homeCamera(layout: GraphLayout, size: Size, centerY?: number): Camera {
  const { width, height } = size;
  const span = layout.svgHeight - 2 * GRAPH_TOP;
  const bottomLift = width < 560 && height > 500 ? 36 : 6;
  const usable = Math.max(140, height - 152 - 2 * bottomLift);
  const scale = Math.max(
    minimumScale(size, layout),
    Math.min(2.85, width / (layout.width - 16), usable / (Math.min(span, 7 * layout.rowStep) + 48)),
  );
  const half = Math.min(span / 2, Math.max(0, usable / (2 * scale) - 24));
  return limitCamera(
    {
      x: layout.width / 2,
      y:
        clamp(centerY ?? GRAPH_TOP + half, GRAPH_TOP + half, GRAPH_TOP + span - half) +
        bottomLift / scale,
      scale,
    },
    size,
    layout,
  );
}

export function centered(point: Point, current: Camera, size: Size) {
  return {
    x: point.x,
    y: point.y,
    scale: Math.max(current.scale, Math.min(size.width / 200, 2.32)),
  };
}

export function boardCamera(
  layout: GraphLayout,
  size: Size,
  panel: HTMLElement | null,
  selected: string | null,
) {
  const y =
    panel?.scrollTop && panel.clientHeight ? panel.scrollTop + panel.clientHeight / 2 : undefined;
  const home = homeCamera(layout, size, y);
  const point = selected && layout.positioned[selected];
  return point ? centered(point, home, size) : home;
}

// A one-finger pan, cursor zoom and two-finger pinch all keep a single
// logical point pinned to the pointer (or to the moving pinch midpoint).
export function gesture(
  cam: Camera,
  start: Point,
  end: Point,
  factor: number,
  size: Size,
  layout: GraphLayout,
): Camera {
  const { scale } = limitCamera({ ...cam, scale: cam.scale * factor }, size, layout);
  return limitCamera(
    {
      x: cam.x + (start.x - size.width / 2) / cam.scale - (end.x - size.width / 2) / scale,
      y: cam.y + (start.y - size.height / 2) / cam.scale - (end.y - size.height / 2) / scale,
      scale,
    },
    size,
    layout,
  );
}

export function inView(layout: GraphLayout, cam: Camera, size: Size, visible: Set<string> | null) {
  const half = size.height / (2 * cam.scale) + 48;
  const start = Math.max(0, Math.floor((cam.y - half - GRAPH_TOP) / layout.rowStep));
  const end = Math.ceil((cam.y + half - GRAPH_TOP) / layout.rowStep) + 1;
  return layout.rows
    .slice(start, end)
    .filter(
      (p) =>
        (!visible || visible.has(p.node.id)) &&
        Math.abs(p.x - cam.x) < size.width / (2 * cam.scale) + 86,
    );
}
