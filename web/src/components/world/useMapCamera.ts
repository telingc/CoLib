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
  const pointers = useRef(new Map<number, Point>());
  const press = useRef<{ id: string | null; start: Point } | null>(null);
  const previous = useRef({ layout, size });

  const stop = useCallback(() => {
    if (frame.current) cancelAnimationFrame(frame.current);
    frame.current = 0;
  }, []);
  useLayoutEffect(() => stop, [stop]);

  const move = useCallback(
    (destination: Camera, animate = true) => {
      const from = current.current;
      const to = limitCamera(destination, size, layout);
      if (!frame.current && from.x === to.x && from.y === to.y && from.scale === to.scale) return;
      stop();
      // Long jumps skip intermediate chunks. Do not build an entire vault on
      // the way to a search result hundreds of screens away.
      if (!animate || reducedMotion() || Math.abs(to.y - from.y) * from.scale > size.height * 1.4) {
        current.current = to;
        frame.current = requestAnimationFrame(() => {
          frame.current = 0;
          setCamera(to);
        });
        return;
      }
      const start = performance.now();
      const step = (time: number) => {
        const t = Math.min(1, Math.max(0, (time - start) / 250));
        const k = 1 - (1 - t) ** 3;
        current.current = {
          x: from.x + (to.x - from.x) * k,
          y: from.y + (to.y - from.y) * k,
          scale: from.scale + (to.scale - from.scale) * k,
        };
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
      const shift = verticalShift(prev.layout, layout, old.y);
      stop();
      current.current = limitCamera({ ...old, y: old.y + shift }, size, layout);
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
    (factor: number, cursor?: Point) => {
      onMove();
      const anchor = cursor ?? { x: size.width / 2, y: size.height / 2 };
      move(gesture(current.current, anchor, anchor, factor, size, layout), !cursor);
    },
    [size, layout, move, onMove],
  );

  useLayoutEffect(() => {
    const el = stage.current;
    if (!el) return;
    const wheel = (event: WheelEvent) => {
      event.preventDefault();
      const delta = event.deltaY * (event.deltaMode === 1 ? 16 : 1);
      zoom(Math.exp(-Math.max(-200, Math.min(200, delta)) * 0.0017), {
        x: event.clientX,
        y: event.clientY,
      });
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [zoom, stage]);

  const cancel = (event: Pointer) => {
    if (!pointers.current.delete(event.pointerId)) return;
    press.current = null;
    if (!pointers.current.size) delete event.currentTarget.dataset.dragging;
  };
  const bindings = {
    onPointerDown(event: Pointer) {
      if (event.button !== 0 || pointers.current.size >= 2) return;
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
      if (click) onTap(click.id);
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
