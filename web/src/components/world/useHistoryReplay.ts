import { useCallback, useEffect, useMemo, useState } from "react";
import type { GraphLayout } from "@/lib/graphLayout";

export function useHistoryReplay(layout: GraphLayout, today: string) {
  const dates = useMemo(() => {
    const days = new Set<string>();
    for (const { node } of layout.rows) if (node.created_at) days.add(node.created_at);
    if (today) days.add(today);
    return days.size ? [...days].sort() : ["—"];
  }, [layout, today]);
  const latest = dates.length - 1;
  const [step, setStep] = useState<number | null>(null);
  const [playing, setPlaying] = useState(false);
  const index = Math.min(step ?? latest, latest);
  const date = dates[index];
  useEffect(() => {
    if (!playing) return;
    if (index >= latest) {
      setPlaying(false);
      setStep(null);
      return;
    }
    const timer = window.setTimeout(() => setStep(index + 1), 850);
    return () => window.clearTimeout(timer);
  }, [playing, index, latest]);

  const shown = useMemo(() => {
    const past = index < latest;
    const points = past
      ? layout.rows.filter((p) => !p.node.created_at || p.node.created_at <= date)
      : layout.rows;
    const gaps = past ? points.filter((p) => p.node.kind === "gap").length : layout.gapCount;
    return {
      points,
      visible: past ? new Set(points.map((p) => p.node.id)) : null,
      gaps,
      concepts: points.length - gaps,
    };
  }, [layout, index, date, latest]);

  const pause = useCallback(() => setPlaying(false), []);
  function change(next: number) {
    setPlaying(false);
    setStep(next === latest ? null : next);
  }
  function toggle() {
    if (!playing && index === latest) setStep(0);
    setPlaying(!playing);
  }
  return { ...shown, dates, latest, playing, index, date, toggle, change, pause };
}
