import { type GraphLayout, type PositionedNode } from "../graphLayout";
import { building, type Art } from "./art";
import { inView, type Camera, type Size, type Point } from "./camera";
import { roadNetwork, type Road } from "./network";
import { paintJunction, roadPainter } from "./roads";
import { ROAD_PAD } from "./trails";
import { createTerrain, ocean } from "./terrain";

interface Frame {
  camera: Camera;
  size: Size;
  focus: string | null;
  neighbors: Set<string> | null;
  pulse?: SVGPathElement | null;
  member: string | null;
}

export function emphasis(
  point: PositionedNode,
  { focus, member, neighbors }: Pick<Frame, "focus" | "member" | "neighbors">,
) {
  if (focus === point.node.id) return 1;
  if (member && !point.node.contributors.includes(member)) return 0.33;
  if (neighbors && !neighbors.has(point.node.id)) return 0.64;
  return 1;
}

export function landmarkExtent(key: string) {
  if (key === "ruin") return { w: 32, h: 22 };
  if (key.startsWith("castle")) return { w: 46, h: 32 };
  if (key.startsWith("tower")) return { w: 22, h: 35 };
  return { w: key === "lodge" ? 24 : 21, h: 29 };
}

const verticalGutter = (height: number) => Math.min(164, Math.round(height * 0.2));

