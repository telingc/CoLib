import type { BountyEntry, DashboardGraphNode } from "@/lib/types";

export type BountyAction =
  | "claim"
  | "release"
  | "status"
  | "archive"
  | "detail"
  | "edit"
  | "submit"
  | "accept"
  | "request_changes";
export type BountyParams = {
  markdown_body?: string;
  message?: string;
  submission_id?: string;
  notice_id?: number;
};
export type BountyResult = BountyEntry & { celebrate?: boolean };
export type UpdateBounty = (
  entry: BountyEntry,
  action: BountyAction,
  params?: BountyParams,
) => Promise<BountyResult>;

function reference(citation: string) {
  const match = citation.match(/《([^》]+)》\s*§\s*(\d+(?:\.\d+)*[a-z]?)/i);
  return match && { title: match[1].trim().toLowerCase(), section: match[2].toLowerCase() };
}

// Do not link unrelated textbooks just because they share a chapter number.
export function suggestedNotes(entry: BountyEntry, nodes: DashboardGraphNode[]) {
  const target = reference(entry.citation);
  const text = entry.title.toLowerCase();
  const priority: DashboardGraphNode[] = [];
  const sameBook: DashboardGraphNode[] = [];
  for (const node of nodes) {
    if (
      node.kind !== "concept" ||
      !node.path ||
      (entry.solution_slug === node.slug && !!entry.solution_slug) ||
      (entry.assessment?.solution_slug === node.slug && !!entry.assessment?.solution_slug)
    )
      continue;
    if (
      (entry.gap_slug && entry.gap_slug === node.slug) ||
      (node.label.length > 1 && text.includes(node.label.toLowerCase())) ||
      (node.slug && node.slug.length > 3 && text.includes(node.slug.toLowerCase()))
    ) {
      priority.push(node);
      continue;
    }
    const ref = target && reference(node.citation ?? "");
    if (
      target &&
      ref &&
      target.title === ref.title &&
      (target.section === ref.section ||
        target.section.startsWith(ref.section + ".") ||
        ref.section.startsWith(target.section + "."))
    ) {
      sameBook.push(node);
    }
  }
  return [...priority, ...sameBook].slice(0, 5);
}
