import { useCallback, useLayoutEffect, useRef } from "react";

// A catalogue or reader can replace a long, single-column board. Keep its scroll
// position until the original control remounts, even after following several links.
export function useDashboardReturn(home: boolean) {
  const place = useRef<{ y: number; selector: string } | undefined>(undefined);
  useLayoutEffect(() => {
    if (!place.current) return;
    if (!home) {
      window.scrollTo(0, 0);
      return;
    }
    const { y, selector } = place.current;
    place.current = undefined;
    window.scrollTo(0, y);
    const target = document.querySelector<HTMLElement>(selector);
    target?.focus({ preventScroll: true });
    const bounds = target?.getBoundingClientRect();
    // A newly bookmarked title can move to the top of the three-row preview.
    if (target && bounds?.height && (bounds.bottom < 0 || bounds.top > window.innerHeight))
      target.scrollIntoView({ block: "nearest" });
  }, [home]);
  return useCallback((selector: string) => {
    place.current ??= { y: window.scrollY, selector };
  }, []);
}
