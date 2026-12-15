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

const dates = recentDates(252);
const d = (ago: number) => dates[dates.length - 1 - ago] ?? dates[0];

export const FALLBACK_DASHBOARD: DashboardData = {
  schema_version: 2,
  today: d(0),
  streak: 5,
  members: [
    {
      id: "conway",
      display_name: "Conway",
      role: "admin",
      light_color: "#16a34a",
      dark_color: "#4ade80",
    },
    {
      id: "xavier",
      display_name: "Xavier",
      role: "member",
      light_color: "#2563eb",
      dark_color: "#60a5fa",
    },
    {
      id: "yukawa",
      display_name: "Yukawa",
      role: "member",
      light_color: "#ea580c",
      dark_color: "#fb923c",
    },
    {
      id: "zermelo",
      display_name: "Zermelo",
      role: "member",
      light_color: "#7c3aed",
      dark_color: "#a78bfa",
    },
  ],
  heatmap: dates.map((date) => {
    if (date === d(0)) {
      return {
        date,
        entries: [
          { member_id: "conway", summary: "Method of Images" },
          { member_id: "xavier", summary: "Infinite-line Reference" },
        ],
      };
    }
    if (date === d(1)) {
      return {
        date,
        entries: [
          { member_id: "yukawa", summary: "Multipole Expansion" },
          { member_id: "zermelo", summary: "Uniqueness Theorem" },
        ],
      };
    }
    if (date === d(2)) {
      return {
        date,
        entries: [{ member_id: "conway", summary: "Electric Potential" }],
      };
    }
    if (date === d(3)) {
      return {
        date,
        entries: [
          { member_id: "xavier", summary: "Gauss Law" },
          { member_id: "yukawa", summary: "Curl in Cylindrical" },
        ],
      };
    }
    if (date === d(4)) {
      return {
        date,
        entries: [{ member_id: "zermelo", summary: "Boundary Conditions" }],
      };
    }
    if (date === d(7)) {
      return {
        date,
        entries: [
          { member_id: "conway", summary: "Electrostatic Energy" },
          { member_id: "zermelo", summary: "Poisson Equation" },
        ],
      };
    }
    return { date, entries: [] };
  }),
  activities: [
    {
      date: d(0),
      member_id: "conway",
      summary: "Method of Images",
      target_path: "wiki/method-of-images.md",
    },
    {
      date: d(0),
      member_id: "xavier",
      summary: "Infinite-line Reference",
      target_path: "wiki/infinite-line-reference.md",
    },
    {
      date: d(1),
      member_id: "yukawa",
      summary: "Multipole Expansion",
      target_path: "wiki/method-of-images.md",
    },
    {
      date: d(1),
      member_id: "zermelo",
      summary: "Uniqueness Theorems",
      target_path: "wiki/boundary-conditions-uniqueness-theorems.md",
    },
    {
      date: d(2),
      member_id: "conway",
      summary: "Electric Potential",
      target_path: "wiki/electric-potential.md",
    },
    {
      date: d(4),
      member_id: "zermelo",
      summary: "Boundary Conditions",
      target_path: "wiki/boundary-conditions-uniqueness-theorems.md",
    },
  ],
  bounties: [
    {
      id: "Q-001",
      status: "open",
      author_id: "xavier",
      solved_by: null,
      title: "电势标准参考点在无限长带电直线为何失效？",
      citation: "《Griffiths 4e》§2.3.1, p.81",
      created_at: d(1),
    },
    {
      id: "Q-002",
      status: "open",
      author_id: "yukawa",
      solved_by: null,
      title: "平面接地导体的镜像法边界条件如何唯一确定？",
      citation: "《Griffiths 4e》§3.2.1, p.124",
      created_at: d(2),
    },
    {
      id: "Q-003",
      status: "open",
      author_id: "zermelo",
      solved_by: null,
      title: "多极展开中偶极矩何时与原点选取无关？",
      citation: "《Griffiths 4e》§3.4.2, p.152",
      created_at: d(4),
    },
  ],
  books: [
    {
      id: "griffiths-introduction-to-electrodynamics-4e",
      title: "Griffiths Introduction to Electrodynamics 4e",
      uploader_id: "conway",
      pages: 623,
      kind: "textbook",
      readers: ["conway", "xavier", "yukawa", "zermelo"],
    },
  ],
  graph: {
    nodes: [
      {
        id: "book:griffiths-introduction-to-electrodynamics-4e",
        kind: "book",
        label: "Griffiths 4e",
        slug: "griffiths-introduction-to-electrodynamics-4e",
        path: "library/books/griffiths-introduction-to-electrodynamics-4e/CATALOG.md",
        contributors: ["conway"],
        citation: null,
        meta: "623 pp",
        created_at: d(7),
        active_dates: [d(7)],
      },
      {
        id: "concept:wiki/electric-potential.md",
        kind: "concept",
        label: "Electric Potential",
        slug: "electric-potential",
        path: "wiki/electric-potential.md",
        contributors: ["conway", "xavier"],
        citation: "《Griffiths 4e》§2.3",
        meta: d(0),
        created_at: d(2),
        active_dates: [d(2), d(0)],
      },
      {
        id: "concept:wiki/infinite-line-reference.md",
        kind: "concept",
        label: "Infinite-line Reference",
        slug: "infinite-line-reference",
        path: "wiki/infinite-line-reference.md",
        contributors: ["xavier"],
        citation: "《Griffiths 4e》§2.3, p.83",
        meta: d(0),
        created_at: d(0),
        active_dates: [d(0)],
      },
      {
        id: "concept:wiki/method-of-images.md",
        kind: "concept",
        label: "Method of Images",
        slug: "method-of-images",
        path: "wiki/method-of-images.md",
        contributors: ["conway", "yukawa"],
        citation: "《Griffiths 4e》§3.2",
        meta: d(1),
        created_at: d(1),
        active_dates: [d(1), d(0)],
      },
      {
        id: "concept:wiki/boundary-conditions-uniqueness-theorems.md",
        kind: "concept",
        label: "Uniqueness Theorems",
        slug: "boundary-conditions-uniqueness-theorems",
        path: "wiki/boundary-conditions-uniqueness-theorems.md",
        contributors: ["zermelo"],
        citation: "《Griffiths 4e》§3.1",
        meta: d(4),
        created_at: d(4),
        active_dates: [d(4), d(1)],
      },
      {
        id: "gap:green-function",
        kind: "gap",
        label: "green-function",
        slug: "green-function",
        path: null,
        contributors: ["conway", "zermelo"],
        citation: null,
        meta: "被 2 篇引用",
        created_at: d(4),
        active_dates: [d(4), d(1)],
      },
      {
        id: "gap:multipole-quadrupole",
        kind: "gap",
        label: "multipole-quadrupole",
        slug: "multipole-quadrupole",
        path: null,
        contributors: ["yukawa"],
        citation: null,
        meta: "被 1 篇引用",
        created_at: d(1),
        active_dates: [d(1)],
      },
      {
        id: "bounty:Q-001",
        kind: "bounty",
        label: "Q-001 无限长带电直线参考点",
        slug: "Q-001",
        path: "wiki/OPEN_QUESTIONS.md",
        contributors: ["xavier"],
        citation: "《Griffiths 4e》§2.3.1, p.81",
        meta: "open",
        created_at: d(1),
        active_dates: [d(1)],
      },
      {
        id: "bounty:Q-002",
        kind: "bounty",
        label: "Q-002 镜像法边界条件唯一性",
        slug: "Q-002",
        path: "wiki/OPEN_QUESTIONS.md",
        contributors: ["yukawa"],
        citation: "《Griffiths 4e》§3.2.1, p.124",
        meta: "open",
        created_at: d(2),
        active_dates: [d(2)],
      },
    ],
    edges: [
      {
        source: "concept:wiki/electric-potential.md",
        target: "book:griffiths-introduction-to-electrodynamics-4e",
        kind: "cites",
      },
      {
        source: "concept:wiki/infinite-line-reference.md",
        target: "book:griffiths-introduction-to-electrodynamics-4e",
        kind: "cites",
      },
      {
        source: "concept:wiki/electric-potential.md",
        target: "concept:wiki/infinite-line-reference.md",
        kind: "section",
      },
      {
        source: "concept:wiki/method-of-images.md",
        target: "concept:wiki/boundary-conditions-uniqueness-theorems.md",
        kind: "wikilink",
      },
      {
        source: "concept:wiki/method-of-images.md",
        target: "gap:green-function",
        kind: "gap",
      },
      {
        source: "concept:wiki/boundary-conditions-uniqueness-theorems.md",
        target: "gap:green-function",
        kind: "gap",
      },
      {
        source: "concept:wiki/method-of-images.md",
        target: "gap:multipole-quadrupole",
        kind: "gap",
      },
      {
        source: "bounty:Q-001",
        target: "concept:wiki/infinite-line-reference.md",
        kind: "bounty",
      },
      {
        source: "bounty:Q-002",
        target: "concept:wiki/method-of-images.md",
        kind: "bounty",
      },
    ],
  },
  latest_receipt: null,
};
