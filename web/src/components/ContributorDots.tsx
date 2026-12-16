import { memberInk } from "@/lib/memberColors";
import type { DashboardMember } from "@/lib/types";

export function ContributorDots({
  ids,
  members,
  dark,
}: {
  ids: string[];
  members: Record<string, DashboardMember>;
  dark: boolean;
}) {
  if (!ids.length) return null;
  return (
    <span className="contributor-dots flex shrink-0 -space-x-0.5" aria-hidden="true">
      {ids.map((id) => {
        const member = members[id];
        return (
          <span
            key={id}
            className="size-2 rounded-full"
            style={{
              background: memberInk(member, dark),
            }}
          />
        );
      })}
    </span>
  );
}
