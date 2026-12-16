import { useEffect, useRef } from "react";
import { Map } from "lucide-react";
import { Button } from "@/components/ui/button";
import { loadArt } from "@/lib/world/art";
import type { GraphLayout } from "@/lib/graphLayout";
import { boardCamera } from "@/lib/world/camera";
import { getPainter } from "@/lib/world/painter";
import { cn } from "@/lib/utils";

export function ExploreButton({
  onEnter,
  graph,
  compact = false,
}: {
  graph: {
    layout: GraphLayout;
    viewport: React.RefObject<HTMLDivElement | null>;
    selectedNodeId: string | null;
    isDark: boolean;
  };
  onEnter: () => void;
  compact?: boolean;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const keyboard = (event: KeyboardEvent) => {
      const button = trigger.current;
      if (
        !button ||
        button.closest("[inert]") ||
        !button.offsetWidth ||
        event.defaultPrevented ||
        document.querySelector("dialog[open], [data-note-menu]") ||
        event.isComposing ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        event.repeat ||
        (event.target as HTMLElement)?.closest?.("input,textarea,select,[contenteditable=true]")
      )
        return;
      if (event.key.toLowerCase() === "m") {
        event.preventDefault();
        button.click();
      }
    };
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  }, []);
  const cancel = useRef<(() => void) | undefined>(undefined);
  const stop = () => {
    cancel.current?.();
    cancel.current = undefined;
  };
  useEffect(() => stop, [graph.layout, graph.isDark]);
  function preload() {
    if (cancel.current || trigger.current?.closest("[inert]")) return;
    const { layout, viewport, isDark, selectedNodeId } = graph;
    const assets = loadArt();
    const delay = window.setTimeout(async () => {
      const art = await assets;
      if (cancel.current !== abort || !trigger.current || trigger.current.closest("[inert]"))
        return;
      const size = { width: innerWidth, height: innerHeight };
      const camera = boardCamera(layout, size, viewport.current, selectedNodeId);
      cancel.current = getPainter(layout, isDark, art).prepare(camera, size);
    }, 35);
    const abort = () => clearTimeout(delay);
    cancel.current = abort;
  }
  return (
    <Button
      ref={trigger}
      data-explore-trigger=""
      size={compact ? "xs" : "sm"}
      variant="outline"
      aria-keyshortcuts="M"
      aria-label="探索"
      title="在地图上浏览知识图谱 (M)"
      className={cn(
        "gap-1.5 rounded-lg border-border bg-background font-medium text-foreground shadow-xs hover:bg-muted dark:bg-transparent dark:hover:bg-muted",
        compact && "px-2",
      )}
      onPointerEnter={preload}
      onFocus={preload}
      onPointerDown={preload}
      onPointerLeave={stop}
      onBlur={stop}
      onClick={() => {
        stop();
        onEnter();
      }}
    >
      <Map className="size-3.5" />
      探索
    </Button>
  );
}
