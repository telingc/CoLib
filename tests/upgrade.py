"""Exercise the last two releases, rollback and re-upgrade against synthetic local data.

    python tests/upgrade.py --previous path/to/0.7.5/colib --current target/release/colib

The previous program only sees a disposable directory. The server is bound to
loopback, auto-push is off and neither client installers nor GitHub are used.
"""
import argparse
import json
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import unittest

from invitations import ServerCase, digest


class Upgrade(ServerCase):
    current = None

    @classmethod
    def setUpClass(cls):
        if not cls.current:
            raise unittest.SkipTest("Use --previous and --current to exercise two real releases")
        super().setUpClass()

    def bounty(self, token, bid, action="detail", **args):
        return self.mcp(token, "app_bounty", bounty_id=bid, action=action, **args)

    def head(self):
        return subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=self.store / "vault",
            env=self.env, timeout=5,
        )

    def inventory(self):
        vault = self.store / "vault"
        return {p.relative_to(vault): p.read_bytes() for p in vault.rglob("*.md")
                if ".git" not in p.parts and p.name not in ("INDEX.md", "LOG.md")}

    def version(self):
        return json.loads(self.call("/health")[0])["version"]

    def current_app(self, token, action, **args):
        data, _ = self.call("/mcp", {
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name":"app_notes", "arguments": {"action":action, **args}},
        }, Authorization="Bearer " + token, **{"X-CoLib-Version":"0.7.1","X-CoLib-Client":"Codex"})
        result = json.loads(data)["result"]
        self.assertFalse(result.get("isError"), result.get("content"))
        self.assertFalse(result.get("structuredContent"))
        return result["_meta"]

    def approve(self, token, draft):
        view = self.current_app(token, "get", draft_id=draft["id"])
        self.assertFalse(view["stale"], view)
        return self.current_app(token, "confirm", draft_id=draft["id"], guard=view["guard"])

    def notebook_upgrade(self):
        old = self.binary
        previous = self.version()
        owner = self.add("owner", "--admin")
        win = self.add("writer")
        self.authorized(win, **{"X-CoLib-Platform":"Windows", "X-CoLib-Client":"Codex", "X-CoLib-Version":"0.7.0"})
        ticket, _ = self.request_device(win, "writer")
        mac = "clb_writer_" + secrets.token_hex(20)
        self.call("/api/join", {"invite": ticket, "token_hash": digest(mac)})
        self.devices(win, "rename", id=self.devices(mac)["devices"][0]["id"], name="MacBook")
        private_invite = self.invite("another")
        req = {"request_id":"prior-original",
               "raw":{"title":"Orbit", "content":"# 原稿\r\n\r\n旧版第一稿  \r\n", "note_date":"2020-02-29"},
               "wiki_updates":[{"slug":"orbit", "tags":["轨道","orbit","力场","周期"],
                                "markdown_body":"# 轨道\n\n初始页面 {{colib:raw-citation}}"}]}
        first = self.mcp(win, "commit", **req)
        new = self.mcp(mac, "commit", request_id="prior-edit", raw={
            "title":"Orbit", "content":"# 原稿\n\n修订过的第二稿", "revision_of":first["raw_path"]},
            wiki_updates=[{**req["wiki_updates"][0],"slug":"orbit-revision"}])
        bid = self.mcp(owner, "commit", bounty={"action":"open","title":"初值是否唯一？"})["bounty_id"]
        self.bounty(win, bid, "claim")
        answered = self.bounty(win, bid, "submit", message="需要补充边界条件。")["bounty"]
        sid = answered["answers"]["threads"][0]["submission_id"]
        accepted = self.bounty(owner, bid, "accept", submission_id=sid)["bounty"]
        initial, initial_head = self.inventory(), self.head()
        self.start_server(self.current)
        self.assertIn(self.version(),("0.7.1","0.7.2","0.7.3","0.7.4","0.7.5","0.7.6"))
        current = self.version()
        self.assertNotEqual(current, previous)
        self.assertEqual(self.inventory(),initial)
        self.assertEqual(self.head(),initial_head)
        self.assertEqual(len(self.devices(win)["devices"]),2)
        self.assertEqual(self.bounty(mac,bid)["bounty"]["answers"],accepted["answers"])
        self.assertEqual(self.mcp(mac,"commit",**req),first)
        self.assertEqual(self.current_app(mac,"list")["published"][0]["version"],2)
        self.assertEqual(self.current_app(owner,"list")["published"],[])
        self.call("/api/join", {"invite":private_invite})

        proposal = self.mcp(win,"notes",action="prepare", operation="withdraw",target=new["raw_path"])
        self.assertEqual(proposal["impact"]["pages"][0]["policy"],"hide")
        private = self.mcp(win,"notes",action="prepare",request={"raw":{
            "title":"尚未共享","content":"PRIVATE_MARKER_DO_NOT_PUBLISH"}})
        self.assertEqual(self.head(),initial_head)
        self.assertEqual(self.inventory(),initial)
        self.start_server(self.current)
        self.assertEqual(self.approve(mac,proposal)["operation"],"withdraw")
        self.assertEqual(len(self.current_app(win,"list")["withdrawn"]),1)
        self.assertEqual(self.mcp(win,"notes",action="status",request_ids=["prior-edit"])["statuses"]["prior-edit"],"withdrawn")
        after, after_head = self.inventory(), self.head()
        # Binary-only rollback must keep the live database, drafts, current
        # head, active devices and personal archives intact.
        self.start_server(old)
        self.assertEqual(self.version(),previous)
        self.assertEqual(self.inventory(),after)
        self.assertEqual(self.head(),after_head)
        self.assertEqual(self.mcp(win,"locate")["entries"],[])
        self.assertEqual(len(self.devices(mac)["devices"]),2)
        self.assertEqual(self.bounty(mac,bid)["bounty"]["answers"],accepted["answers"])
        self.mcp(win,"read",targets=[first["raw_path"]],reject=True)
        # A brand-new, independent note written during a rollback must survive.
        other = self.mcp(owner,"commit",raw={"title":"Late","content":"# 迟到的新稿\n\n由另一位作者发布。"},
            wiki_updates=[{**req["wiki_updates"][0],"slug":"late"}])
        self.start_server(self.current)
        self.assertEqual(self.version(),current)
        self.assertEqual(self.current_app(mac,"list")["pending"][0]["id"],private["id"])
        restored=self.mcp(mac,"notes",action="prepare",operation="restore",target=first["raw_path"])
        self.assertEqual(self.approve(win,restored)["operation"],"restore")
        now=self.inventory()
        for path, text in initial.items():
            self.assertEqual(now[path],text)
        self.assertIn(Path(other["raw_path"]),now)
        self.assertEqual(self.mcp(win,"locate",view="receipt",request_id="prior-edit")["receipt"],new)
        self.assertFalse(any(b"PRIVATE_MARKER_DO_NOT_PUBLISH" in text for text in now.values()))
        self.assertEqual(self.mcp(mac,"read",targets=[first["raw_path"]])["items"][0]["latest_raw"],new["raw_path"])
        self.stop_server()
        with sqlite3.connect(self.store/"state.db") as db:
            self.assertEqual(db.execute("PRAGMA integrity_check").fetchone(),("ok",))
            self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(),[])
            self.assertEqual(db.execute("select count(*) from note_journal").fetchone(),(0,))
        db.close()

    def test_devices_originals_receipts_and_bounty_decisions_survive_upgrade(self):
        if self.version() in ("0.7.0","0.7.1","0.7.2","0.7.3","0.7.4","0.7.5"):
            return self.notebook_upgrade()
        self.assertEqual(self.version(), "0.6.9")
        owner = self.add("owner", "--admin")
        win = self.add("writer")
        self.authorized(win, **{
            "X-CoLib-Platform": "Windows", "X-CoLib-Client": "Codex", "X-CoLib-Version": "0.6.9",
        })
        ticket, _ = self.request_device(win, "writer")
        mac = "clb_writer_" + secrets.token_hex(20)
        self.call("/api/join", {"invite": ticket, "token_hash": digest(mac)})
        self.devices(win, "rename", id=self.devices(mac)["devices"][0]["id"], name="MacBook")
        invitation = self.invite("fresh")
        original = "# 手算\n\n$V=0$，含边界条件。\n"
        req = {
            "request_id": "upgrade-orbit",
            "raw": {"title": "potential", "content": original, "note_date": "2020-02-29"},
            "wiki_updates": [{
                "slug": "potential",
                "tags": ["轨道", "边界", "电势", "力场"],
                "markdown_body": "# 电势\n\n有界区域 {{colib:raw-citation}}",
            }],
        }
        saved = self.mcp(win, "commit", **req)
        page = self.mcp(mac, "read", targets=["potential"])["items"][0]

        def reviewed(title):
            bounty = {"action": "open", "title": title, "reward": "coffee",
                      "markdown_body": "## 条件\n\n参考 [[potential]]。"}
            bid = self.mcp(owner, "commit", bounty=bounty)["bounty_id"]
            info = self.bounty(win, bid)["bounty"]
            self.bounty(win, bid, "claim")
            self.mcp(mac, "commit", bounty={
                "action": "review", "verdict": "pass", "bounty_id": bid,
                "body_sha": info["body_sha"], "resolution": "已核对边界条件",
                "solution_slug": "potential", "solution_sha": page["base_sha"],
            })
            return bid, self.bounty(mac, bid)["bounty"]["assessment"]["id"], info["body_sha"]

        archived, review, _ = reviewed("已归档的问题")
        self.bounty(win, archived, "archive", review_id=review)
        pending, old_review, body = reviewed("只完成了评阅的问题")
        before, initial_head = self.inventory(), self.head()
        self.start_server(self.current)
        self.assertIn(self.version(), ("0.7.0","0.7.1","0.7.2","0.7.3","0.7.4","0.7.5","0.7.6"))
        for device in [win, mac]:
            self.authorized(device)
            devices = self.devices(device)
            self.assertFalse(devices["online"]["enabled"])
            self.assertEqual(len(devices["devices"]), 2)
            self.assertIn("MacBook", [d["name"] for d in devices["devices"]])
        self.call("/api/join", {"invite": invitation})
        self.assertEqual(self.mcp(mac, "commit", **req), saved)
        self.assertEqual(self.mcp(win, "read", targets=[saved["raw_path"]])["items"][0]["markdown"], original)
        self.assertEqual(self.bounty(mac, archived)["bounty"]["status"], "solved")
        old = self.bounty(win, pending)["bounty"]
        self.assertEqual(old["status"], "reviewed")
        self.assertEqual(old["assessment"]["id"], old_review)
        self.assertFalse(old.get("answers"))
        self.bounty(mac, pending, "archive", review_id=old_review, reject=True)
        self.assertEqual(self.inventory(), before)
        self.assertEqual(self.head(), initial_head)

        # The author must now accept the actual submitted answer. Old AI
        # assessments are still visible but no longer unlock archiving.
        sent = self.bounty(win, pending, "submit", body_sha=body, message="由连通性可知。")
        sid = sent["bounty"]["answers"]["threads"][0]["submission_id"]
        accepted = self.bounty(owner, pending, "accept", submission_id=sid)["bounty"]
        self.assertEqual(accepted["status"], "claimed")
        notice = next(n["id"] for n in self.mcp(mac, "notifications")["items"] if n["kind"] == "accept")
        self.assertTrue(self.bounty(mac, pending, notice_id=notice)["celebrate"])
        new = self.mcp(mac, "commit", raw={
            "title": "potential", "revision_of": saved["raw_path"], "content": original + "\n第二稿",
        }, wiki_updates=[dict(req["wiki_updates"][0], base_sha=saved["wiki_pages"][0]["base_sha"],
                             markdown_body="# 电势\n\n第二稿 {{colib:raw-citation}}")])
        self.assertEqual(new["raw_revision"]["number"], 2)
        after, second_head = self.inventory(), self.head()
        self.start_server(self.current)
        self.assertFalse(self.bounty(win, pending, notice_id=notice)["celebrate"])
        self.assertEqual(self.bounty(mac, pending)["bounty"]["answers"], accepted["answers"])
        self.assertEqual(self.mcp(win, "read", targets=[saved["raw_path"]])["items"][0]["latest_raw"], new["raw_path"])
        self.assertEqual(self.inventory(), after)
        self.assertEqual(self.head(), second_head)
        self.bounty(owner, pending, "archive", answers_sha=accepted["answers"]["sha"])
        self.assertEqual(self.bounty(win, pending)["bounty"]["status"], "solved")
        self.stop_server()
        with sqlite3.connect(self.store / "state.db") as db:
            self.assertEqual(db.execute("PRAGMA integrity_check").fetchone(), ("ok",))
            self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])
        db.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous", type=Path, required=True)
    parser.add_argument("--current", type=Path, default=Path("target/release") /
                        ("colib.exe" if os.name == "nt" else "colib"))
    options = parser.parse_args()
    Upgrade.binary = options.previous.resolve(strict=True)
    Upgrade.current = options.current.resolve(strict=True)
    unittest.main(argv=["upgrade"], verbosity=2)
