import { memberInk } from "./memberColors";
export interface DashboardMember {
  id: string;
  display_name: string;
  role: string;
  light_color: string;
  dark_color: string;
}

export interface HeatmapEntry {
  member_id: string;
  summary: string;
  target_path?: string | null;
}

export interface HeatmapDay {
  date: string;
  entries: HeatmapEntry[];
}

export type Reward = "coffee" | "milk_tea" | "dessert" | "meal" | "custom";
export type RewardScope = "first" | "first_two" | "accepted" | "all_submitters";
export interface NewBounty {
  title: string;
  citation?: string;
  reward?: Reward;
  reward_scope?: RewardScope;
  markdown_body?: string;
}
export type PublishBounty = (question: NewBounty) => Promise<void>;

export interface AnswerThread {
  member_id: string;
  submission_id: string;
  round: number;
  status: "submitted" | "changes_requested" | "accepted";
  body_revision: number;
  accepted_rank?: number;
  rewarded: boolean;
  stale?: boolean;
  solution_slug?: string;
  solution_sha?: string;
}

export interface BountyReply {
  actor_id: string;
  member_id: string;
  submission_id: string;
  kind: "submit" | "request_changes" | "accept";
  created_at: string;
  body_revision: number;
  solution_slug?: string;
  solution_sha?: string;
  message?: string;
}

export interface BountyEntry {
  id: string;
  body_sha?: string;
  body_revision?: number;
  markdown_body?: string;
  status: "open" | "claimed" | "reviewed" | "solved";
  assessment?: {
    id: string;
    reviewer_id: string;
    verdict: "pass" | "revise";
    feedback: string;
    reviewed_at: string;
    solution_slug?: string | null;
    solution_sha?: string | null;
    stale: boolean;
  };
  author_id: string;
  solved_by?: string | null;
  claimants?: string[];
  reward?: Reward | null;
  reward_scope?: RewardScope | null;
  answers?: { sha: string; threads: AnswerThread[] };
  discussion?: BountyReply[];
  resolution?: string | null;
  solved_at?: string | null;
  solution_slug?: string | null;
  gap_slug?: string | null;
  title: string;
  citation: string;
  created_at: string;
  image?: string | null;
}

export interface CatalogChapter {
  num: number;
  title: string;
  start_page: number;
  end_page: number;
}

export interface BookSummary {
  updated?: string;
  id: string;
  title: string;
  uploader_id: string;
  pages: number;
  kind: string;
  readers: string[];
  download_url?: string | null;
}

export interface LatestReceipt {
  commit_hash: string;
  member_id: string;
  text: string;
  reverted: boolean;
}

export interface DashboardGraphNode {
  id: string;
  kind: "concept" | "book" | "bounty" | "gap" | string;
  label: string;
  slug?: string | null;
  path?: string | null;
  contributors: string[];
  citation?: string | null;
  meta?: string | null;
  created_at?: string | null;
  updated_at?: string | null;
  revision?: number;
  active_dates?: string[];
}

export interface DashboardGraphEdge {
  source: string;
  target: string;
  kind: "wikilink" | "cites" | "bounty" | "section" | "gap" | string;
}

export interface DashboardGraph {
  nodes: DashboardGraphNode[];
  edges: DashboardGraphEdge[];
}

export interface ActivityItem {
  date: string;
  member_id: string;
  summary: string;
  target_path?: string | null;
}

export interface Revisions {
  epoch: string;
  board: number;
  graph: number;
  books: number;
  bounties: number;
  day: string;
}

export interface DashboardData {
  revision?: Revisions;
  schema_version?: number;
  mode?: "overview" | "global" | "explore" | string;
  focus_slug?: string;
  search_query?: string;
  focus_bounty_id?: string;
  draft_id?: string;
  notebook_target?: string;
  today: string;
  members: DashboardMember[];
  heatmap: HeatmapDay[];
  earlier_days?: HeatmapDay[];
  activities?: ActivityItem[];
  bounties: BountyEntry[];
  books: BookSummary[];
  latest_receipt?: LatestReceipt | null;
  can_revert?: boolean;
  can_invite?: boolean;
  viewer_id?: string;
  can_manage_bounties?: boolean;
  graph?: DashboardGraph;
}

// Production panels and incomplete Pages exports must never show demo
// notes. The offline demos provide their own fixtures through a mock host.
export const EMPTY_DASHBOARD: DashboardData = {
  schema_version: 3,
  today: "",
  members: [],
  books: [],
  heatmap: [],
  activities: [],
  bounties: [],
  graph: { nodes: [], edges: [] },
};

export interface PolishedNoteView {
  base_sha?: string;
  slug?: string;
  path: string;
  title: string;
  contributors: string[];
  tags: string[];
  links?: string[];
  citations?: string[];
  updated: string;
  citation?: string | null;
  url?: string | null;
  markdown: string;
}

export interface RawRevision {
  root: string;
  previous: string;
  number: number;
  revised_on: string;
}

export interface RawSourceMeta {
  withdrawn?: boolean;
  revision?: RawRevision;
  path: string;
  member_id: string;
  title: string;
  updated: string;
  url?: string | null;
}

export interface RawNoteView extends RawSourceMeta {
  markdown: string;
}

export interface InspectPayload {
  revision?: Revisions;
  preferred_raw?: string;
  mode: "note" | "inspect";
  polished?: PolishedNoteView | null;
  raw_sources?: RawSourceMeta[];
  raw_history?: RawSourceMeta[];
  raw_notes?: RawNoteView[];
  related: DashboardGraphNode[];
  members: DashboardMember[];
}

export interface MemberFocus {
  member_id: string;
  kind: string;
  target: string;
  rev: number;
  updated_at: string;
}

export interface FocusSyncResponse {
  changed: boolean;
  rev: number;
  focus?: MemberFocus | null;
}

export interface PdfViewPayload {
  revision?: Revisions;
  viewer_id?: string;
  mode: "pdf";
  book_slug: string;
  updated?: string;
  title: string;
  page: number;
  total_pages: number;
  chapters: CatalogChapter[];
  download_url?: string | null;
  members: DashboardMember[];
}

export interface PdfPageResponse {
  book_slug: string;
  page: number;
  pdf_base64: string;
  byte_len: number;
}

export function buildCellBackground(
  memberIds: string[],
  memberMap: Record<string, DashboardMember>,
  isDark: boolean,
): string {
  if (!memberIds.length) return "var(--heatmap-empty)";
  const colors: string[] = [];
  for (const id of memberIds) {
    const m = memberMap[id];
    if (!m) continue;
    const c = memberInk(m, isDark);
    if (!colors.includes(c)) colors.push(c);
  }
  if (!colors.length) return "var(--heatmap-empty)";
  if (colors.length === 1) return colors[0];
  const stops = colors.map(
    (c, i) =>
      `${c} ${((i / colors.length) * 100).toFixed(2)}% ${(((i + 1) / colors.length) * 100).toFixed(2)}%`,
  );
  return `linear-gradient(135deg, ${stops.join(", ")})`;
}

export function sortBounties(bounties: BountyEntry[]): BountyEntry[] {
  const order = { reviewed: 0, open: 1, claimed: 2, solved: 3 };
  return [...bounties].sort(
    (a, b) =>
      order[a.status] - order[b.status] || (b.created_at || "").localeCompare(a.created_at || ""),
  );
}
