import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { findNodes, verticalShift, type GraphLayout, type PositionedNode } from "@/lib/graphLayout";
import { cn } from "@/lib/utils";

const HIT_HEIGHT = 36;
const BLOCK_ROWS = 10;
const blockAt = (top: number, step: number) => Math.max(0, Math.floor(top / (BLOCK_ROWS * step)));

// All three viewports use the same row window. A scroll event only changes
// React state at block boundaries. Keyboard jumps reveal the new row first.
export function useRowWindow(
  viewport: React.RefObject<HTMLDivElement | null>,
  count: number,
  step: number,
  revealY?: number,
  layout?: GraphLayout,
  selected?: string,
) {
  const [block, setBlock] = useState(0);
  const [ahead, setAhead] = useState(3);
  const last = useRef({ layout, selected });
  const large = count > 64;
  useLayoutEffect(() => {
    const wrap = viewport.current;
    if (!large || !wrap) return;
    const measure = () => {
      const visible = Math.ceil(wrap.clientHeight / (step * BLOCK_ROWS));
      setAhead(Math.max(3, visible + 1));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(wrap);
    return () => observer.disconnect();
  }, [large, step, viewport]);
  useLayoutEffect(() => {
    const wrap = viewport.current;
    const previous = last.current;
    last.current = { layout, selected };
    if (!wrap?.clientHeight) return;
    if (
      layout &&
      previous.layout &&
      previous.layout !== layout &&
      layout.rowStep === previous.layout.rowStep &&
      selected === previous.selected
    ) {
      if (wrap.scrollTop > 0) {
        wrap.scrollTop += verticalShift(
          previous.layout,
          layout,
          wrap.scrollTop + wrap.clientHeight / 2,
        );
      }
    } else if (
      revealY !== undefined &&
      (revealY < wrap.scrollTop + 18 || revealY > wrap.scrollTop + wrap.clientHeight - 18)
    ) {
      wrap.scrollTop = Math.max(0, revealY - wrap.clientHeight / 2);
    }
    setBlock(blockAt(wrap.scrollTop, step));
  }, [revealY, step, viewport, count, layout, selected]);
  const start = large ? Math.max(0, (block - 1) * BLOCK_ROWS) : 0;
  const end = large ? Math.min(count, (block + ahead) * BLOCK_ROWS) : count;
  const onScroll = (event: React.UIEvent<HTMLDivElement>) => {
    if (large) setBlock(blockAt(event.currentTarget.scrollTop, step));
  };
  return { start, end, onScroll };
}

export function useNodeSearch(
  layout: GraphLayout,
  scope: "graph" | "world",
  onSelect: (point: PositionedNode) => void,
) {
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [open, setOpen] = useState(false);
  const matches = useMemo(() => findNodes(layout, query), [layout, query]);
  const expanded = open && Boolean(query.trim());
  const current = matches[index] ? index : 0;
  function clear() {
    setQuery("");
    setIndex(0);
    setOpen(false);
  }
  function choose(point: PositionedNode) {
    clear();
    onSelect(point);
  }
  const inputProps: React.InputHTMLAttributes<HTMLInputElement> = {
    value: query,
    role: "combobox",
    autoComplete: "off",
    spellCheck: false,
    "aria-keyshortcuts": "/",
    "aria-autocomplete": "list",
    "aria-expanded": expanded,
    "aria-controls": expanded ? scope + "-results" : undefined,
    "aria-activedescendant": expanded && matches[current] ? scope + "-hit-" + current : undefined,
    onChange(event) {
      setQuery(event.target.value);
      setOpen(true);
      setIndex(0);
    },
    onFocus() {
      setOpen(true);
    },
    onBlur: scope === "world" ? () => setOpen(false) : undefined,
    onKeyDown(event) {
      if (event.nativeEvent.isComposing) return;
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        clear();
        event.currentTarget.blur();
        return;
      }
      if (!expanded || !matches.length) return;
      const delta = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[event.key];
      if (delta !== undefined) {
        event.preventDefault();
        const next = current + delta;
        setIndex(
          Math.abs(delta) === 1
            ? (next + matches.length) % matches.length
            : Math.max(0, Math.min(matches.length - 1, next)),
        );
      } else if (event.key === "Enter") {
        event.preventDefault();
        choose(matches[current]);
      }
    },
  };
  return { inputProps, query, expanded, clear, matches, current, choose, setIndex, scope };
}

export function NodeResults({
  search,
  className,
}: {
  search: ReturnType<typeof useNodeSearch>;
  className?: string;
}) {
  const { matches, current, choose, setIndex, scope } = search;
  const viewport = useRef<HTMLDivElement>(null);
  const { start, end, onScroll } = useRowWindow(
    viewport,
    matches.length,
    HIT_HEIGHT,
    (current + 0.5) * HIT_HEIGHT,
  );
  return (
    <div
      ref={viewport}
      onScroll={onScroll}
      id={scope + "-results"}
      role="listbox"
      aria-label={scope === "world" ? "地标匹配结果" : "图谱匹配结果"}
      className={cn("overflow-y-auto overscroll-contain rounded-lg text-xs", className)}
    >
      <div className="relative" style={{ height: Math.max(56, matches.length * HIT_HEIGHT) }}>
        {!matches.length && (
          <p role="status" className="py-5 text-center text-muted-foreground">
            没有匹配的概念或缺口
          </p>
        )}
        {matches.slice(start, end).map(({ node }, i) => {
          const index = start + i;
          return (
            <button
              key={node.id}
              role="option"
              tabIndex={-1}
              id={scope + "-hit-" + index}
              aria-selected={index === current}
              aria-posinset={index + 1}
              aria-setsize={matches.length}
              style={{ top: index * HIT_HEIGHT, height: HIT_HEIGHT }}
              className={cn(
                "absolute flex w-full items-center gap-2 rounded-lg px-2 text-left hover:bg-muted",
                index === current && "bg-foreground/10",
              )}
              onMouseDown={(event) => event.preventDefault()}
              onPointerMove={(event) => {
                if (event.pointerType === "mouse" && (event.movementX || event.movementY))
                  setIndex(index);
              }}
              onClick={() => choose(matches[index])}
            >
              <span className="shrink-0 text-[11px] text-muted-foreground">
                {node.kind === "gap" ? "缺口" : "概念"}
              </span>
              <span className="truncate font-medium">{node.label}</span>
              <span className="ml-auto max-w-[40%] truncate text-[11px] text-muted-foreground">
                {node.citation ?? node.slug}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
