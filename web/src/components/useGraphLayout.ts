import { useMemo, useRef, useSyncExternalStore } from "react";
import { layoutGraph } from "@/lib/graphLayout";
import type { DashboardGraph } from "@/lib/types";

const narrow = window.matchMedia("(max-width: 639px)");
function subscribe(onChange: () => void) {
  narrow.addEventListener("change", onChange);
  return () => narrow.removeEventListener("change", onChange);
}

export function useGraphLayout(graph?: DashboardGraph) {
  const compact = useSyncExternalStore(subscribe, () => narrow.matches);
  const layout = useMemo(() => layoutGraph(graph, compact), [graph, compact]);
  const viewport = useRef<HTMLDivElement>(null);
  return { layout, viewport, compact };
}
