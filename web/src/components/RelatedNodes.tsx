import { ChevronDown, Waypoints } from "lucide-react";
import { useMemo } from "react";
import type { GraphLayout, PositionedNode } from "@/lib/graphLayout";

export function RelatedNodes({
  layout,
  selected,
  map = false,
  onJump,
}: {
  layout: GraphLayout;
  selected: string;
  map?: boolean;
  onJump: (point: PositionedNode) => void;
}) {
  const points = useMemo(() => {
    const links = new Set((layout.adjacency[selected] ?? []).map((n) => n.other));
    links.delete(selected);
    return [...links].map((id) => layout.positioned[id]).sort((a, b) => a.row - b.row);
  }, [layout, selected]);
  if (!points.length) return null;
  const name = map ? "定位关联地标" : "定位关联节点";
  return (
    <label
      title={name}
      className="relative inline-flex h-7 shrink-0 items-center gap-1 rounded-lg bg-secondary px-2 text-[11px] font-medium text-secondary-foreground hover:bg-accent focus-within:ring-2 focus-within:ring-ring"
    >
      {map && <Waypoints className="size-3.5" />}
      关联 {points.length}
      <ChevronDown className="size-3" />
      <select
        value=""
        className="absolute inset-0 w-full cursor-pointer opacity-0"
        aria-label={name}
        onChange={(e) => {
          const point = layout.positioned[e.target.value];
          if (point) onJump(point);
        }}
      >
        <option value="" disabled>
          {layout.positioned[selected].node.label}
        </option>
        {points.map(({ node }) => (
          <option key={node.id} value={node.id}>
            {node.kind === "gap" ? "? " : ""}
            {node.label}
          </option>
        ))}
      </select>
    </label>
  );
}
