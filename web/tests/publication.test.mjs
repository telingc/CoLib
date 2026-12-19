import { test } from "node:test";
import assert from "node:assert/strict";
import { setTimeout as pause } from "node:timers/promises";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { laboratory } from "./laboratory.mjs";

async function setup(t) {
  const lab = await laboratory();
  t.after(lab.cleanup);
  assert.match(lab.host, /^http:\/\/127\.0\.0\.1:\d+$/);
  const client = (member) => {
    const rpc = lab.request(lab.identity(member));
    return async (args, app = true, invalid = false) => {
      const out = await rpc("tools/call", { name: app ? "app_notes" : "notes", arguments: args });
      if (invalid) return assert(out.isError, "invalid request must fail");
      assert(!out.isError, out.content?.[0]?.text);
      return app ? out._meta : out.structuredContent;
    };
  };
  const own = client("conway"),
    peer = client("xavier");
  await lab.start();
  const make = async (i) => {
    const draft = await own(
      {
        action: "prepare",
        request_id: "source-" + i,
        request: {
          raw: { title: "Test " + i, content: "示例推导 " + i, note_date: "2024-04-0" + i },
          wiki_updates: [
            {
              slug: "page-" + i,
              tags: ["电磁学", "高斯", "通量", "场"],
              markdown_body: "# 推导 " + i + "\n\n简单示例 {{colib:raw-citation}}",
            },
          ],
        },
      },
      false,
    );
    const { items } = await own({ action: "batch", draft_ids: [draft.id] });
    return { draft_id: draft.id, guard: items[draft.id].guard };
  };
  return { lab, own, peer, make };
}

async function finished(own) {
  for (let i = 0; i < 70; i++) {
    const shelf = await own({ action: "list" });
    if (["done", "stopped"].includes(shelf.publication?.state)) return shelf;
    await pause(120);
  }
  assert.fail("background publication timed out");
}
test("Private, guarded batch survives a lost reply. No Agent or peer may authorize it", async (t) => {
  const { own, peer, make } = await setup(t);
  const items = [await make(2), await make(1)];
  const other = await make(3);
  const data = { action: "publish_batch", batch_id: "batch-test-2025", items };
  await own(data, false, true);
  await peer(data, true, true);
  await own({ ...data, items: [items[0], items[0]] }, true, true);
  await own({ ...data, items: [items[0], { ...items[1], guard: "invalid" }] }, true, true);
  assert.equal((await own({ action: "list" })).published.length, 0);
  const accepted = await own(data);
  assert.equal(accepted.total, 2);
  assert.deepEqual(accepted.pending, [items[1].draft_id, items[0].draft_id]);
  await own(data);
  const s = await finished(own);
  assert.equal(s.publication.state, "done");
  assert.equal(s.published.length, 2);
  assert.deepEqual(
    s.pending.map((n) => n.id),
    [other.draft_id],
  );
  assert.equal((await own(data)).completed, 2);
  await own({ ...data, items: [other] }, true, true);
  assert.equal((await peer({ action: "list" })).publication, null);
  assert.equal((await own({ action: "list" }, false)).publication, undefined);
  await own({ action: "dismiss_batch", batch_id: data.batch_id });
  assert.equal((await own({ action: "list" })).publication, null);
  assert.equal((await own(data)).state, "done");
});

test("First manual save is idempotent including the edit handoff", async (t) => {
  const { own } = await setup(t);
  const request = {
    action: "prepare",
    request_id: "manual-test-01",
    operation: "publish",
    request: { raw: { title: "边界条件", content: "思考一个极限情形" } },
  };
  const initial = await own(request);
  const after = await own(request);
  assert.equal(after.id, initial.id);
  assert.ok(after.edit.ticket);
  assert.equal(after.edit.ticket, initial.edit.ticket);
  await own(
    { ...request, request: { raw: { title: "另一个题目", content: "不同内容" } } },
    true,
    true,
  );
  const s = await own({ action: "list" });
  assert.equal(s.pending.length, 1);
  assert.equal(s.clock.available, 49);
  assert.equal(s.published.length, 0);
});

// Deterministically reproduce restart boundaries on the isolated database.
// No timing assumptions about whether a Git commit happened before process exit.
for (const scenario of ["queued", "ambiguous", "receipt", "revoked", "changed"]) {
  test("Startup recovery · " + scenario, async (t) => {
    const { lab, own, make } = await setup(t);
    const items = [await make(1), await make(2)];
    if (scenario === "receipt") await own({ action: "confirm", ...items[0] });
    if (scenario === "changed")
      await own({ action: "request_edit", ...items[0], feedback: "请核对" });
    await lab.stop();
    execFileSync(
      process.env.PYTHON || (process.platform === "win32" ? "python" : "python3"),
      [
        "-I",
        "-B",
        "-c",
        "import sqlite3,sys\n" +
          "with sqlite3.connect(sys.argv[1]) as db:\n" +
          " dev=db.execute(\"SELECT id FROM member_devices WHERE member_id='conway'\").fetchone()[0]\n" +
          " dev = 'removed' if sys.argv[3]=='revoked' else dev\n" +
          " phase = 'writing' if sys.argv[3] in ('ambiguous','receipt') else 'queued'\n" +
          " db.execute(\"INSERT INTO note_publications(member_id,id,device,hash,items,total,state) VALUES('conway','test-restore-0001',?,'test',?,2,?)\",(dev,sys.argv[2],phase))",
        join(lab.cwd, "store", "state.db"),
        JSON.stringify(items),
        scenario,
      ],
      { windowsHide: true },
    );
    await lab.start();
    const shelf = await finished(own);
    const ok = scenario === "queued" || scenario === "receipt";
    assert.equal(shelf.publication.state, ok ? "done" : "stopped");
    assert.equal(shelf.published.length, ok ? 2 : 0);
    assert.equal(shelf.pending.length, ok ? 0 : 2);
  });
}
