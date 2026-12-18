import { memberInk } from "@/lib/memberColors";
import { BountyReward } from "@/components/BountyReward";
import { useMemo } from "react";
import { ArrowUpRight, Check, Hourglass, Layers } from "lucide-react";
import { HalftoneGeoCover } from "@/components/HalftoneGeoCover";
import { sortBounties, type BountyEntry, type DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";

type Members = Record<string, DashboardMember>;

interface BountiesCardProps {
  bounties: BountyEntry[];
  memberMap: Members;
  filterMemberId?: string | null;
  hoveredMemberId?: string | null;
  isDark: boolean;
  onSelectBounty: (bountyId: string) => void;
  onOpenAllBounties: () => void;
}

export function BountyCover({
  entry,
  memberMap,
  isDark,
  detail = false,
  mine = false,
  stampMotion,
  answerStatus,
}: {
  entry: BountyEntry;
  memberMap: Members;
  isDark: boolean;
  detail?: boolean;
  mine?: boolean;
  stampMotion?: "claimed" | null;
  answerStatus?: "submitted" | "changes_requested" | "accepted";
}) {
  const solved = entry.status === "solved";
  const joined = entry.claimants?.length;
  const accepted = entry.answers?.threads.some((t) => t.status === "accepted");
  return (
    <span
      className={cn(
        "bounty-cover relative block w-full shrink-0 overflow-hidden",
        detail && "bounty-cover-full",
      )}
    >
      <HalftoneGeoCover
        seed={entry.id + ":" + entry.author_id}
        accentColor={memberInk(memberMap[entry.author_id], isDark)}
        isDark={isDark}
        className="absolute inset-0 size-full"
      />
      {entry.image && (
        <img
          loading="lazy"
          src={entry.image}
          alt=""
          className="absolute inset-0 size-full object-cover"
          onError={(event) => {
            event.currentTarget.hidden = true;
          }}
        />
      )}
      <span className="ticket-id">{entry.id}</span>
      {detail && (solved || mine) ? (
        <span
          key={solved ? "solved" : "claimed"}
          className={cn("bounty-stamp", !solved && answerStatus !== "accepted" && "bounty-joined")}
          data-motion={stampMotion || undefined}
          aria-hidden="true"
        >
          <Check size="1em" strokeWidth={3} />
          {solved
            ? "已解决"
            : answerStatus === "accepted"
              ? "已采纳"
              : answerStatus === "submitted"
                ? "已提交"
                : answerStatus === "changes_requested"
                  ? "待补充"
                  : "已接榜"}
          {stampMotion === "claimed" && !solved && (
            <span className="stamp-ring">
              {Array.from({ length: 10 }, (_, i) => (
                <i key={i} style={{ rotate: i * 36 + "deg" }} />
              ))}
            </span>
          )}
        </span>
      ) : !detail && (solved || !!joined || entry.status === "reviewed") ? (
        <span className="ticket-id ticket-status">
          {solved ? <Check className="size-3" /> : <Hourglass className="size-3" />}
          <span className="truncate">
            {solved
              ? "已解决"
              : accepted
                ? "保持开放"
                : entry.status === "reviewed"
                  ? "已评阅"
                  : "解答中"}
          </span>
        </span>
      ) : null}
    </span>
  );
}

export function BountyTile({
  entry,
  memberMap,
  isDark,
  dimmed,
  onSelect,
}: {
  entry: BountyEntry;
  memberMap: Members;
  isDark: boolean;
  dimmed?: boolean;
  onSelect: (bountyId: string) => void;
}) {
  const author = memberMap[entry.author_id];
  const count = entry.claimants?.length ?? 0;
  return (
    <button
      type="button"
      aria-haspopup="dialog"
      data-bounty={entry.id}
      aria-label={entry.id + " · " + entry.title}
      className={cn("panel-surface panel-interactive bounty-tile", dimmed && "opacity-50")}
      onClick={() => onSelect(entry.id)}
    >
      <BountyCover entry={entry} memberMap={memberMap} isDark={isDark} />
      <span className="bounty-caption">
        <span className="line-clamp-2 text-[13px] leading-relaxed font-medium [overflow-wrap:anywhere]">
          {entry.title}
        </span>
        {entry.citation && (
          <span className="bounty-citation mt-1 block truncate text-[11px] text-muted-foreground">
            {entry.citation}
          </span>
        )}
        <span className="mt-auto flex min-w-0 items-center gap-1.5 pt-2.5 text-[11px]">
          <span
            className="size-2 shrink-0 rounded-full"
            style={{ background: memberInk(author, isDark) }}
          />
          <span className="truncate text-foreground/85">
            {author?.display_name ?? entry.author_id}
          </span>
          <span className="ml-auto truncate text-muted-foreground tabular-nums">
            {entry.reward ? (
              <BountyReward reward={entry.reward} className="text-amber-800 dark:text-amber-300" />
            ) : count ? (
              count + " 人参与"
            ) : (
              entry.created_at?.slice(5)
            )}
          </span>
        </span>
      </span>
    </button>
  );
}

export function BountiesCard({
  bounties,
  memberMap,
  filterMemberId,
  hoveredMemberId,
  isDark,
  onSelectBounty,
  onOpenAllBounties,
}: BountiesCardProps) {
  const activeMember = filterMemberId ?? hoveredMemberId;
  const { top, open } = useMemo(
    () => ({
      top: sortBounties(bounties).slice(0, 3),
      open: bounties.filter((item) => item.status === "open").length,
    }),
    [bounties],
  );

  return (
    <section aria-label="问题悬赏" className="bounty-overview @container min-w-0 space-y-2">
      <h2 className="text-sm font-semibold">问题悬赏</h2>
      {top.length === 0 ? (
        <button
          type="button"
          aria-label="更多悬赏"
          onClick={onOpenAllBounties}
          className="panel-surface panel-interactive flex w-full flex-col items-center justify-center gap-1.5 rounded-xl border py-6 text-center text-xs text-muted-foreground"
        >
          <Layers className="size-4 opacity-70" />
          <span>暂无悬赏 · 进入悬赏广场</span>
        </button>
      ) : (
        <div className="grid grid-cols-1 gap-2.5 @min-[265px]:grid-cols-2">
          {top.map((entry) => (
            <BountyTile
              key={entry.id}
              entry={entry}
              memberMap={memberMap}
              isDark={isDark}
              dimmed={
                !!activeMember &&
                ![entry.author_id, entry.solved_by, ...(entry.claimants ?? [])].includes(
                  activeMember,
                )
              }
              onSelect={onSelectBounty}
            />
          ))}
          <button
            type="button"
            onClick={onOpenAllBounties}
            aria-label="更多悬赏"
            className="panel-surface panel-interactive bounty-tile"
          >
            <span className="bounty-cover relative block w-full shrink-0 overflow-hidden">
              <HalftoneGeoCover
                seed="more"
                accentColor={isDark ? "#88a3ad" : "#6f8791"}
                isDark={isDark}
                className="absolute inset-0 size-full opacity-80"
              />
              <span className="ticket-id ticket-status">
                <ArrowUpRight className="size-3.5" />
              </span>
            </span>
            <span className="bounty-caption">
              <span className="text-[13px] leading-relaxed font-medium">更多悬赏</span>
              <span className="mt-auto flex min-w-0 items-center gap-1.5 pt-2.5 text-xs text-muted-foreground tabular-nums">
                <Layers className="size-3.5" />
                {open > 0 ? open + " 项待解" : "查看全部与发榜"}
              </span>
            </span>
          </button>
        </div>
      )}
    </section>
  );
}
