import { memberInk } from "@/lib/memberColors";
import { useHoverIntent } from "@/components/useHoverIntent";
import { NodeResults, useNodeSearch } from "@/components/NodeSearch";
import { ArrowLeft, CircleHelp, Crosshair, Minus, Plus, Search, Tags, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { GraphLayout, PositionedNode } from "@/lib/graphLayout";
import type { DashboardMember } from "@/lib/types";

interface ToolbarProps {
  layout: GraphLayout;
  input: React.RefObject<HTMLInputElement | null>;
  onLocate: (point: PositionedNode) => void;
  onReturn: () => void;
  onGuide: () => void;
}

export function MapToolbar({ layout, input, onLocate, onReturn, onGuide }: ToolbarProps) {
  const search = useNodeSearch(layout, "world", onLocate);
  return (
    <header
      data-world-control=""
      className="world-toolbar pointer-events-none absolute z-20 flex items-center justify-between gap-2"
    >
      <div className="world-glass pointer-events-auto relative flex min-w-0 items-center gap-1.5 p-1.5">
        <Button
          size="sm"
          variant="ghost"
          aria-label="切回看板"
          title="切回看板 (M 或 Esc)"
          aria-keyshortcuts="M Escape"
          onClick={onReturn}
          className="gap-1.5 rounded-lg px-2.5"
        >
          <ArrowLeft />
          <span className="world-back-text">切回看板</span>
        </Button>
        <div className="h-4 w-px shrink-0 bg-foreground/15" />
        <div className="flex min-w-0 items-center gap-2 pr-1 text-xs">
          <Search className="size-3.5 shrink-0 text-muted-foreground" />
          <input
            ref={input}
            type="text"
            {...search.inputProps}
            aria-label="搜索地标"
            className="world-search h-8 min-w-0 bg-transparent outline-none placeholder:text-muted-foreground"
            placeholder="搜索地标或出处"
          />
          {search.query ? (
            <Button
              variant="ghost"
              size="xs"
              className="gap-1 px-1"
              aria-label="清空搜索"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                search.clear();
                input.current?.focus();
              }}
            >
              <span className="text-[10px] text-muted-foreground">{search.matches.length}</span>
              <X />
            </Button>
          ) : (
            <kbd className="grid size-5 shrink-0 place-items-center rounded border border-foreground/15 text-[11px] text-muted-foreground">
              /
            </kbd>
          )}
        </div>
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="地图指南"
          title="图例与快捷键 (?)"
          aria-haspopup="dialog"
          aria-keyshortcuts="?"
          className="rounded-lg text-muted-foreground hover:text-foreground"
          onClick={onGuide}
        >
          <CircleHelp />
        </Button>
        {search.expanded && (
          <NodeResults
            search={search}
            className="world-glass world-scroll absolute top-full left-0 mt-2 max-h-[min(55dvh,328px)] w-full min-w-[min(315px,90vw)] px-1.5"
          />
        )}
      </div>
    </header>
  );
}

interface ZoomProps {
  zoom: number;
  names: boolean;
  onZoom: (factor: number) => void;
  onNames: () => void;
  onHome: () => void;
  children?: React.ReactNode;
}

export function ZoomControls({ zoom, names, onZoom, onNames, onHome, children }: ZoomProps) {
  return (
    <div
      data-world-control=""
      className="world-glass world-zoom flex shrink-0 items-center gap-0.5 p-1.5"
    >
      {children}
      <Button
        size="icon-sm"
        variant="ghost"
        aria-label="缩小"
        title="缩小 (−)"
        onClick={() => onZoom(1 / 1.25)}
      >
        <Minus />
      </Button>
      <button
        className="world-ratio h-8 min-w-10 rounded-lg text-center font-mono text-[11px] tabular-nums hover:bg-muted"
        aria-label="还原为 100% 缩放"
        title="还原为 100% 缩放，保留当前位置"
        onClick={() => onZoom(1 / zoom)}
      >
        <span>{Math.round(zoom * 100)}%</span>
      </button>
      <Button
        size="icon-sm"
        variant="ghost"
        aria-label="放大"
        title="放大 (+)"
        onClick={() => onZoom(1.25)}
      >
        <Plus />
      </Button>
      <div className="mx-1 h-4 w-px bg-foreground/15" />
      <Button
        size="icon-sm"
        variant={names ? "secondary" : "ghost"}
        aria-label="地标名称"
        aria-pressed={names}
        title="显示地标名称 (L)"
        onClick={onNames}
      >
        <Tags />
      </Button>
      <Button
        size="icon-sm"
        variant="ghost"
        aria-label="重置视角"
        title="重置视角 (Home)"
        onClick={onHome}
      >
        <Crosshair />
      </Button>
    </div>
  );
}

interface MemberProps {
  members: DashboardMember[];
  filter: string | null;
  dark: boolean;
  onFilter: (id: string | null) => void;
  onHover: (id: string | null) => void;
}

export function MapMembers({ members, filter, dark, onFilter, onHover }: MemberProps) {
  const intent = useHoverIntent(onHover, !filter);
  if (!members.length) return null;
  return (
    <div
      role="group"
      aria-label="筛选成员"
      data-world-control=""
      className="world-glass world-members"
      style={{ "--slots": Math.min(4, members.length) } as React.CSSProperties}
    >
      {members.map((m) => {
        const active = filter === m.id;
        const name = m.display_name || m.id;
        return (
          <button
            type="button"
            key={m.id}
            title={active ? "取消筛选，显示所有成员" : "突出显示 " + name + " 参与的笔记"}
            aria-pressed={active}
            style={{ "--ink": memberInk(m, dark) } as React.CSSProperties}
            {...intent.bind(m.id)}
            onClick={() => {
              intent.cancel();
              onFilter(active ? null : m.id);
            }}
          >
            <span aria-hidden="true" className="world-member-dot" />
            <span className="truncate">{name}</span>
          </button>
        );
      })}
    </div>
  );
}
