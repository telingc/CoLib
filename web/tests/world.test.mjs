import assert from "node:assert/strict";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

// Load the application's TypeScript without a browser, network port or DOM.
const vite = await createServer({
  root: fileURLToPath(new URL("..", import.meta.url)),
  configFile: false,
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
});
const [
  { createTrails, Surface },
  { roadProfile, paintJunction },
  { summitSites },
  { studyCalendar },
  { layoutGraph },
  { roadNetwork },
] = await Promise.all([
  vite.ssrLoadModule("/src/lib/world/trails.ts"),
  vite.ssrLoadModule("/src/lib/world/roads.ts"),
  vite.ssrLoadModule("/src/lib/world/scenery.ts"),
  vite.ssrLoadModule("/src/lib/studyCalendar.ts"),
  vite.ssrLoadModule("/src/lib/graphLayout.ts"),
  vite.ssrLoadModule("/src/lib/world/network.ts"),
]).finally(() => vite.close());

test("Dense roads share junctions, but only direct neighbours get highlighted doors", () => {
  const nodes = Array.from({ length: 34 }, (_, i) => ({
    id: "w" + i,
    kind: i === 33 ? "gap" : "concept",
    label: "n" + i,
    revision: 34 - i,
    contributors: ["a"],
  }));
  const edges = [];
  const connect = (a, b, kind = "wikilink") =>
    edges.push({ source: nodes[a].id, target: nodes[b].id, kind });
  for (let i = 0; i < 22; i++)
    for (let j = i + 1; j < 22; j++) {
      if ((i + j) % 3 === 1 || j - i === 1 || i === 0) connect(i, j);
    }
  for (let i = 23; i < 31; i++) connect(22, i);
  connect(30, 33, "gap");
  connect(3, 33, "gap");
  connect(31, 32, "section");
  connect(7, 0); // reverse link shares the same physical track
  const before = structuredClone({ nodes, edges });
  for (const compact of [false, true]) {
    const layout = layoutGraph({ nodes, edges }, compact);
    const network = roadNetwork(layout);
    assert.equal(network, roadNetwork(layout));
    for (const detail of [true, false]) {
      const physical = network.visible(-100, layout.svgHeight + 100, detail);
      assert.equal(new Set(physical).size, physical.length);
      const mains = physical.filter((r) => r.segment && !r.segment.spur);
      assert.ok(mains.length >= 29 && mains.length <= 38);
      if (!detail) assert.equal(mains.length, 29);
      assert.ok(physical.length < edges.length);
      assert.equal(physical.filter((r) => r.segment?.spur).length, 31);
      assert.equal(
        network.visible(-100, layout.svgHeight + 100, detail, "w33").filter((r) => r.kind === "gap")
          .length,
        2,
      );
      assert.equal(physical.filter((r) => r.kind === "section").length, 1);
      assert.ok(mains.every((r) => r.from.row < 22 === r.to.row < 22));
      const survey = createTrails(layout, () => Surface.Plain);
      for (const road of physical) {
        if (!road.segment) continue;
        const parts = survey(road, -100, layout.svgHeight + 100);
        assert.deepEqual(parts[0].points[0], road.segment.start);
        assert.deepEqual(parts.at(-1).points.at(-1), road.segment.end);
        assert.ok(parts.every((part) => part.points.every((p) => Number.isFinite(p.x + p.y))));
      }
      for (const n of nodes) {
        const physicalSet = new Set(network.visible(-100, layout.svgHeight + 100, detail, n.id));
        const highlighted = network.active(n.id, detail);
        const ends = new Set();
        for (const r of highlighted) {
          assert.ok(physicalSet.has(r));
          if (!r.segment || r.segment.spur) {
            ends.add(r.from.node.id);
            ends.add(r.to.node.id);
          }
        }
        ends.delete(n.id);
        assert.deepEqual(ends, new Set(layout.adjacency[n.id].map((n) => n.other)));
      }
    }
  }
  assert.deepEqual({ nodes, edges }, before);
});

