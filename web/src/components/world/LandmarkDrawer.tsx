import { memberInk } from "@/lib/memberColors";
import type { Reward, BountyEntry } from "@/lib/types";
import { memo, type ReactNode } from "react";
import { Expand, Shrink, Sparkles, X } from "lucide-react";
import { GapBounties } from "@/components/GapBounties";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import type { DashboardMember } from "@/lib/types";
import type { GraphLayout, PositionedNode } from "@/lib/graphLayout";

export interface LandmarkActions {
  renderReader?: (
    path: string,
    onFollow: (path: string) => boolean,
    expanded: boolean,
  ) => ReactNode;
  onSelectBounty?: (id: string) => void;
  onOpenGapBounty?: (
    gapSlug: string,
    title: string,
    citation?: string,
    reward?: Reward,
    body?: string,
  ) => Promise<void>;
  onAttachContext?: (label: string, text: string) => void;
}

interface DrawerProps extends LandmarkActions {
  bounties: BountyEntry[];
  point: PositionedNode;
  current: PositionedNode;
  expanded: boolean;
  onExpand: (value: boolean) => void;
  onFollow: (path: string) => boolean;
  layout: GraphLayout;
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  onOpen: (id: string) => void;
  onClose: (id: string) => void;
}

export const LandmarkDrawer = memo(function LandmarkDrawer({
  point,
  current,
  expanded,
  onExpand,
  onFollow,
  layout,
  memberMap,
  isDark,
  onOpen,
  onClose,
  renderReader,
  bounties,
  onSelectBounty,
  onOpenGapBounty,
  onAttachContext,
}: DrawerProps) {
  const { node } = current;
  const reading = node.kind === "concept" && Boolean(renderReader && point.node.path);
  const related = Array.from(new Set((layout.adjacency[node.id] ?? []).map((n) => n.other)))
    .filter((id) => id !== node.id)
    .map((id) => layout.positioned[id].node);
  const relatedLinks = related.length > 0 && (
    <div className="space-y-2">
      <p className="text-xs font-medium text-muted-foreground">
        {node.kind === "gap" ? "引用这个概念的笔记" : "相邻地标"}
      </p>
      <div className="flex flex-wrap gap-1.5">
        {related.map((n) => (
          <Button
            key={n.id}
            variant="outline"
            size="xs"
            className="max-w-full"
            onClick={() => onOpen(n.id)}
          >
            <span className="truncate">
              {n.kind === "gap" && "? "}
              {n.label}
            </span>
          </Button>
        ))}
      </div>
    </div>
  );
  return (
    <aside
      data-world-control=""
      aria-label="地标详情"
      data-expanded={expanded || undefined}
      className="world-drawer absolute top-3 right-3 bottom-3 z-30 flex w-[calc(100%-24px)] flex-col overflow-hidden rounded-2xl border border-border/70 bg-background shadow-xl"
    >
      <div className="flex items-center justify-between gap-2 px-4 py-3">
        <div className="flex min-w-0 items-center gap-2">
          <Badge variant="secondary" className="shrink-0 font-mono text-[10px]">
            {node.kind === "gap" ? "迷雾废墟" : "概念建筑"}
          </Badge>
          {!reading && (
            <span className="truncate text-sm font-semibold" title={node.label}>
              {node.label}
            </span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {reading && (
            <Button
              variant="ghost"
              size="icon-xs"
              aria-pressed={expanded}
              aria-label={expanded ? "收起阅读器" : "展开阅读器"}
              className="hidden min-[800px]:inline-flex"
              onClick={() => onExpand(!expanded)}
              title={expanded ? "收起阅读器" : "展开阅读器，可并排对照原稿"}
            >
              {expanded ? <Shrink /> : <Expand />}
            </Button>
          )}
          {onAttachContext && !reading && (
            <Button
              variant="ghost"
              size="xs"
              className="h-7 gap-1 px-2 text-[11px]"
              onClick={() =>
                onAttachContext(
                  node.label,
                  node.kind === "gap"
                    ? `CoLib 迷雾缺口：\`${node.slug ?? node.label}\``
                    : `CoLib 地标：${node.label}${node.path ? ` (\`${node.path}\`)` : ""}`,
                )
              }
            >
              <Sparkles className="size-3" />
              挂上下文
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="关闭抽屉"
            data-drawer-close=""
            onClick={() => onClose(point.node.id)}
          >
            <X className="size-4" />
          </Button>
        </div>
      </div>

      <div className="world-scroll min-h-0 flex-1 overflow-y-auto overscroll-contain px-3.5 pb-4 select-text">
        {node.kind === "concept" &&
          (renderReader && point.node.path ? (
            renderReader(point.node.path, onFollow, expanded)
          ) : (
            <div className="space-y-3 rounded-xl bg-card/70 p-3.5 text-xs">
              <div className="flex flex-wrap items-center gap-1.5">
                {node.contributors.map((cid) => {
                  const m = memberMap[cid];
                  if (!m) return null;
                  return (
                    <Badge key={cid} variant="secondary" className="gap-1.5">
                      <span
                        className="size-2 rounded-full"
                        style={{
                          background: memberInk(m, isDark),
                        }}
                      />
                      {m.display_name}
                    </Badge>
                  );
                })}
                {node.created_at && (
                  <span className="font-mono text-[11px] text-muted-foreground">
                    建于 {node.created_at}
                  </span>
                )}
              </div>
              {node.citation && (
                <p className="font-mono text-[11px] text-muted-foreground">
                  出处 · {node.citation}
                </p>
              )}
              {node.path && (
                <p className="font-mono text-[11px] text-muted-foreground">路径 · {node.path}</p>
              )}
              {relatedLinks}
            </div>
          ))}

        {/* Fogged gap ruin -> open bounty right here */}
        {node.kind === "gap" && (
          <div className="space-y-3 rounded-xl bg-card/75 p-3.5">
            <p className="text-xs leading-relaxed text-muted-foreground">
              这个概念还没有 Wiki 页面（{node.meta ?? "待补充"}
              ）。补齐后，废墟会变成建筑。
            </p>

            {relatedLinks}
            {onSelectBounty && (
              <GapBounties
                entries={bounties}
                onSelect={onSelectBounty}
                key={node.id}
                gap={node.label}
                gapSlug={node.slug ?? node.label}
                autoFocus={false}
                onPublish={
                  onOpenGapBounty &&
                  (async (title, citation, reward, body) => {
                    await onOpenGapBounty(node.slug ?? node.label, title, citation, reward, body);
                    onClose(node.id);
                  })
                }
              />
            )}
          </div>
        )}
      </div>
    </aside>
  );
});
