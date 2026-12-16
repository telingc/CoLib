import { memberInk } from "@/lib/memberColors";
import { useHoverIntent } from "@/components/useHoverIntent";
import { NodeResults, useNodeSearch } from "@/components/NodeSearch";
import {
  ArrowLeft,
  CircleHelp,
  Crosshair,
  History,
  Minus,
  Pause,
  Play,
  Plus,
  Search,
  Tags,
  Users,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import type { GraphLayout, PositionedNode } from "@/lib/graphLayout";
import type { DashboardMember } from "@/lib/types";

interface ToolbarProps {
  layout: GraphLayout;
  members: DashboardMember[];
  filter: string | null;
  dark: boolean;
  input: React.RefObject<HTMLInputElement | null>;
  onLocate: (point: PositionedNode) => void;
  onReturn: () => void;
  onGuide: () => void;
  onFilter: (id: string | null) => void;
  onHover: (id: string | null) => void;
}

export function MapToolbar({
  layout,
  members,
  filter,
  dark,
  onFilter,
  onHover,
  input,
  onLocate,
  onReturn,
  onGuide,
}: ToolbarProps) {
  const memberIntent = useHoverIntent(onHover, !filter);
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
      <div
        className="world-glass world-members pointer-events-auto items-center gap-0.5 p-1.5"
        aria-label="筛选成员"
        role="group"
      >
        <button type="button" aria-pressed={!filter} onClick={() => onFilter(null)}>
          全部
        </button>
        {members.map((m) => (
          <button
            type="button"
            key={m.id}
            aria-pressed={filter === m.id}
            onClick={() => onFilter(filter === m.id ? null : m.id)}
            {...memberIntent.bind(m.id)}
          >
            <span className="size-2 rounded-full" style={{ background: memberInk(m, dark) }} />
            {m.display_name}
          </button>
        ))}
      </div>
      <label className="world-glass world-member-select pointer-events-auto relative h-11 shrink-0 items-center gap-1.5 px-3 text-xs">
        <Users className="size-4" />
        {members.find((m) => m.id === filter)?.display_name ?? "全部"}
        <select
          aria-label="筛选成员"
          className="absolute inset-0 w-full opacity-0"
          value={filter ?? ""}
          onChange={(event) => onFilter(event.target.value || null)}
        >
          <option value="">全部成员</option>
          {members.map((m) => (
            <option key={m.id} value={m.id}>
              {m.display_name}
            </option>
          ))}
        </select>
      </label>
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
      className="world-glass world-zoom absolute z-10 flex items-center gap-0.5 p-1.5"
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

interface ReplayProps {
  dates: string[];
  index: number;
  playing: boolean;
  concepts: number;
  gaps: number;
  onPlay: () => void;
  onChange: (index: number) => void;
}

export function ReplayControls({
  dates,
  index,
  playing,
  concepts,
  gaps,
  onPlay,
  onChange,
}: ReplayProps) {
  const latest = dates.length - 1;
  const totals = `已建 ${concepts} 座 · 迷雾 ${gaps} 处`;
  return (
    <div
      data-world-control=""
      className="world-glass world-replay absolute z-10 flex items-center gap-3 px-3 py-2.5"
    >
      <Button
        size="icon"
        className="rounded-full"
        aria-label={playing ? "暂停回放" : "播放文明建造史"}
        title={playing ? "暂停" : "回放建造历程"}
        disabled={!latest}
        onClick={onPlay}
      >
        {playing ? (
          <Pause className="size-4 fill-current" />
        ) : (
          <Play className="ml-0.5 size-4 fill-current" />
        )}
      </Button>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <div className="world-stats flex items-center justify-between gap-2 text-[11px] tabular-nums">
          <span className="world-replay-name items-center gap-1.5 text-xs font-semibold">
            <History className="size-3.5" />
            文明建造史
          </span>
          {(playing || index < latest) && (
            <span className="world-totals text-muted-foreground">{totals}</span>
          )}
          <time className="font-mono" dateTime={dates[index]}>
            {dates[index]}
          </time>
        </div>
        <input
          className="world-scrub h-4 w-full cursor-pointer accent-primary"
          type="range"
          disabled={!latest}
          aria-label="回放日期"
          aria-valuetext={`${dates[index]}，${totals}`}
          min={0}
          max={latest}
          value={index}
          style={
            { "--progress": (latest ? (index / latest) * 100 : 100) + "%" } as React.CSSProperties
          }
          onChange={(event) => onChange(Number(event.target.value))}
        />
      </div>
      {index < latest && (
        <Button
          size="xs"
          variant="secondary"
          className="world-latest"
          aria-label="回到最新"
          onClick={() => onChange(latest)}
        >
          最新
        </Button>
      )}
    </div>
  );
}