test("A small fork shares one hillside even when its houses are many rows apart", () => {
  // Five connected houses, a separate long crossing and a short local path.
  // No high-degree hub. The parallel edges used to build two sets of stairs.
  const nodes = Array.from({ length: 29 }, (_, i) => ({
    id: "n" + i,
    revision: 29 - i,
    kind: "concept",
    label: "n" + i,
    contributors: [],
  }));
  const edges = [
    [1, 25],
    [26, 1],
    [25, 26],
    [2, 25],
    [22, 25],
    [3, 24],
    [11, 12],
    [12, 11],
  ].map(([a, b]) => ({
    source: "n" + a,
    target: "n" + b,
    kind: "wikilink",
  }));
  for (const compact of [true, false]) {
    const layout = layoutGraph({ nodes, edges }, compact);
    const net = roadNetwork(layout);
    const plan = createTrails(layout, (_, y) =>
      Math.abs(y - layout.rows[15].y) < 7 ? Surface.Face : Surface.Plain,
    );
    for (const detail of [false, true]) {
      const middle = net.visible(layout.rows[14].y, layout.rows[16].y, detail);
      const shared = middle.filter((r) => r.segment);
      assert.equal(shared.length, 1);
      assert.equal(middle.length, 2);
      assert.equal(net.active("n1", detail).has(shared[0]), true);
      assert.equal(net.active("n3", detail).has(shared[0]), false);
      const doors = [...net.active("n1", detail)]
        .filter((r) => r.segment?.spur)
        .map((r) => r.from.row)
        .sort((a, b) => a - b);
      assert.deepEqual(doors, [1, 25, 26]);
      const parts = plan(shared[0], 0, layout.svgHeight);
      assert.ok(parts.length > 1);
      for (let i = 1; i < parts.length; i++) {
        assert.deepEqual(parts[i - 1].points.at(-1), parts[i].points[0]);
      }
      const path = parts.flatMap((p) => p.points);
      const { material } = roadProfile(path, "wikilink", (_, y) =>
        Math.abs(y - layout.rows[15].y) < 7 ? Surface.Face : Surface.Plain,
      );
      assert.equal(
        material.filter((m, i) => m === Surface.Face && material[i - 1] !== Surface.Face).length,
        1,
      );
      const local = [...net.active("n12", detail)];
      assert.equal(local.length, 1);
      assert.equal(local[0].segment, undefined);
    }
  }
});

test("A shared pass preserves each independent link, branch, member filter and gap", () => {
  // There is no logical connection between these pairs, despite the long
  // overlap in the centre. A second set of bridges is needed on the far bank.
  const nodes = Array.from({ length: 74 }, (_, i) => ({
    id: "p" + i,
    label: "x" + i,
    kind: i === 73 ? "gap" : "concept",
    revision: 74 - i,
    contributors: ["author-" + (i % 4)],
  }));
  const edges = Array.from({ length: 10 }, (_, i) => ({
    source: "p" + (i % 2 ? i : 70 - i),
    target: "p" + (i % 2 ? 70 - i : i),
    kind: i === 1 ? "section" : "wikilink",
  }));
  edges.push({ source: "p55", target: "p73", kind: "gap" });
  const graph = { nodes, edges };
  const copy = structuredClone(graph);
  for (const compact of [true, false]) {
    const layout = layoutGraph(graph, compact);
    const network = roadNetwork(layout);
    const center = layout.rows[35].y;
    const survey = (_, y) => (Math.abs(y - center) < 7 ? Surface.Face : Surface.Plain);
    const trails = createTrails(layout, survey);
    const middle = network.visible(center - 40, center + 40);
    assert.ok(middle.length <= 4 && middle.some((r) => r.role === "trunk"));
    for (const r of middle) {
      const path = trails(r, center - 40, center + 40).flatMap((part) => part.points);
      const { material } = roadProfile(path, r.kind, survey);
      const starts = material.filter((v, i) => v === Surface.Face && material[i - 1] !== v);
      assert.equal(starts.length, 1);
    }
    const physical = network.visible(-50, layout.svgHeight + 50);
    assert.equal(physical.filter((r) => r.kind === "gap").length, 1);
    const sources = new Map();
    for (const n of nodes) {
      const endpoints = new Set();
      for (const r of network.active(n.id)) {
        assert(physical.includes(r));
        if (r.role === "trunk") {
          if (!sources.has(r)) sources.set(r, new Set());
          for (const m of n.contributors) sources.get(r).add(m);
        }
        if (!r.segment || r.segment.spur) {
          endpoints.add(r.from.node.id);
          endpoints.add(r.to.node.id);
        }
      }
      endpoints.delete(n.id);
      assert.deepEqual(endpoints, new Set((layout.adjacency[n.id] ?? []).map((n) => n.other)));
    }
    for (const r of physical.filter((r) => r.role === "trunk")) {
      assert.deepEqual(r.members, sources.get(r));
      const path = trails(r, 0, layout.svgHeight);
      assert.deepEqual(path[0].points[0], r.segment.start);
      assert.deepEqual(path.at(-1).points.at(-1), r.segment.end);
      for (let i = 1; i < path.length; i++) {
        assert.deepEqual(path[i - 1].points.at(-1), path[i].points[0]);
      }
    }
    assert.deepEqual(network.visible(center - 40, center + 40, false, "p0"), middle);
  }
  assert.deepEqual(graph, copy);
});

