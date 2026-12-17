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
const [{ createTrails, Surface }, { roadProfile }] = await Promise.all([
  vite.ssrLoadModule("/src/lib/world/trails.ts"),
  vite.ssrLoadModule("/src/lib/world/roads.ts"),
]).finally(() => vite.close());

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
