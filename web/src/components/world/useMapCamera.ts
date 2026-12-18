import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { verticalShift, type GraphLayout } from "@/lib/graphLayout";
import {
  centered,
  gesture,
  homeCamera,
  limitCamera,
  type Camera,
  type Point,
  type Size,
} from "@/lib/world/camera";
import { reducedMotion } from "@/lib/world/transition";

type Pointer = React.PointerEvent<HTMLDivElement>;

function centroid(pointers: Map<number, Point>) {
  const [a, b] = pointers.values();
  if (!b) return { x: a.x, y: a.y, distance: 1 };
  return {
    x: (a.x + b.x) / 2,
    y: (a.y + b.y) / 2,
    distance: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)),
  };
}

export function useMapCamera(
  layout: GraphLayout,
  size: Size,
  initial: Camera,
  selected: string | null,
  stage: React.RefObject<HTMLDivElement | null>,
  onTap: (id: string | null) => void,
  onMove: () => void,
) {
  const [camera, setCamera] = useState<Camera>(initial);
  const current = useRef(camera);
  const frame = useRef(0);
  const direct = useRef(false);
  const zoomGoal = useRef<{ from: Camera; to: Camera; start: number } | null>(null);
  const pointers = useRef(new Map<number, Point>());
  const press = useRef<{ id: string | null; start: Point } | null>(null);
  const tap = useRef<{ id: string | null } | null>(null);
  const previous = useRef({ layout, size });

  const stop = useCallback(() => {
    if (frame.current) cancelAnimationFrame(frame.current);
    frame.current = 0;
    direct.current = false;
    zoomGoal.current = null;
  }, []);
  useLayoutEffect(() => stop, [stop]);

  const move = useCallback(
    (destination: Camera, animate = true, zooming = false) => {
      const from = current.current;
      const to = limitCamera(destination, size, layout);
      if (!frame.current && from.x === to.x && from.y === to.y && from.scale === to.scale) return;
      // Long jumps skip intermediate chunks. Do not build an entire vault on
      // the way to a search result hundreds of screens away.
      if (!animate || reducedMotion() || Math.abs(to.y - from.y) * from.scale > size.height * 1.4) {
        // Consume all pointer samples, but post just one render per frame.
        // Repeated cancel/reschedule can starve paints on fast trackpads.
        if (!direct.current) stop();
        current.current = to;
        if (direct.current) return;
        direct.current = true;
        frame.current = requestAnimationFrame(() => {
          frame.current = 0;
          direct.current = false;
          setCamera(current.current);
        });
        return;
      }
      const start = performance.now();
      if (zooming && zoomGoal.current) {
        // A burst of wheel deltas or repeated button presses changes the
        // destination. Keep the scheduled frame and accumulate every step.
        zoomGoal.current = { from, to, start: start - 8 };
        return;
      }
      stop();
      const pan = { from, to, start };
      if (zooming) zoomGoal.current = pan;
      const step = (time: number) => {
        const { from, to, start } = zoomGoal.current ?? pan;
        const t = Math.min(1, Math.max(0, (time - start) / (zooming ? 138 : 214)));
        const k = 1 - (1 - t) ** 3;
        // Interpolating the world-space viewport width (1 / scale) keeps
        // the exact point under the cursor pinned throughout the movement.
        current.current =
          t === 1
            ? to
            : {
                x: from.x + (to.x - from.x) * k,
                y: from.y + (to.y - from.y) * k,
                scale: 1 / ((1 - k) / from.scale + k / to.scale),
              };
        if (t === 1) zoomGoal.current = null;
        setCamera(current.current);
        frame.current = t < 1 ? requestAnimationFrame(step) : 0;
      };
      frame.current = requestAnimationFrame(step);
    },
    [layout, size, stop],
  );

  useLayoutEffect(() => {
    const prev = previous.current;
    previous.current = { layout, size };
    if (
      prev.size.width === size.width &&
      prev.size.height === size.height &&
      prev.layout === layout
    )
      return;
    const point = selected && layout.positioned[selected];
    const old = current.current;
    if (prev.size.width === size.width && prev.size.height === size.height) {
      // A background sync isn't a resize or a request to center the selected
      // building. Keep a manually zoomed and panned camera in place.
      const home = homeCamera(prev.layout, prev.size);
      const atTop = !selected && old.x === home.x && old.y === home.y && old.scale === home.scale;
      stop();
      current.current = atTop
        ? homeCamera(layout, size)
        : limitCamera(
            { ...old, y: old.y + verticalShift(prev.layout, layout, old.y) },
            size,
            layout,
          );
      setCamera(current.current);
      return;
    }
    const oldHome = homeCamera(prev.layout, prev.size, old.y);
    const home = homeCamera(layout, size, (old.y * layout.rowStep) / prev.layout.rowStep);
    const next = point
      ? centered(point, home, size)
      : {
          ...home,
          scale: (home.scale * old.scale) / oldHome.scale,
          x: (old.x * layout.width) / prev.layout.width,
        };
    stop();
    current.current = limitCamera(next, size, layout);
    setCamera(current.current);
  }, [layout, size, selected, stop]);

  const zoom = useCallback(
    (factor: number, cursor?: Point, smooth = true) => {
      onMove();
      const anchor = cursor ?? { x: size.width / 2, y: size.height / 2 };
      const base = zoomGoal.current?.to ?? current.current;
      move(gesture(base, anchor, anchor, factor, size, layout), smooth, true);
    },
    [size, layout, move, onMove],
  );

  useLayoutEffect(() => {
    const el = stage.current;
    if (!el) return;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      if (!event.deltaY) return;
      const delta =
        event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? size.height : 1);
      const detent = !event.ctrlKey && (event.deltaMode !== 0 || Math.abs(delta) >= 90);
      zoom(
        Math.exp(-Math.max(-200, Math.min(200, delta)) * 0.0017),
        {
          x: event.clientX,
          y: event.clientY,
        },
        detent,
      );
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [zoom, stage, size.height]);

  const cancel = (event: Pointer) => {
    if (!pointers.current.delete(event.pointerId)) return;
    press.current = null;
    if (!pointers.current.size) delete event.currentTarget.dataset.dragging;
  };
  const bindings = {
    onPointerDown(event: Pointer) {
      tap.current = null;
      if (event.button !== 0 || pointers.current.size >= 2) return;
      if (direct.current) setCamera(current.current);
      stop();
      event.currentTarget.setPointerCapture(event.pointerId);
      const start = { x: event.clientX, y: event.clientY };
      pointers.current.set(event.pointerId, start);
      if (pointers.current.size === 2) onMove();
      const label = (event.target as Element).closest<HTMLElement>("[data-world-id]");
      press.current =
        pointers.current.size === 1 ? { id: label?.dataset.worldId ?? null, start } : null;
    },
    onPointerMove(event: Pointer) {
      const active = pointers.current;
      if (!active.has(event.pointerId)) return;
      const next = { x: event.clientX, y: event.clientY };
      if (press.current) {
        const { start } = press.current;
        if (Math.hypot(next.x - start.x, next.y - start.y) < 5) return;
        press.current = null;
        event.currentTarget.dataset.dragging = "true";
        onMove();
      }
      const from = centroid(active);
      active.set(event.pointerId, next);
      const to = centroid(active);
      move(gesture(current.current, from, to, to.distance / from.distance, size, layout), false);
    },
    onPointerUp(event: Pointer) {
      const click = press.current;
      if (!pointers.current.has(event.pointerId)) return;
      cancel(event);
      // Opening on pointerup lets a synthetic touch click hit a newly
      // mounted drawer (including Publish). Consume the click here first.
      tap.current = click;
    },
    onClick(event: React.MouseEvent<HTMLDivElement>) {
      const hit = tap.current;
      tap.current = null;
      if (hit && event.detail > 0) onTap(hit.id);
    },
    onPointerCancel: cancel,
    onLostPointerCapture: cancel,
  };
  return {
    camera,
    move,
    zoom,
    stop,
    bindings,
    home: () => move(homeCamera(layout, size)),
    center: (point: Point) => move(centered(point, current.current, size)),
  };
}