test("Every arm of a fork finds the same dry landing regardless of which one loads first", () => {
  const { layout, route } = fixture();
  const end = { x: 215, y: 70, junction: true };
  const roads = [route.from, route.to].map((node) => ({
    ...route,
    from: node,
    to: node,
    role: "access",
    segment: { start: { x: node.x, y: node.y + 10 }, end, spur: true },
  }));
  const survey = (x) => (Math.abs(x - end.x) < 5 ? Surface.Face : Surface.Plain);
  for (const order of [roads, [...roads].reverse()]) {
    const plan = createTrails(layout, survey);
    const exits = order.map((r) => plan(r, 0, 200)[0].points.at(-1));
    assert.equal(exits[0], exits[1]);
    assert.equal(plan.junction(end), exits[0]);
    assert.equal(survey(exits[0].x), Surface.Plain);
  }
  assert.deepEqual(end, { x: 215, y: 70, junction: true });
});

test("A thousand-spoke hub keeps a bounded number of visible shared segments", () => {
  const nodes = Array.from({ length: 1001 }, (_, i) => ({
    id: "n" + i,
    revision: 1001 - i,
    kind: "concept",
    label: "n" + i,
    contributors: [],
  }));
  const edges = nodes.slice(1).map((n) => ({ source: "n0", target: n.id, kind: "wikilink" }));
  const layout = layoutGraph({ nodes, edges });
  const net = roadNetwork(layout);
  const visible = net.visible(22000, 22800, true, "n0");
  assert.ok(visible.length > 15 && visible.length < 70);
  assert.ok(visible.every((road) => net.active("n0").has(road)));
  assert.equal([...net.active("n980")].filter((r) => r.segment?.spur).length, 2);
});

test("A summit samples the whole snowy shelf, keeps clear of roads and survives strip seams", () => {
  const shelf = {
    top: 0,
    bottom: 220,
    width: 600,
    points: [{ x: 500, y: 156, col: 2, isHub: true, node: { kind: "concept" } }],
    relief: () => 0.74,
    climate: (x, y) => (x >= 456 && x <= 496 && y >= 200 && y <= 208 ? 0.95 : 0.08),
    elevation: () => 0.54,
    survey: () => Surface.Plateau,
    clear: () => true,
  };
  const [peak] = summitSites(shelf);
  assert.deepEqual(peak, { x: 476, y: 204, small: true, snowy: true });
  assert.deepEqual(summitSites({ ...shelf, climate: () => 0.25 }), []);
  assert.deepEqual(summitSites({ ...shelf, clear: () => false }), []);
  assert.deepEqual(
    summitSites({ ...shelf, survey: (x) => (x < 462 ? Surface.Face : Surface.Plateau) }),
    [],
  );
  assert.deepEqual(summitSites({ ...shelf, elevation: (x) => (x > 490 ? 0.05 : 0.54) }), []);
  const crossing = {
    ...shelf,
    top: 220,
    bottom: 440,
    points: [{ x: 500, y: 456, col: 2, node: { kind: "concept" } }],
    climate: (x, y) => (y >= 452 && y <= 460 ? 1 : 0.1),
  };
  const [below] = summitSites({ ...crossing, top: 440, bottom: 660 });
  assert.ok(below && below.y - 32 < 440 && below.y >= 440);
  assert.deepEqual(summitSites(crossing), [below]);
});

test("Only visible calendar cells are expanded, sparse years jump straight to the next entry", () => {
  const days = ["1999-12-31", "2020-02-29", "2026-11-30", "2026-12-15"].map((date, i) => ({
    date,
    entries: i === 3 ? [] : [{ member_id: "xavier", summary: date }],
  }));
  const recent = studyCalendar(days, 12, "");
  assert.equal(recent.visible.at(-1).date, "2026-12-15");
  assert.equal(recent.older, "2020-02-29");
  assert.equal(recent.newer, "");
  const leap = studyCalendar(days, 12, recent.older);
  assert.equal(leap.older, "1999-12-31");
  assert.equal(leap.newer, "2026-11-30");
  assert.equal(leap.visible.length, 84);
  assert.deepEqual(
    leap.visible.filter((d) => d.entries.length),
    [days[1]],
  );
  assert.equal(studyCalendar(days, 24, leap.older).older, "");
  assert.equal(studyCalendar([], 24, "").visible.length, 0);
});

function fixture(rows = 2) {
  const from = { x: 100, y: 24, row: 0, col: 0 };
  const to = { x: 500, y: 24 + rows * 44, row: rows, col: 2 };
  const layout = { rows: [from], rowStep: 44 };
  layout.rows[rows] = to;
  return { layout, route: { from, to, first: from.y, last: to.y } };
}

