import { useHoverIntent } from "@/components/useHoverIntent";
import "./world/world.css";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { LandmarkDrawer, type LandmarkActions } from "@/components/world/LandmarkDrawer";
import { MapToolbar, ReplayControls, ZoomControls } from "@/components/world/MapControls";
import { ContributorDots } from "@/components/ContributorDots";
import { RelatedNodes } from "@/components/RelatedNodes";
import { MapGuide } from "@/components/world/MapGuide";
import { MapNavigator } from "@/components/world/MapNavigator";
import { useMapCamera } from "@/components/world/useMapCamera";
import { useHistoryReplay } from "@/components/world/useHistoryReplay";
import type { DashboardData, DashboardMember } from "@/lib/types";
import { nextPoint, type GraphLayout, type PositionedNode } from "@/lib/graphLayout";
import { loadArt, readyArt, type Art } from "@/lib/world/art";
import {
  boardCamera,
  homeCamera,
  inView,
  project,
  type Camera,
  type Size,
} from "@/lib/world/camera";
import { getPainter, emphasis, landmarkExtent } from "@/lib/world/painter";
import { switchView } from "@/lib/world/transition";
import { cn } from "@/lib/utils";

interface PixelWorldExploreProps extends LandmarkActions {
  data: DashboardData;
  layout: GraphLayout;
  viewport: React.RefObject<HTMLDivElement | null>;
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  filterMemberId: string | null;
  selectedNodeId: string | null;
  onFilterMember: (id: string | null) => void;
  onSelectNode: (id: string | null) => void;
  onExitExplore: () => void;
}

export function PixelWorldExplore(props: PixelWorldExploreProps) {
  const [art, setArt] = useState(readyArt);
  useLayoutEffect(() => {
    if (art) return;
    let current = true;
    void loadArt().then((value) => {
      if (current) setArt(value);
    });
    return () => {
      current = false;
    };
  }, [art]);
  return art ? (
    <World {...props} art={art} />
  ) : (
    <span role="status" className="sr-only">
      正在展开地图
    </span>
  );
}

function screenSize() {
  return { width: window.innerWidth, height: window.innerHeight };
}

// Camera memory is local to this immutable layout. A new dashboard or
// viewport breakpoint starts a new visit, without saving private data to disk.
const visits = new WeakMap<
  GraphLayout,
  {
    camera: Camera;
    size: Size;
    names: boolean;
    selected: string | null;
    scrollTop: number;
  }
>();

