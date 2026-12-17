import { useMemo, useRef, useState, useEffect } from "react";
import { ArrowLeft, Plus, X } from "lucide-react";
import { BountyTile } from "@/components/BountiesCard";
import { rewardName } from "./BountyReward";
import { BountyForm } from "@/components/BountyForm";
import { CollectionPager, CollectionSearch, useCollectionPage } from "./CollectionControls";
import { MemberFilter } from "./MemberFilter";
import { Button } from "@/components/ui/button";
import { sortBounties, type BountyEntry, type DashboardMember, type Reward } from "@/lib/types";
import { cn, normalizeSearch } from "@/lib/utils";

interface BountiesFullViewProps {
  initialQuery?: string;
  bounties: BountyEntry[];
  members: DashboardMember[];
  memberMap: Record<string, DashboardMember>;
  isDark: boolean;
  onBack: () => void;
  onSelectBounty: (bountyId: string) => void;
  onOpenBounty?: (
    title: string,
    citation?: string,
    reward?: Reward,
    body?: string,
  ) => Promise<void>;
}

export function BountiesFullView({
  initialQuery = "",
  bounties,
  members,
  memberMap,
  isDark,
  onBack,
  onSelectBounty,
  onOpenBounty,
}: BountiesFullViewProps) {
  const [statusFilter, setStatusFilter] = useState<"all" | BountyEntry["status"]>("all");
  const [memberFilter, setMemberFilter] = useState<string | null>(null);
  const [query, setQuery] = useState(initialQuery);
  const [showComposer, setShowComposer] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const sorted = useMemo(
    () =>
      sortBounties(bounties).map((item) => ({
        item,
        search: normalizeSearch(
          [
            item.id,
            item.title,
            item.citation,
            item.resolution,
            item.gap_slug,
            item.solution_slug,
            item.reward,
            rewardName(item.reward),
            ...[item.author_id, ...(item.claimants ?? []), item.solved_by].map((id) =>
              id ? "@" + id + " " + (memberMap[id]?.display_name ?? "") : "",
            ),
          ].join(" "),
        ),
      })),
    [bounties, memberMap],
  );

  const filtered = useMemo(() => {
    const tokens = normalizeSearch(query).split(/\s+/).filter(Boolean);
    return sorted.filter(({ item, search }) => {
      if (statusFilter !== "all" && item.status !== statusFilter) return false;
      if (
        memberFilter &&
        item.author_id !== memberFilter &&
        item.solved_by !== memberFilter &&
        !item.claimants?.includes(memberFilter)
      )
        return false;
      if (tokens.length === 1 && /^q-\d+$/.test(tokens[0]))
        return item.id.toLowerCase() === tokens[0];
      return tokens.every((token) => search.includes(token));
    });
  }, [sorted, statusFilter, memberFilter, query]);

  const { results, visible, reset: firstPage, pager } = useCollectionPage(filtered, 12);
  const filtering = Boolean(query || statusFilter !== "all" || memberFilter);
  function reset() {
    setQuery("");
    setMemberFilter(null);
    setStatusFilter("all");
    firstPage();
  }

  useEffect(() => {
    const handleEscape = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.isComposing ||
        event.defaultPrevented ||
        document.querySelector("dialog[open]")
      )
        return;
      event.preventDefault();
      if (showComposer) setShowComposer(false);
      else if (query) {
        setQuery("");
        firstPage();
      } else if (filtering) reset();
      else onBack();
    };
    document.addEventListener("keydown", handleEscape);
    return () => document.removeEventListener("keydown", handleEscape);
  }, [onBack, showComposer, filtering, query]);

  return (
    <main className="bounties-full mx-auto min-h-screen space-y-3 px-3 pt-3 pb-6 sm:space-y-5 sm:px-6 sm:pt-7">
      <header className="flex flex-wrap items-center gap-2 sm:gap-3 max-sm:[&>div]:order-last">
        <Button variant="ghost" size="icon-sm" aria-label="返回" title="返回看板" onClick={onBack}>
          <ArrowLeft />
        </Button>
        <h1 className="text-lg font-semibold tracking-tight sm:text-xl">悬赏大厅</h1>
        <span className="text-xs tabular-nums text-muted-foreground max-[340px]:hidden">
          {bounties.length} 条悬赏
        </span>
        <CollectionSearch
          input={search}
          noun="悬赏"
          placeholder="查找题号、成员、奖励或出处"
          query={query}
          onChange={(text) => {
            setQuery(text);
            firstPage();
          }}
          onEnter={() => {
            if (filtered.length === 1) onSelectBounty(filtered[0].item.id);
          }}
        />
        {onOpenBounty && (
          <Button
            variant={showComposer ? "secondary" : "default"}
            size="sm"
            className="gap-1.5 text-xs max-sm:ml-auto"
            onClick={() => setShowComposer((v) => !v)}
          >
            {showComposer ? (
              <>
                <X />
                取消
              </>
            ) : (
              <>
                <Plus />
                发起悬赏
              </>
            )}
          </Button>
        )}
      </header>

      {showComposer && onOpenBounty && (
        <BountyForm
          onPublish={async (title, citation, reward, body) => {
            await onOpenBounty(title, citation, reward, body);
            setShowComposer(false);
            reset();
            setStatusFilter("open");
          }}
        />
      )}

      <div className="@container flex flex-wrap items-center justify-between gap-2">
        <div role="group" aria-label="按状态筛选" className="flex flex-wrap items-center gap-1">
          {(
            [
              ["all", "全部"],
              ["open", "待解"],
              ["claimed", "解答中"],
              ["reviewed", "待归档"],
              ["solved", "已解决"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              type="button"
              aria-pressed={statusFilter === key}
              onClick={() => {
                setStatusFilter(key);
                firstPage();
              }}
              className={cn(
                "h-8 rounded-lg px-2.5 text-xs font-medium",
                statusFilter === key
                  ? "bg-primary text-primary-foreground"
                  : "text-muted-foreground hover:bg-muted hover:text-foreground",
              )}
            >
              {label}
            </button>
          ))}
        </div>
        <MemberFilter
          allLabel="全员"
          members={members}
          selected={memberFilter}
          isDark={isDark}
          onSelect={(member) => {
            setMemberFilter(member);
            firstPage();
          }}
        />
      </div>
      <section
        aria-label="悬赏结果"
        className="scroll-mt-3 space-y-3 outline-none"
        tabIndex={-1}
        ref={results}
      >
        {filtering && (
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span role="status">{filtered.length} 条结果</span>
            <Button size="xs" variant="ghost" onClick={reset}>
              清除筛选
            </Button>
          </div>
        )}
        {visible.length ? (
          <div className="grid gap-3 min-[550px]:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 2xl:grid-cols-5 min-[1820px]:grid-cols-6">
            {visible.map(({ item }) => (
              <BountyTile
                key={item.id}
                entry={item}
                memberMap={memberMap}
                isDark={isDark}
                onSelect={onSelectBounty}
              />
            ))}
          </div>
        ) : (
          <div className="rounded-xl border border-dashed px-4 py-12 text-center text-sm text-muted-foreground">
            {filtering ? "没有匹配的悬赏，试试另一组关键词或分类。" : "暂无悬赏"}
          </div>
        )}
        <CollectionPager {...pager} noun="悬赏" />
      </section>
    </main>
  );
}