test("An avoidable cliff bends the trail without moving either gate or the graph", () => {
  const { layout, route } = fixture();
  const initial = structuredClone(route);
  const cliff = (x, y) => x >= 248 && x <= 312 && y > 57 && y < 91;
  const plan = createTrails(layout, (x, y) => (cliff(x, y) ? Surface.Face : Surface.Plain));
  const [plain] = createTrails(layout, () => Surface.Plain)(route, 0, 220);
  const [road] = plan(route, 0, 220);
  const hits = (trail) => trail.points.some(({ x, y }) => cliff(x, y));
  assert.equal(hits(plain), true);
  assert.equal(hits(road), false);
  assert.deepEqual(road.points[0], { x: 100, y: 34 });
  assert.deepEqual(road.points.at(-1), { x: 500, y: 122 });
  assert.equal(plan(route, 35, 180)[0], road);
  const reversed = { ...route, from: route.to, to: route.from };
  assert.equal(plan(reversed, 0, 220)[0], road);
  assert.deepEqual(route, initial);
});

test("Snow and boardwalks follow the ground without cutting extra stairs or painting over ledges", () => {
  const guide = [
    { x: 0, y: 10 },
    { x: 240, y: 10 },
  ];
  const survey = (x) =>
    x < 55
      ? Surface.Shore
      : x < 100
        ? Surface.Plain
        : x < 150
          ? Surface.Snow | Surface.Plain
          : x < 195
            ? Surface.Plateau
            : Surface.Ridge;
  const { marks, material, finish } = roadProfile(guide, "wikilink", survey);
  assert.ok(marks.every((m, i) => m.x >= 135 || material[i] === Surface.Plain));
  for (const [x, expected] of [
    [30, Surface.Shore],
    [80, Surface.Plain],
    [120, Surface.Snow],
    [175, Surface.Plateau],
  ]) {
    assert.equal(finish[marks.findIndex((m) => m.x >= x)], expected);
  }
  const strokes = [];
  const ctx = { fillRect: (...rect) => strokes.push(rect) };
  for (const tile of [Surface.Water, Surface.Face])
    paintJunction(ctx, guide[0], () => tile, false, false);
  assert.equal(strokes.length, 0);
  paintJunction(ctx, guide[0], () => Surface.Plain, false, false);
  assert.ok(strokes.length > 2 && strokes.flat().every(Number.isInteger));
});

test("The road brush distinguishes plain, stairs, dry beach and continuous water on all link types", () => {
  const line = [
    { x: 0, y: 40 },
    { x: 230, y: 40 },
  ];
  const survey = (x) => {
    if (x < 40) return Surface.Plateau;
    if (x < 50) return Surface.Face;
    if (x < 90) return Surface.Plain;
    if (x < 126) return Surface.Shore;
    if (x < 188) return Surface.Water;
    return Surface.Plain;
  };
  for (const kind of ["wikilink", "section", "gap"]) {
    const { marks, material } = roadProfile(line, kind, survey);
    let stair = 0,
      bridge = 0;
    for (const [i, mark] of marks.entries()) {
      if (mark.x >= 40 && mark.x < 50) {
        assert.equal(material[i], Surface.Face);
        stair++;
      }
      if (mark.x >= 90 && mark.x < 120) assert.equal(material[i], Surface.Plain);
      if (mark.x >= 126 && mark.x < 188) {
        assert.equal(material[i], Surface.Water);
        bridge++;
      }
    }
    assert.ok(stair >= 3 && bridge > 10);
    const bridgeEnds = marks.filter((_, i) => material[i] === Surface.Water);
    assert.ok(bridgeEnds[0].x < 126 && bridgeEnds.at(-1).x >= 188);
    const verge = roadProfile(line, kind, (_, y) => (y > 42 ? Surface.Water : Surface.Shore));
    assert.ok(verge.material.every((m) => m === Surface.Plain));
    const ledge = roadProfile(line, kind, (_, y) => (y > 42 ? Surface.Face : Surface.Plain));
    assert.ok(ledge.material.every((m) => m === Surface.Plain));
  }
});

test("A long link plans only local sections and remains continuous across cached bands", () => {
  const { layout, route } = fixture(1040);
  const sampled = [];
  const plan = createTrails(layout, (_, y) => {
    sampled.push(y);
    return Surface.Plain;
  });
  const window = plan(route, 22000, 22900);
  assert.ok(window.length >= 2 && window.length <= 4);
  assert.ok(Math.min(...sampled) > 21000 && Math.max(...sampled) < 23900);
  for (let i = 1; i < window.length; i++) {
    const a = window[i - 1].points.at(-1),
      b = window[i].points[0];
    assert.ok(Math.hypot(a.x - b.x, a.y - b.y) < 1e-6);
  }
  const count = sampled.length;
  assert.ok(plan(route, 22100, 22700).every((part) => window.includes(part)));
  assert.equal(sampled.length, count);
  const start = plan(route, 0, 200)[0];
  const end = plan(route, route.last - 200, route.last).at(-1);
  assert.equal(start.points[0].y, route.first + 10);
  assert.equal(end.points.at(-1).y, route.last + 10);
});
