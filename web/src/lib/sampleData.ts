import type { DashboardData } from "./types";

function recentDates(days: number): string[] {
  const out: string[] = [];
  const now = new Date();
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(now.getTime() - i * 86400_000);
    out.push(d.toISOString().slice(0, 10));
  }
  return out;
}

const dates = recentDates(126);

export const FALLBACK_DASHBOARD: DashboardData = {
  today: dates[dates.length - 1],
  streak: 1,
  members: [
    {
      id: "telingc",
      display_name: "telingc",
      role: "admin",
      light_color: "#2563eb",
      dark_color: "#60a5fa",
    },
    {
      id: "lin",
      display_name: "林致远",
      role: "member",
      light_color: "#059669",
      dark_color: "#34d399",
    },
  ],
  heatmap: dates.map((date, idx) =>
    idx === dates.length - 1
      ? {
          date,
          entries: [
            { member_id: "telingc", summary: "Electric Potential" },
            { member_id: "lin", summary: "柱坐标旋度推导" },
          ],
        }
      : { date, entries: [] },
  ),
  bounties: [
    {
      id: "Q-001",
      status: "open",
      author_id: "telingc",
      solved_by: null,
      title: "电势标准参考点在无限长带电直线为何失效？",
      citation: "《Griffiths 4e》§2.3.1, p.81",
      created_at: dates[dates.length - 1],
    },
  ],
  books: [
    {
      id: "griffiths-introduction-to-electrodynamics-4e",
      title: "Griffiths Introduction to Electrodynamics 4e",
      uploader_id: "telingc",
      pages: 623,
      kind: "textbook",
      done_chapters: 1,
      total_chapters: 22,
      readers: ["telingc"],
      next_chapter: {
        num: 2,
        title: "Ch.1 Vector Analysis",
        start_page: 1,
        end_page: 57,
        status: "unparsed",
        concepts_count: 0,
      },
    },
  ],
  latest_receipt: null,
};
