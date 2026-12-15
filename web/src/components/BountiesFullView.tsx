import { useMemo, useState } from "react";
import { ArrowLeft, Check, Plus, Search, Sparkles, X } from "lucide-react";
import { HalftoneGeoCover } from "@/components/HalftoneGeoCover";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type { BountyEntry, DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

interface BountiesFullViewProps {
  bounties: BountyEntry[];
  members: DashboardMember[];
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  canAttachContext?: boolean;
  onBack: () => void;
  onClaim?: (bountyId: string) => void;
  onOpenBounty?: (title: string, citation?: string) => Promise<void>;
  onAttachContext?: (label: string, text: string) => void;
}

export function BountiesFullView({
  bounties,
  members,
  memberMap,
  isDark,
  canAttachContext = false,
  onBack,
  onClaim,
  onOpenBounty,
  onAttachContext,
}: BountiesFullViewProps) {
  const [statusFilter, setStatusFilter] = useState<"all" | "open" | "solved">("all");
  const [memberFilter, setMemberFilter] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [showComposer, setShowComposer] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newCitation, setNewCitation] = useState("");
  const [submitting, setSubmitting] = useState(false);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return [...bounties]
      .sort((a, b) => {
        const sa = a.status === "open" ? 0 : 1;
        const sb = b.status === "open" ? 0 : 1;
        if (sa !== sb) return sa - sb;
        return (b.created_at || "").localeCompare(a.created_at || "");
      })
      .filter((b) => {
        if (statusFilter === "open" && b.status !== "open") return false;
        if (statusFilter === "solved" && b.status !== "solved") return false;
        if (
          memberFilter &&
          b.author_id !== memberFilter &&
          b.solved_by !== memberFilter
        ) {
          return false;
        }
        if (q) {
          const hay = `${b.id} ${b.title} ${b.citation}`.toLowerCase();
          if (!hay.includes(q)) return false;
        }
        return true;
      });
  }, [bounties, statusFilter, memberFilter, query]);

  const handleSubmit = async () => {
    if (!newTitle.trim() || !onOpenBounty) return;
    setSubmitting(true);
    try {
      await onOpenBounty(newTitle.trim(), newCitation.trim() || undefined);
      setNewTitle("");
      setNewCitation("");
      setShowComposer(false);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="min-h-screen bg-background p-3 text-foreground sm:p-5">
      <div className="mx-auto w-full max-w-6xl space-y-4">
        {/* Top bar */}
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div className="flex items-center gap-2">
            <Button
              variant="ghost"
              size="sm"
              className="gap-1.5 px-2.5"
              onClick={onBack}
            >
              <ArrowLeft className="size-4" />
              <span>返回</span>
            </Button>
            <h1 className="text-base font-semibold tracking-tight sm:text-lg">
              悬赏问题大厅
            </h1>
            <Badge variant="secondary" className="font-mono text-[11px]">
              {filtered.length} / {bounties.length}
            </Badge>
          </div>

          {onOpenBounty && (
            <Button
              variant={showComposer ? "ghost" : "default"}
              size="sm"
              className="gap-1.5 text-xs"
              onClick={() => setShowComposer((v) => !v)}
            >
              {showComposer ? (
                <>
                  <X className="size-3.5" />
                  取消
                </>
              ) : (
                <>
                  <Plus className="size-3.5" />
                  发起悬赏
                </>
              )}
            </Button>
          )}
        </div>

        {/* Inline composer */}
        {showComposer && onOpenBounty && (
          <div className="space-y-2.5 rounded-xl bg-card/75 p-4">
            <div className="text-xs font-semibold">发布新问题悬赏</div>
            <input
              type="text"
              value={newTitle}
              onChange={(e) => setNewTitle(e.target.value)}
              placeholder="输入具体的物理 / 数学问题或待推导命题"
              className="w-full rounded-lg bg-muted/65 px-3 py-2 text-xs outline-none focus:ring-1 focus:ring-ring"
            />
            <div className="flex flex-wrap items-center gap-2">
              <input
                type="text"
                value={newCitation}
                onChange={(e) => setNewCitation(e.target.value)}
                placeholder="可选参考出处（如 《Griffiths 4e》§3.4, p.152）"
                className="min-w-[200px] flex-1 rounded-lg bg-muted/65 px-3 py-2 text-xs outline-none focus:ring-1 focus:ring-ring"
              />
              <Button
                variant="default"
                size="sm"
                disabled={submitting || !newTitle.trim()}
                onClick={() => void handleSubmit()}
              >
                {submitting ? "发布中…" : "确认发布"}
              </Button>
            </div>
          </div>
        )}

        {/* Filters + Search */}
        <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-xl bg-card/55 p-3">
          <div className="flex flex-wrap items-center gap-1.5">
            {(
              [
                ["all", "全部"],
                ["open", "待解"],
                ["solved", "已解决"],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                onClick={() => setStatusFilter(k)}
                className={cn(
                  "cursor-pointer rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors",
                  statusFilter === k
                    ? "bg-primary text-primary-foreground"
                    : "bg-muted/75 text-muted-foreground hover:bg-muted hover:text-foreground",
                )}
              >
                {label}
              </button>
            ))}

            <span className="mx-1 text-muted-foreground/40">·</span>

            <button
              type="button"
              onClick={() => setMemberFilter(null)}
              className={cn(
                "cursor-pointer rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors",
                memberFilter === null
                  ? "bg-secondary text-secondary-foreground ring-1 ring-ring/40"
                  : "bg-muted/60 text-muted-foreground hover:bg-muted",
              )}
            >
              全员
            </button>
            {members.map((m) => {
              const active = memberFilter === m.id;
              const col = isDark ? m.dark_color : m.light_color;
              return (
                <button
                  key={m.id}
                  type="button"
                  onClick={() => setMemberFilter(active ? null : m.id)}
                  className={cn(
                    "inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-[11px] font-medium transition-colors",
                    active
                      ? "bg-primary text-primary-foreground"
                      : "bg-muted/60 text-foreground/85 hover:bg-muted",
                  )}
                >
                  <span
                    className="size-2 rounded-full"
                    style={{ background: col }}
                  />
                  <span>{m.display_name}</span>
                </button>
              );
            })}
          </div>

          <div className="relative min-w-[200px] flex-1 sm:max-w-xs">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索编号、问题或教材出处…"
              className="w-full rounded-lg bg-muted/60 py-1.5 pr-3 pl-8 text-xs outline-none focus:ring-1 focus:ring-ring"
            />
          </div>
        </div>

        {/* Full grid */}
        {filtered.length === 0 ? (
          <div className="rounded-xl bg-card/45 py-12 text-center text-xs text-muted-foreground">
            没有匹配的悬赏问题
          </div>
        ) : (
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {filtered.map((b) => {
              const am = memberMap[b.author_id];
              const sm = b.solved_by ? memberMap[b.solved_by] : null;
              const authorColor = am
                ? isDark
                  ? am.dark_color
                  : am.light_color
                : "#64748b";
              const solverColor = sm
                ? isDark
                  ? sm.dark_color
                  : sm.light_color
                : authorColor;
              const solved = b.status === "solved";

              return (
                <div
                  key={b.id}
                  className="flex flex-col overflow-hidden rounded-xl bg-card/60 transition-colors hover:bg-card/90"
                >
                  <div className="relative aspect-[2/1] w-full overflow-hidden bg-muted/30">
                    {b.image ? (
                      <img
                        src={b.image}
                        alt={b.title}
                        className="h-full w-full object-cover"
                      />
                    ) : (
                      <HalftoneGeoCover
                        seed={`${b.id}:${b.title}:${b.author_id}`}
                        accentColor={authorColor}
                        isDark={isDark}
                        className="h-full w-full"
                      />
                    )}
                    <span className="absolute top-2.5 left-2.5 rounded-md bg-background/85 px-2 py-0.5 font-mono text-[11px] font-medium backdrop-blur-xs">
                      {b.id}
                    </span>
                    {solved && (
                      <span className="absolute top-2.5 right-2.5 inline-flex items-center gap-1 rounded-full bg-background/85 px-2 py-0.5 text-[11px] font-medium backdrop-blur-xs">
                        <span
                          className="size-1.5 rounded-full"
                          style={{ background: solverColor }}
                        />
                        <Check className="size-3" />
                        <span>{sm ? sm.display_name : b.solved_by}</span>
                      </span>
                    )}
                  </div>

                  <div className="flex flex-1 flex-col justify-between gap-3 p-3.5">
                    <div className="space-y-1.5">
                      <p className="text-sm font-medium leading-snug text-foreground">
                        {b.title}
                      </p>
                      {b.citation && (
                        <p className="font-mono text-[11px] text-muted-foreground">
                          {b.citation}
                        </p>
                      )}
                    </div>

                    <div className="flex items-center justify-between gap-2 pt-1">
                      <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
                        <span
                          className="size-2.5 rounded-full"
                          style={{ background: authorColor }}
                        />
                        <span className="font-medium text-foreground/85">
                          {am ? am.display_name : b.author_id}
                        </span>
                        {b.created_at && (
                          <span className="font-mono text-[10px] opacity-75">
                            · {b.created_at}
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1">
                        {canAttachContext && onAttachContext && (
                          <Button
                            variant="ghost"
                            size="xs"
                            className="h-7 gap-1 px-2 text-[11px]"
                            onClick={() =>
                              onAttachContext(
                                b.id,
                                `CoLib 悬赏 ${b.id}：${b.title}${b.citation ? `（${b.citation}）` : ""}`,
                              )
                            }
                          >
                            <Sparkles className="size-3" />
                            挂上下文
                          </Button>
                        )}
                        {onClaim && !solved && (
                          <Button
                            variant="secondary"
                            size="xs"
                            className="h-7 px-2.5 text-xs"
                            onClick={() => onClaim(b.id)}
                          >
                            接榜
                          </Button>
                        )}
                      </div>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
