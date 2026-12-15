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
}

export interface HeatmapDay {
  date: string;
  entries: HeatmapEntry[];
}

export interface BountyEntry {
  id: string;
  status: "open" | "solved" | string;
  author_id: string;
  solved_by?: string | null;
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
  status: string;
  concepts_count: number;
}

export interface BookSummary {
  id: string;
  title: string;
  uploader_id: string;
  pages: number;
  kind: string;
  done_chapters: number;
  total_chapters: number;
  readers: string[];
  next_chapter?: CatalogChapter | null;
}

export interface LatestReceipt {
  commit_hash: string;
  member_id: string;
  text: string;
  reverted: boolean;
}

export interface DashboardGraphNode {
  id: string;
  kind: "concept" | "book" | "bounty" | string;
  label: string;
  path?: string | null;
  contributors: string[];
  citation?: string | null;
  meta?: string | null;
}

export interface DashboardGraphEdge {
  source: string;
  target: string;
  kind: "wikilink" | "cites" | "bounty" | "section" | string;
}

export interface DashboardGraph {
  nodes: DashboardGraphNode[];
  edges: DashboardGraphEdge[];
}

export interface DashboardData {
  today: string;
  streak: number;
  members: DashboardMember[];
  heatmap: HeatmapDay[];
  bounties: BountyEntry[];
  books: BookSummary[];
  latest_receipt?: LatestReceipt | null;
  graph?: DashboardGraph;
}

export interface PolishedNoteView {
  path: string;
  title: string;
  summary: string;
  contributors: string[];
  tags: string[];
  updated: string;
  citation?: string | null;
  markdown: string;
}

export interface RawNoteView {
  path: string;
  member_id: string;
  title: string;
  updated: string;
  markdown: string;
}

export interface InspectPayload {
  mode: "note" | "inspect";
  polished?: PolishedNoteView | null;
  raw_notes: RawNoteView[];
  related: DashboardGraphNode[];
  members: DashboardMember[];
}

export interface PdfViewPayload {
  mode: "pdf";
  book_slug: string;
  title: string;
  page: number;
  total_pages: number;
  chapters: CatalogChapter[];
  ingested_markdown?: string | null;
  members: DashboardMember[];
}

export interface PdfPageResponse {
  book_slug: string;
  page: number;
  pdf_base64: string;
  byte_len: number;
}

export function countDistinctMembers(entries: HeatmapEntry[]): number {
  const seen = new Set<string>();
  for (const e of entries) {
    if (e.member_id) seen.add(e.member_id);
  }
  return seen.size;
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
    const c = isDark ? m.dark_color : m.light_color;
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