function createPainter(layout: GraphLayout, dark: boolean, art: Art) {
  const terrain = createTerrain(layout, dark, art);
  const water = ocean(dark);
  const drawRoads = roadPainter(dark, terrain);
  const network = roadNetwork(layout);
  const buildings = layout.rows.map((point) => building(layout, point));

  // Render one pixel per graph unit, including roads, cliffs and landmarks.
  // Zoom and device scale are applied exactly once to the composite. Labels
  // stay sharp at native DOM resolution. The integer origin also means a
  // repaint during a pan cannot shift individual stones by half a pixel.
  const snapshots = new WeakMap<HTMLCanvasElement, Frame & { left: number; top: number }>();

  function paint(canvas: HTMLCanvasElement, frame: Frame) {
    const { camera, size } = frame;
    const { scale } = camera;
    const { pulse } = frame;
    if (pulse)
      pulse.setAttribute(
        "transform",
        "translate(" +
          (size.width / 2 - camera.x * scale) +
          " " +
          (size.height / 2 - camera.y * scale) +
          ") scale(" +
          scale +
          ")",
      );
    const last = snapshots.get(canvas);
    const place = (x: number, y: number, factor: number) => {
      canvas.style.transform = `translate3d(${x}px,${y}px,0) scale(${factor})`;
    };
    const detail = scale >= 0.9;
    if (
      last &&
      last.size === size &&
      last.focus === frame.focus &&
      last.member === frame.member &&
      last.camera.scale >= 0.9 === detail
    ) {
      const tx = size.width / 2 + (last.left - camera.x) * scale;
      const ty = size.height / 2 + (last.top - camera.y) * scale;
      if (
        tx <= 0 &&
        ty <= 0 &&
        tx + canvas.width * scale >= size.width &&
        ty + canvas.height * scale >= size.height
      ) {
        place(tx, ty, scale / last.camera.scale);
        return;
      }
    }
    const padX = Math.min(144, Math.round(size.width * 0.15));
    const padY = verticalGutter(size.height);
    const width = size.width + padX * 2,
      height = size.height + padY * 2;
    const left = Math.floor(camera.x - width / (2 * scale));
    const top = Math.floor(camera.y - height / (2 * scale));
    const w = Math.ceil(width / scale) + 1,
      h = Math.ceil(height / scale) + 1;
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    canvas.style.width = w * scale + "px";
    canvas.style.height = h * scale + "px";
    place(
      size.width / 2 + (left - camera.x) * scale,
      size.height / 2 + (top - camera.y) * scale,
      1,
    );
    const { focus, member } = frame;
    const points = inView(layout, camera, { width, height });
    const ctx = canvas.getContext("2d", { alpha: false, willReadFrequently: true })!;
    ctx.setTransform(1, 0, 0, 1, -left, -top);
    const bottom = top + h;
    ctx.imageSmoothingEnabled = false;
    ctx.fillStyle = water;
    ctx.fillRect(left, top, w, h);
    terrain.draw(ctx, top, bottom);
    snapshots.set(canvas, { ...frame, left, top });
    const ordinary: { route: Road; alpha: number }[] = [];
    const active: typeof ordinary = [];
    const highlighted = focus && network.active(focus, detail);
    const gates = new Map<Point, { count: number; alpha: number; active: boolean }>();
    const join = (point: Point, alpha: number, active: boolean) => {
      const gate = gates.get(point);
      if (gate) {
        gate.count++;
        gate.alpha = Math.max(gate.alpha, alpha);
        gate.active ||= active;
      } else gates.set(point, { count: 1, alpha, active });
    };
    for (const road of network.visible(top - ROAD_PAD, bottom + ROAD_PAD, detail, focus)) {
      const { from, to } = road;
      const onRoute = !!highlighted && highlighted.has(road);
      const muted =
        member &&
        (road.members
          ? !road.members.has(member)
          : !from.node.contributors.includes(member) && !to.node.contributors.includes(member));
      const alpha = onRoute ? 1 : muted ? 0.26 : focus ? 0.39 : road.shortcut ? 0.8 : 1;
      (onRoute ? active : ordinary).push({ route: road, alpha });
      if (road.segment) {
        const { start, end, spur } = road.segment;
        if (!spur) join(terrain.trails.junction(start), alpha, onRoute);
        join(terrain.trails.junction(end), alpha, onRoute);
      }
    }
    ctx.globalAlpha = 1;
    const trace: string[] | undefined =
      pulse && !matchMedia("(prefers-reduced-motion: reduce)").matches ? [] : undefined;
    drawRoads(ctx, ordinary, false);
    drawRoads(ctx, active, true, trace);
    for (const [point, gate] of gates) {
      if (gate.count < 3) continue;
      ctx.globalAlpha = gate.alpha;
      paintJunction(ctx, point, terrain.surface, dark, gate.active);
    }
    ctx.globalAlpha = 1;
    if (pulse) pulse.setAttribute("d", trace?.join("") ?? "");

    for (const p of points) {
      const key = buildings[p.row];
      const sprite = art[key];
      const { w: sw, h: sh } = landmarkExtent(key);
      const active = p.node.id === focus;
      ctx.globalAlpha = emphasis(p, frame);
      if (sprite && key !== "ruin") {
        if (dark) {
          const lamp = ctx.createRadialGradient(p.x, p.y + 7, 2, p.x, p.y + 7, 30);
          lamp.addColorStop(0, "#ffc657af");
          lamp.addColorStop(0.55, "#ffaa4733");
          lamp.addColorStop(1, "#fca55600");
          ctx.fillStyle = lamp;
          ctx.fillRect(p.x - 30, p.y - 23, 60, 60);
        }
        // A signpost marks major junctions, away from the nameplate.
        if (
          art.sign &&
          (layout.adjacency[p.node.id]?.length ?? 0) >= 3 &&
          (key.startsWith("castle") || key.startsWith("tower"))
        ) {
          const x = p.x + (p.col === 2 ? 1 : -1) * (sw / 2 + 7);
          art.sign.draw(ctx, x - 4.5, p.y - 4, 9, 14);
        }
      }
      ctx.beginPath();
      ctx.ellipse(p.x, p.y + sh * 0.36, sw * 0.59, sh * 0.23, 0, 0, Math.PI * 2);
      const linked = frame.neighbors?.has(p.node.id);
      ctx.fillStyle = active
        ? "#ffe686df"
        : linked
          ? "#ffef9799"
          : dark
            ? "#07152988"
            : "#283a3e40";
      ctx.fill();
      if (active || linked) {
        ctx.lineWidth = active ? 1.8 : 1.1;
        ctx.strokeStyle = "#fffedc";
        ctx.stroke();
      }
      if (sprite) {
        sprite.draw(ctx, p.x - sw / 2, p.y - sh / 2, sw, sh);
        if (dark && key !== "ruin") {
          const x = key.startsWith("castle") ? 4.5 : 3.5;
          ctx.fillStyle = "#ffe58e";
          ctx.fillRect(p.x - x - 0.5, p.y + sh * 0.26, 1, 1.5);
          ctx.fillRect(p.x + x - 0.5, p.y + sh * 0.26, 1, 1.5);
        }
      } else {
        ctx.beginPath();
        ctx.arc(p.x, p.y, 8, 0, Math.PI * 2);
        ctx.fillStyle = key === "ruin" ? "#e9a85b" : "#184452";
        ctx.fill();
        ctx.strokeStyle = "white";
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }
    }
    ctx.globalAlpha = 1;
  }

  function prepare(camera: Camera, size: Size) {
    const radius = (size.height / 2 + verticalGutter(size.height)) / camera.scale;
    return terrain.prepare(camera.y - radius, camera.y + radius);
  }
  return { paint, buildings, prepare, pause: terrain.pause };
}

// Reopening the same board can reuse its strips and paths. Only one theme is
// retained, and a fresh dashboard releases its previous layout and bitmap cache.
const scenes = new WeakMap<
  GraphLayout,
  { dark: boolean; painter: ReturnType<typeof createPainter> }
>();
export function getPainter(layout: GraphLayout, dark: boolean, art: Art) {
  const scene = scenes.get(layout);
  if (scene && scene.dark === dark) return scene.painter;
  const painter = createPainter(layout, dark, art);
  scenes.set(layout, { dark, painter });
  return painter;
}
