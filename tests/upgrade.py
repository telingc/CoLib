"""Run a real v0.6.9 → v0.7.0 upgrade twice against synthetic local data.

    python tests/upgrade.py --previous path/to/0.6.9/colib --current target/release/colib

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

    def mcp(self, token, tool, *, reject=False, **args):
        data, _ = self.call(
            "/mcp",
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": tool, "arguments": args},
            },
            Authorization="Bearer " + token,
        )
        reply = json.loads(data)["result"]
        self.assertEqual(bool(reply.get("isError")), reject, reply.get("content"))
        return reply.get("structuredContent") if reject else reply["structuredContent"]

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

    def test_devices_originals_receipts_and_bounty_decisions_survive_upgrade(self):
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
        self.assertEqual(self.version(), "0.7.0")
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
        })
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