function World({
  art,
  data,
  layout,
  viewport,
  memberMap,
  isDark,
  filterMemberId,
  selectedNodeId,
  onFilterMember,
  onSelectNode,
  onExitExplore,
  renderReader,
  onSelectBounty,
  onOpenGapBounty,
  onAttachContext,
}: PixelWorldExploreProps & { art: Art }) {
  const root = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [size, setSize] = useState(screenSize);
  const [hover, setHover] = useState<string | null>(null);
  const [previewMember, setPreviewMember] = useState<string | null>(null);
  const [drawerId, setDrawerId] = useState<string | null>(null);
  const member = previewMember ?? filterMemberId;
  const replay = useHistoryReplay(layout, data.today);
  const { visible } = replay;
  const eligible = (id: string | null) =>
    id && layout.positioned[id] && (!visible || visible.has(id)) ? id : null;
  const selected = eligible(selectedNodeId);
  const { bind: previewNode, cancel: cancelPreview } = useHoverIntent(
    setHover,
    !drawerId && !replay.playing,
  );
  const focus = selected ?? eligible(hover);
  const drawer = drawerId ? layout.positioned[drawerId] : undefined;
  const drawerWidth = drawer && size.width >= 960 ? 472 : 0;
  const current =
    drawer?.node.kind === "concept" &&
    selected &&
    layout.positioned[selected].node.kind === "concept"
      ? layout.positioned[selected]
      : drawer;
  const [guide, setGuide] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const covered = Boolean(drawer && (size.width < 960 || expanded));
  const [initial] = useState(() => {
    const panel = viewport.current;
    const previous = visits.get(layout);
    if (
      previous &&
      previous.selected === selected &&
      previous.scrollTop === (panel?.scrollTop ?? 0) &&
      previous.size.width === size.width &&
      previous.size.height === size.height
    )
      return previous;
    return { camera: boardCamera(layout, size, panel, selected), names: previous?.names ?? true };
  });
  const [names, setNames] = useState(initial.names);
  const activate = (id: string | null) => {
    if (id) open(id);
    else {
      setDrawerId(null);
      onSelectNode(null);
      cancelPreview();
      canvas.current?.focus({ preventScroll: true });
    }
  };
  const pauseMotion = useCallback(() => {
    cancelPreview();
    replay.pause();
  }, [replay.pause, cancelPreview]);
  const view = useMapCamera(layout, size, initial.camera, selected, stage, activate, pauseMotion);
  const { camera, move } = view;
  const home = homeCamera(layout, size);
  const painter = useMemo(() => getPainter(layout, isDark, art), [layout, isDark, art]);
  useEffect(() => painter.pause, [painter]);
  const points = useMemo(
    () => inView(layout, camera, size, visible),
    [layout, camera, size, visible],
  );
  const neighbors = useMemo(
    () => (focus ? new Set((layout.adjacency[focus] ?? []).map((n) => n.other)) : null),
    [focus, layout],
  );
  useLayoutEffect(() => {
    if (canvas.current)
      return painter.paint(canvas.current, { camera, size, visible, focus, neighbors, member });
  }, [camera, size, visible, focus, neighbors, member, painter]);

  // Keep the source board mounted and inert. It maintains its own scroll
  // position, reader history and draft while the map is in front.
  const transition = useRef<ReturnType<typeof switchView>>(null);
  const closing = useRef(false);
  useLayoutEffect(() => {
    const el = root.current!;
    const resize = () => {
      if (closing.current) return;
      transition.current?.cancel();
      transition.current = null;
      el.dataset.phase = "open";
      setSize(screenSize());
    };
    window.addEventListener("resize", resize);
    canvas.current?.focus({ preventScroll: true });
    el.dataset.phase = "opening";
    transition.current = switchView(el, viewport.current, layout, camera, size, false, () => {
      transition.current = null;
      el.dataset.phase = "open";
    });
    return () => {
      transition.current?.cancel();
      window.removeEventListener("resize", resize);
    };
  }, []);

  function exit() {
    const el = root.current;
    if (!el || closing.current) return;
    closing.current = true;
    view.stop();
    replay.pause();
    const board = viewport.current;
    if (board && !selected && Math.abs(initial.camera.y - camera.y) > layout.rowStep) {
      board.scrollTop = camera.y - board.clientHeight / 2;
    }
    visits.set(layout, { camera, size, names, selected, scrollTop: board?.scrollTop ?? 0 });
    el.dataset.phase = "closing";
    const finish = () => {
      onExitExplore();
      requestAnimationFrame(() => {
        const board = viewport.current;
        const chip = board?.querySelector<HTMLElement>('[data-node-id][aria-pressed="true"]');
        (chip ?? document.querySelector<HTMLElement>("[data-explore-trigger]"))?.focus({
          preventScroll: true,
        });
      });
    };
    if (transition.current) transition.current.reverse(finish);
    else transition.current = switchView(el, viewport.current, layout, camera, size, true, finish);
  }

  const close = useCallback((id: string) => {
    setExpanded(false);
    setDrawerId((current) => (current === id ? null : current));
    requestAnimationFrame(() => canvas.current?.focus({ preventScroll: true }));
  }, []);

  useLayoutEffect(() => {
    if (covered)
      root.current
        ?.querySelector<HTMLElement>("[data-drawer-close]")
        ?.focus({ preventScroll: true });
  }, [covered, drawerId]);

  const previousDate = useRef(replay.date);
  function revealDate(id: string) {
    if (visible && !visible.has(id)) {
      // Explicit navigation outranks the replay's automatic camera follow.
      previousDate.current = replay.dates[replay.latest];
      replay.change(replay.latest);
    } else replay.pause();
  }

  function jump(point: PositionedNode) {
    revealDate(point.node.id);
    setDrawerId(null);
    cancelPreview();
    onSelectNode(point.node.id);
    view.center(point);
    canvas.current?.focus({ preventScroll: true });
  }

  function open(id: string) {
    const point = layout.positioned[id];
    if (!point) return;
    revealDate(id);
    cancelPreview();
    onSelectNode(id);
    setDrawerId(id);
    setExpanded(false);
    reveal(point);
  }

  function followLink(path: string) {
    const point = layout.byPath.get(path.toLowerCase());
    if (!point) return false;
    if (point.node.kind === "gap") {
      open(point.node.id);
      return true;
    }
    revealDate(point.node.id);
    cancelPreview();
    onSelectNode(point.node.id);
    reveal(point);
    return false;
  }

  // Panning does not affect the article or form. Keep their event handlers
  // stable, but navigate against the most recently committed camera.
  const actions = useRef({ open, followLink });
  useLayoutEffect(() => {
    actions.current = { open, followLink };
  });
  const openFromDrawer = useCallback((id: string) => actions.current.open(id), []);
  const followFromDrawer = useCallback((path: string) => actions.current.followLink(path), []);

  function reveal(point: PositionedNode) {
    const screen = project(point, camera, size);
    if (size.width >= 960) {
      // Only move a landmark if the reading pane would cover it.
      if (
        screen.x > size.width - 550 ||
        screen.x < 70 ||
        screen.y < 105 ||
        screen.y > size.height - 136
      ) {
        move({ x: point.x + 236 / camera.scale, y: point.y, scale: camera.scale });
      }
    } else if (
      screen.x < 48 ||
      screen.x > size.width - 48 ||
      screen.y < 88 ||
      screen.y > size.height - 135
    ) {
      // A full-width reader can take us many screens down a Wiki trail.
      // Keep the last article in view when the reader closes.
      move({ x: point.x, y: point.y, scale: camera.scale }, false);
    }
  }

  // Scroll a long map to the part being built without moving any landmarks.
  useEffect(() => {
    if (previousDate.current === replay.date) return;
    previousDate.current = replay.date;
    if (drawerId && visible && !visible.has(current?.node.id ?? drawerId)) setDrawerId(null);
    const born = replay.points.find((p) => p.node.created_at === replay.date);
    if (!born) return;
    const screen = project(born, camera, size);
    if (screen.y < 74 || screen.y > size.height - 88 || screen.x < 0 || screen.x > size.width) {
      move(homeCamera(layout, size, born.y));
    }
  }, [camera, layout, size, visible, drawerId, current, move, replay.date, replay.points]);

  function showGuide() {
    pauseMotion();
    setGuide(true);
  }

  function reset() {
    setDrawerId(null);
    cancelPreview();
    onSelectNode(null);
    replay.pause();
    view.home(visible ? replay.points[0]?.y : undefined);
    canvas.current?.focus({ preventScroll: true });
  }

  // Touch-generated clicks and collapsed drawers can leave focus on the
  // iframe body. Keep map shortcuts available until the overlay unmounts.
  const keyHandler = useRef(keys);
  useLayoutEffect(() => {
    keyHandler.current = keys;
  });
  useEffect(() => {
    const listen = (event: KeyboardEvent) => keyHandler.current(event);
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, []);

  function keys(event: KeyboardEvent) {
    if (
      guide ||
      closing.current ||
      document.querySelector("[data-note-menu]") ||
      event.defaultPrevented ||
      event.isComposing ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey
    )
      return;
    const target = event.target as HTMLElement;
    if (event.key === "Escape") {
      if (drawerId && expanded && size.width >= 800) setExpanded(false);
      else if (drawerId) close(drawerId);
      else exit();
      return;
    }
    if (target.matches("input:not([type=range]),textarea,select,[contenteditable=true]")) return;
    if (event.key.toLowerCase() === "m" && !event.repeat) {
      event.preventDefault();
      exit();
      return;
    }
    if (covered) return;
    if (event.key === "?" || event.key === "？") {
      event.preventDefault();
      showGuide();
      return;
    }
    if (event.key === "/" || event.key === "／") {
      event.preventDefault();
      input.current?.focus();
      return;
    }
    if (!stage.current?.contains(target)) return;
    if (event.key.startsWith("Arrow")) {
      const choices = member
        ? replay.points.filter((p) => p.node.contributors.includes(member))
        : replay.points;
      const current = target.dataset.worldId ?? selected;
      const point = nextPoint(choices, current, event.key);
      if (point) jump(point);
    } else if (event.key === "Enter" && target === canvas.current && selected) open(selected);
    else if (event.key === "+" || event.key === "=") view.zoom(1.25);
    else if (event.key === "-") view.zoom(0.8);
    else if (event.key === "Home") reset();
    else if (event.key.toLowerCase() === "l") setNames(!names);
    else return;
    event.preventDefault();
  }

  return (
    <div
      ref={root}
      role="dialog"
      aria-modal="true"
      aria-label="探索"
      className="world-root fixed inset-0 z-40 overflow-hidden bg-card text-foreground select-none"
    >
      <div
        inert={covered}
        ref={stage}
        {...view.bindings}
        className="world-stage absolute inset-0 touch-none overflow-clip"
      >
        <div data-world-surface="" className="absolute inset-0 origin-top-left">
          <canvas
            ref={canvas}
            data-world-canvas=""
            className="block origin-top-left outline-none"
            aria-label="知识大陆，拖动平移，滚轮缩放，方向键切换地标，回车查看详情"
            tabIndex={0}
          />
        </div>
        {points.map((p) => {
          const { node } = p;
          const key = painter.buildings[p.row];
          const { x, y } = project(p, camera, size);
          const extent = landmarkExtent(key);
          const gap = node.kind === "gap";
          const active = node.id === focus;
          const previous = layout.rows[p.row - 1];
          const next = layout.rows[p.row + 1];
          const adjacent = previous?.col === p.col || next?.col === p.col;
          const clearBottom = size.height - (size.width < 560 && size.height > 500 ? 138 : 80);
          const tabbable = x > 0 && x < size.width - drawerWidth && y > 66 && y < clearBottom;
          const low = y + Math.max(12, (extent.h * camera.scale) / 2) + 24 > clearBottom;
          const side =
            (adjacent && layout.rowStep * camera.scale < 134) || low
              ? p.col === 2 || x > size.width - 80
                ? "left"
                : "right"
              : undefined;
          const show = active || names;
          const level = emphasis(p, { focus, neighbors, member });
          return (
            <button
              key={node.id}
              data-world-id={node.id}
              data-side={side}
              data-new={(replay.playing && node.created_at === replay.date) || undefined}
              className={cn("world-landmark", gap && "world-gap", active && "world-active")}
              style={
                {
                  left: x,
                  top: y,
                  width: Math.max(26, extent.w * camera.scale),
                  height: Math.max(24, extent.h * camera.scale),
                  opacity: level < 0.5 ? 0.62 : level,
                  "--label-limit":
                    Math.max(
                      66,
                      Math.min(200, (layout.width / 3) * camera.scale - (side ? 36 : 8)),
                    ) + "px",
                } as React.CSSProperties
              }
              tabIndex={tabbable ? 0 : -1}
              aria-pressed={node.id === selected}
              aria-label={(gap ? "缺口" : "概念") + " · " + node.label}
              {...previewNode(node.id)}
              onClick={(e) => {
                if (e.detail === 0) open(node.id);
              }}
            >
              {gap && (
                <span
                  data-world-control=""
                  aria-hidden="true"
                  className={cn("world-question", side && "world-question-near")}
                >
                  ?
                </span>
              )}
              {show && (
                <span className="world-label" data-world-label={node.id}>
                  {!gap && (
                    <ContributorDots ids={node.contributors} members={memberMap} dark={isDark} />
                  )}
                  <span className="truncate">{node.label}</span>
                </span>
              )}
              {hover === node.id && !drawerId && (
                <span
                  className="world-tip pointer-events-none"
                  data-below={y - (extent.h * camera.scale) / 2 < (gap ? 153 : 136) || undefined}
                  style={
                    {
                      "--screen-x": x + "px",
                      "--pane-width": drawerWidth + "px",
                    } as React.CSSProperties
                  }
                >
                  <span className="truncate font-medium">{node.label}</span>
                  <span className="truncate text-[11px] text-muted-foreground">
                    {gap ? "待补充" : node.citation || node.created_at} ·{" "}
                    {layout.adjacency[node.id]?.length ?? 0} 个关联
                  </span>
                </span>
              )}
            </button>
          );
        })}
      </div>
      <div
        inert={covered}
        className="world-controls pointer-events-none absolute inset-0"
        style={{ right: drawerWidth }}
      >
        <MapToolbar
          layout={layout}
          members={data.members || []}
          filter={filterMemberId}
          dark={isDark}
          input={input}
          onGuide={showGuide}
          onLocate={jump}
          onReturn={exit}
          onFilter={(id) => {
            setPreviewMember(null);
            onFilterMember(id);
          }}
          onHover={setPreviewMember}
        />
        {!layout.rows.length ? (
          <p className="world-glass absolute top-1/2 left-1/2 w-max max-w-[90%] -translate-x-1/2 -translate-y-1/2 p-4 text-sm">
            首篇 Wiki 将在这里落成。
          </p>
        ) : (
          <>
            <MapNavigator
              layout={layout}
              camera={camera}
              size={size}
              selected={selected}
              onJump={(y, nearest) => {
                pauseMotion();
                const screen = project(nearest, camera, size);
                const x =
                  screen.x < 48 || screen.x > size.width - drawerWidth - 48
                    ? nearest.x + drawerWidth / 2 / camera.scale
                    : camera.x;
                move({ ...camera, x, y }, false);
              }}
            />
            <ZoomControls
              zoom={camera.scale / home.scale}
              names={names}
              onZoom={view.zoom}
              onNames={() => setNames(!names)}
              onHome={reset}
            >
              {selected && !drawer && (
                <RelatedNodes map layout={layout} selected={selected} onJump={jump} />
              )}
            </ZoomControls>
            <ReplayControls
              dates={replay.dates}
              index={replay.index}
              playing={replay.playing}
              concepts={replay.concepts}
              gaps={replay.gaps}
              onPlay={replay.toggle}
              onChange={replay.change}
            />
          </>
        )}
      </div>
      {guide && <MapGuide art={art} dark={isDark} onClose={() => setGuide(false)} />}
      <span className="sr-only" aria-live="polite">
        {selected && layout.positioned[selected].node.label}
      </span>
      {covered && drawer && (
        <button
          type="button"
          aria-label={expanded ? "返回侧边阅读" : "返回地图"}
          tabIndex={-1}
          className="absolute inset-0 z-20 cursor-default bg-[#0c253c]/45"
          onClick={() => (expanded ? setExpanded(false) : close(drawer.node.id))}
        />
      )}
      {drawer && current && (
        <LandmarkDrawer
          key={drawer.node.id}
          point={drawer}
          current={current}
          onFollow={followFromDrawer}
          expanded={expanded}
          onExpand={setExpanded}
          layout={layout}
          memberMap={memberMap}
          isDark={isDark}
          onOpen={openFromDrawer}
          onClose={close}
          renderReader={renderReader}
          bounties={data.bounties ?? []}
          onSelectBounty={onSelectBounty}
          onOpenGapBounty={onOpenGapBounty}
          onAttachContext={onAttachContext}
        />
      )}
    </div>
  );
}
