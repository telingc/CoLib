import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";

type Direction = -1 | 1;
type Turn = (direction: Direction) => void;

// Keep vertical scrolling native. Only a deliberate horizontal stroke can
// turn a page. Tables, source listings and zoomed PDFs keep their own pan.
function canTurn(element: HTMLElement, target: EventTarget | null) {
  if (element.scrollWidth > element.clientWidth + 2) return false;
  let child = target instanceof Element ? target : null;
  if (child?.closest("button,a,input,select,textarea,[contenteditable]")) return false;
  while (child && child !== element) {
    if (child.clientWidth && child.scrollWidth > child.clientWidth + 2) return false;
    child = child.parentElement;
  }
  return true;
}

export function useReadingGestures(
  viewport: RefObject<HTMLElement | null>,
  turn?: Turn,
  active = true,
) {
  const action = useRef(turn);
  useLayoutEffect(() => {
    action.current = turn;
  }, [turn]);
  const enabled = Boolean(turn);
  useEffect(() => {
    const el = viewport.current;
    if (!active || !el) return;
    function keydown(event: KeyboardEvent) {
      if (
        !el ||
        event.defaultPrevented ||
        event.isComposing ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        event.target !== el
      )
        return;
      if (event.key === "PageDown" || event.key === "PageUp" || event.key === " ") {
        const forward = event.key === "PageDown" || (event.key === " " && !event.shiftKey);
        event.preventDefault();
        const step = el.clientHeight - Math.min(52, Math.floor(el.clientHeight * 0.14));
        el.scrollBy({
          top: step * (forward ? 1 : -1),
          behavior:
            event.repeat || matchMedia("(prefers-reduced-motion: reduce)").matches
              ? "instant"
              : "smooth",
        });
      } else if (
        (event.key === "ArrowLeft" || event.key === "ArrowRight") &&
        !event.shiftKey &&
        action.current &&
        canTurn(el, event.target)
      ) {
        event.preventDefault();
        if (!event.repeat) action.current(event.key === "ArrowLeft" ? -1 : 1);
      }
    }
    el.addEventListener("keydown", keydown);
    if (!enabled) return () => el.removeEventListener("keydown", keydown);

    let start: { x: number; y: number; time: number } | undefined;
    function reset() {
      start = undefined;
    }
    function down(event: TouchEvent) {
      reset();
      if (!el || event.touches.length !== 1 || !canTurn(el, event.target)) return;
      const { clientX: x, clientY: y } = event.touches[0];
      start = { x, y, time: event.timeStamp };
    }
    // Embedded browsers may interpret a rightward swipe as Back before
    // touchend. Claim just the horizontal axis, leaving vertical pan and
    // multi-touch zoom to the browser.
    function move(event: TouchEvent) {
      if (!start || event.touches.length !== 1) return;
      const point = event.touches[0];
      const dx = Math.abs(point.clientX - start.x),
        dy = Math.abs(point.clientY - start.y);
      if (dy > 8 && dy >= dx) return reset();
      if (event.cancelable && dx > 6 && dx > 2 * dy) event.preventDefault();
    }
    function end(event: TouchEvent) {
      const first = start;
      reset();
      if (
        !el ||
        !first ||
        event.touches.length ||
        event.timeStamp - first.time > 700 ||
        !event.changedTouches.length ||
        window.getSelection()?.isCollapsed === false
      )
        return;
      const dx = event.changedTouches[0].clientX - first.x;
      const dy = event.changedTouches[0].clientY - first.y;
      if (
        Math.abs(dx) >= Math.min(82, Math.max(46, el.clientWidth * 0.13)) &&
        Math.abs(dx) > Math.abs(dy) * 2
      )
        action.current?.(dx < 0 ? 1 : -1);
    }

    // Trackpad inertia produces many events. Consume one turn per stroke.
    let last = -Infinity;
    let distance = 0;
    let turned = false;
    function wheel(event: WheelEvent) {
      if (
        !el ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        event.shiftKey ||
        Math.abs(event.deltaX) < 1 ||
        Math.abs(event.deltaX) <= Math.abs(event.deltaY) * 2 ||
        !canTurn(el, event.target)
      )
        return;
      if (event.timeStamp - last > 190) {
        distance = 0;
        turned = false;
      }
      last = event.timeStamp;
      if (event.cancelable) event.preventDefault();
      if (turned) return;
      distance +=
        event.deltaX * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? el.clientWidth : 1);
      if (Math.abs(distance) >= 68) {
        turned = true;
        action.current?.(distance > 0 ? 1 : -1);
      }
    }
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", end, { passive: true });
    el.addEventListener("touchcancel", reset, { passive: true });
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      el.removeEventListener("keydown", keydown);
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", end);
      el.removeEventListener("touchcancel", reset);
      el.removeEventListener("wheel", wheel);
    };
  }, [viewport, active, enabled]);
}
