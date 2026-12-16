import { useCallback, useEffect, useLayoutEffect, useRef, type PointerEvent } from "react";

/** A pass through the target must not change linked views. Keyboard and clicks stay immediate. */
export function useHoverIntent(
  onChange: ((id: string | null, target?: HTMLElement) => void) | undefined,
  enabled = true,
) {
  const change = useRef(onChange);
  const timer = useRef<number | undefined>(undefined);
  const pending = useRef<HTMLElement | null>(null);
  const visible = useRef<HTMLElement | null>(null);

  const stop = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    pending.current = null;
  }, []);
  const cancel = useCallback(() => {
    stop();
    if (visible.current) {
      visible.current = null;
      change.current?.(null);
    }
  }, [stop]);

  useLayoutEffect(() => {
    change.current = onChange;
    if (!enabled) cancel();
  }, [onChange, enabled, cancel]);

  useEffect(() => {
    if (!enabled) return;
    // Capture nested scroll containers as well as the outer document.
    const controller = new AbortController();
    const options = { signal: controller.signal, capture: true, passive: true };
    for (const type of ["scroll", "wheel", "pointerdown", "pointercancel", "blur"]) {
      window.addEventListener(type, cancel, options);
    }
    document.addEventListener("visibilitychange", cancel, options);
    return () => {
      controller.abort();
      cancel();
    };
  }, [cancel, enabled]);

  function leave() {
    stop();
    if (visible.current) timer.current = window.setTimeout(cancel, 120);
  }

  function show(id: string, el: HTMLElement) {
    stop();
    if (!el.isConnected || el.closest("[inert]")) return cancel();
    visible.current = el;
    change.current?.(id, el);
  }

  function bind(id: string) {
    return {
      // Moving the surface beneath a stationary cursor must not start a preview.
      onPointerMove(event: PointerEvent<HTMLElement>) {
        const el = event.currentTarget;
        if (!enabled || event.buttons || event.pointerType === "touch" || pending.current === el)
          return;
        if (visible.current === el && timer.current === undefined) return;
        stop();
        if (visible.current === el) return;
        pending.current = el;
        timer.current = window.setTimeout(() => show(id, el), 220);
      },
      onPointerLeave: leave,
    };
  }
  return { bind, cancel, show };
}
