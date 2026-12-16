import { memo, useState } from "react";
import { GRAPH_TOP, type GraphLayout, type PositionedNode } from "@/lib/graphLayout";
import { clamp, hasNavigator, type Camera, type Size } from "@/lib/world/camera";

const Lanes = memo(function Lanes({ layout }: { layout: GraphLayout }) {
  // One path per kind, even for a large vault. The viewport indicator moves
  // independently of the overview while the user is dragging.
  let concepts = "",
    gaps = "";
  for (const p of layout.rows) {
    const d = "M" + (5 + 10 * p.col) + " " + ((100 * p.y) / layout.svgHeight).toFixed(2) + "h0.01";
    if (p.node.kind === "gap") gaps += d;
    else concepts += d;
  }
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 30 100"
      preserveAspectRatio="none"
      className="absolute inset-0 size-full"
    >
      <g fill="none" strokeLinecap="round" strokeWidth={3}>
        <path d={concepts} stroke="currentColor" opacity={0.48} vectorEffect="non-scaling-stroke" />
        <path d={gaps} stroke="#ed912d" vectorEffect="non-scaling-stroke" />
      </g>
    </svg>
  );
});

interface NavigatorProps {
  layout: GraphLayout;
  camera: Camera;
  size: Size;
  selected: string | null;
  onJump: (y: number, nearest: PositionedNode) => void;
}

export function MapNavigator({ layout, camera, size, selected, onJump }: NavigatorProps) {
  const [previewY, setPreviewY] = useState<number | null>(null);
  const span = size.height / camera.scale;
  const { rows, rowStep, svgHeight } = layout;
  if (!rows.length || !hasNavigator(layout, camera, size)) return null;
  const from = clamp((camera.y - span / 2) / svgHeight, 0, 1);
  const to = clamp((camera.y + span / 2) / svgHeight, 0, 1);
  const nearest = (y: number) =>
    rows[clamp(Math.round((y - GRAPH_TOP) / rowStep), 0, rows.length - 1)];
  const active = selected ? layout.positioned[selected] : undefined;
  const current = nearest(camera.y);
  const hover = previewY !== null ? nearest(previewY) : null;
  const jump = (y: number) => onJump(y, nearest(y));
  const track = (event: React.PointerEvent) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const y = clamp((event.clientY - rect.top) / rect.height, 0, 1) * svgHeight;
    setPreviewY(y);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) jump(y);
  };
  return (
    <div
      data-world-control=""
      role="slider"
      tabIndex={0}
      aria-label="地图纵向导航"
      aria-orientation="vertical"
      aria-valuemin={1}
      aria-valuemax={rows.length}
      aria-valuenow={current.row + 1}
      aria-valuetext={current.node.label + " · " + (current.row + 1) + " / " + rows.length}
      className="world-glass world-navigator absolute top-1/2 z-10 w-9 -translate-y-1/2 cursor-ns-resize touch-none p-1"
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        track(event);
      }}
      onPointerMove={track}
      onPointerLeave={() => setPreviewY(null)}
      onLostPointerCapture={() => setPreviewY(null)}
      onKeyDown={(event) => {
        const stride = event.key === "PageUp" || event.key === "PageDown" ? span * 0.75 : rowStep;
        if (event.key === "ArrowDown" || event.key === "PageDown") jump(current.y + stride);
        else if (event.key === "ArrowUp" || event.key === "PageUp") jump(current.y - stride);
        else if (event.key === "Home") jump(rows[0].y);
        else if (event.key === "End") jump(rows[rows.length - 1].y);
        else return;
        event.preventDefault();
      }}
    >
      <div className="relative h-full">
        <Lanes layout={layout} />
        <div
          className="absolute inset-x-0 min-h-1 rounded border border-foreground/70 bg-foreground/15"
          style={{ top: from * 100 + "%", height: (to - from) * 100 + "%" }}
        />
        {active && (
          <span
            data-selected-marker=""
            aria-hidden="true"
            className="absolute size-2 -translate-1/2 rounded-full bg-teal-700 shadow ring ring-white dark:bg-teal-300 dark:ring-black"
            style={{
              left: ((active.col + 0.5) / 3) * 100 + "%",
              top: (active.y / svgHeight) * 100 + "%",
            }}
          />
        )}
      </div>
      {hover && (
        <span
          aria-hidden="true"
          className="world-glass pointer-events-none absolute right-full mr-2 flex w-max max-w-[min(220px,72vw)] -translate-y-1/2 flex-col gap-1 px-3 py-2 text-xs"
          style={{ top: (hover.y / svgHeight) * 100 + "%" }}
        >
          <span className="truncate font-medium">{hover.node.label}</span>
          <span className="text-[11px] text-muted-foreground tabular-nums">
            {hover.node.created_at} · {hover.row + 1} / {rows.length}
          </span>
        </span>
      )}
    </div>
  );
}
