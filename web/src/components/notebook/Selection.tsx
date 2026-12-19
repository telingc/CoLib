import { useEffect, useRef, useState, type InputHTMLAttributes, type PointerEvent } from "react";

type Choice = { id: string; checked: boolean };

export function ToggleAll({
  rows,
  change,
  disabled,
  label,
}: {
  rows: Choice[];
  change: (rows: Choice[]) => void;
  disabled?: boolean;
  label: string;
}) {
  const n = rows.filter((r) => r.checked).length;
  const all = n > 0 && n === rows.length;
  return (
    <label className="nb-check cursor-pointer select-none">
      <input
        type="checkbox"
        className="size-4"
        ref={(node) => {
          if (node) node.indeterminate = n > 0 && !all;
        }}
        checked={all}
        disabled={disabled || !rows.length}
        onChange={() => change(rows.map(({ id }) => ({ id, checked: !all })))}
      />
      {label}
    </label>
  );
}

// Keep keyboard and normal checkbox clicks native. A drag is a single edit
// on release, even when the pointer doubles back or crosses a locked row.
export function useRangeSelection(rows: Choice[], change: (items: Choice[]) => void) {
  const anchor = useRef<string | null>(null);
  const gesture = useRef<{
    id: string;
    end: string;
    checked: boolean;
    ids: string[];
    container: HTMLElement;
    x: number;
    y: number;
    raf?: number;
  } | null>(null);
  const skipClick = useRef(false);
  const [paint, setPaint] = useState<Map<string, boolean>>();
  useEffect(() => () => cancelAnimationFrame(gesture.current?.raf ?? 0), []);

  function between(ids: string[], start: string, end: string, checked: boolean) {
    const a = ids.indexOf(start),
      b = ids.indexOf(end);
    return (a < 0 || b < 0 ? [end] : ids.slice(Math.min(a, b), Math.max(a, b) + 1)).map((id) => ({
      id,
      checked,
    }));
  }
  function trace() {
    const g = gesture.current;
    if (!g) return;
    const box = g.container.getBoundingClientRect();
    const y = Math.min(Math.max(g.y, box.top + 3), box.bottom - 3);
    const hit = document.elementFromPoint(g.x, y)?.closest<HTMLElement>("[data-pick]");
    const end = hit?.dataset.pick;
    if (end && end !== g.end && g.ids.includes(end)) {
      g.end = end;
      setPaint(new Map(between(g.ids, g.id, end, g.checked).map((r) => [r.id, r.checked])));
    }
    const dir = g.y < box.top + 16 ? -1 : g.y > box.bottom - 16 ? 1 : 0;
    const prev = g.container.scrollTop;
    g.container.scrollTop += dir * 8;
    g.raf = prev !== g.container.scrollTop ? requestAnimationFrame(trace) : undefined;
  }
  function clear() {
    cancelAnimationFrame(gesture.current?.raf ?? 0);
    gesture.current = null;
    setPaint(undefined);
  }
  return (row: Choice): InputHTMLAttributes<HTMLInputElement> => ({
    type: "checkbox",
    style: { touchAction: "none" },
    title: "拖动连续选择，或按住 Shift 选择一段",
    checked: paint?.get(row.id) ?? row.checked,
    onPointerDown(event: PointerEvent<HTMLInputElement>) {
      if (event.button !== 0 || !event.isPrimary || event.shiftKey) return;
      const box = event.currentTarget;
      const container = box.closest<HTMLElement>("[data-pick-list]");
      if (!container) return;
      skipClick.current = false;
      box.setPointerCapture(event.pointerId);
      gesture.current = {
        id: row.id,
        end: row.id,
        checked: !row.checked,
        ids: rows.map((r) => r.id),
        container,
        x: box.getBoundingClientRect().left + 6,
        y: event.clientY,
      };
    },
    onPointerMove(event) {
      const g = gesture.current;
      if (!g || !event.currentTarget.hasPointerCapture(event.pointerId)) return;
      g.y = event.clientY;
      if (!g.raf) trace();
    },
    onPointerCancel: clear,
    onLostPointerCapture: clear,
    onPointerUp() {
      const g = gesture.current;
      clear();
      if (!g || g.id === g.end) return;
      skipClick.current = true;
      window.setTimeout(() => {
        skipClick.current = false;
      }, 0);
      anchor.current = g.end;
      change(between(g.ids, g.id, g.end, g.checked));
    },
    onChange(event) {
      if (skipClick.current) return;
      const start = (event.nativeEvent as MouseEvent).shiftKey && anchor.current;
      if (!start) anchor.current = row.id;
      change(
        between(
          rows.map((r) => r.id),
          start || row.id,
          row.id,
          event.target.checked,
        ),
      );
    },
  });
}
