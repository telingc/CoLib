import { memberInk } from "@/lib/memberColors";
import type { DashboardMember } from "@/lib/types";
import { cn } from "@/lib/utils";
import { useHoverIntent } from "./useHoverIntent";

interface MemberFilterProps {
  members: DashboardMember[];
  selected: string | null;
  isDark: boolean;
  onSelect: (member: string | null) => void;
  onPreview?: (member: string | null) => void;
  allLabel: string;
}

// Shared chip geometry keeps all four short names on a single row in the sidebar.
export function MemberFilter({
  members,
  selected,
  isDark,
  onSelect,
  onPreview,
  allLabel,
}: MemberFilterProps) {
  const preview = useHoverIntent(onPreview, !selected && !!onPreview);
  const chip = (active: boolean) =>
    cn(
      "inline-flex min-h-6 min-w-0 items-center gap-1 rounded-full px-1.5 py-1 text-[11px] font-medium transition-colors @min-[360px]:gap-1.5 @min-[360px]:px-2",
      active
        ? "bg-primary text-primary-foreground"
        : "bg-muted/75 text-foreground/85 hover:bg-muted hover:text-foreground",
    );
  return (
    <div
      role="group"
      aria-label="按成员筛选"
      className="flex min-w-0 flex-wrap items-center gap-1 @min-[360px]:gap-1.5"
    >
      <button
        type="button"
        aria-pressed={!selected}
        onClick={() => onSelect(null)}
        className={chip(!selected)}
      >
        {allLabel}
      </button>
      {members.map((member) => {
        const active = selected === member.id;
        return (
          <button
            key={member.id}
            type="button"
            aria-pressed={active}
            onClick={() => onSelect(active ? null : member.id)}
            {...(onPreview ? preview.bind(member.id) : {})}
            className={chip(active)}
          >
            <span
              className="size-2 shrink-0 rounded-full"
              style={{ background: memberInk(member, isDark) }}
            />
            <span className="truncate">{member.display_name}</span>
          </button>
        );
      })}
    </div>
  );
}
