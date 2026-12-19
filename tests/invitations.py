"""Use a disposable server, no real users, notes or client settings."""
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from io import BytesIO
import json
import os
import re
import secrets
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import unittest
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parent.parent
DEFAULT = ROOT / "target/debug" / ("colib.exe" if os.name == "nt" else "colib")
BIN = Path(os.environ.get("COLIB_TEST_BINARY", DEFAULT)).resolve()
LOCAL = build_opener(ProxyHandler({}))


def digest(value):
    return sha256(value.encode()).hexdigest()


class ServerCase(unittest.TestCase):
    binary = BIN
    server = None

    @classmethod
    def setUpClass(cls):
        temp = TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.base = Path(temp.name)
        cls.store = cls.base / "data"
        override = cls.store / "prompts/skill/SKILL.md"
        override.parent.mkdir(parents=True)
        override.write_text("private-override-sentinel", encoding="utf-8")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        cls.url = f"http://127.0.0.1:{port}"
        cls.env = {k: v for k, v in os.environ.items() if not k.startswith("COLIB_")}
        cls.env.update(COLIB_PUBLIC_URL=cls.url, COLIB_PORT=str(port), COLIB_DATA_DIR=str(cls.store),
                       COLIB_GIT_AUTO_PUSH="false", PYTHONUTF8="1", NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        if os.name == "nt":
            cls.env["PSModulePath"] = os.path.join(os.environ["SystemRoot"], r"System32\WindowsPowerShell\v1.0\Modules")
        cls.addClassCleanup(cls.stop_server)
        cls.start_server(cls.binary)

    @classmethod
    def stop_server(cls):
        if cls.server is not None:
            cls.server.terminate()
            cls.server.wait(timeout=8)
            cls.server = None

    @classmethod
    def start_server(cls, binary):
        cls.stop_server()
        cls.binary = binary
        cls.server = server = subprocess.Popen(
            [binary, "serve"], cwd=cls.base, env=cls.env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        for _ in range(100):
            if server.poll() is not None:
                raise RuntimeError("test server stopped")
            try:
                with LOCAL.open(cls.url + "/health", timeout=1) as response:
                    if response.status == 200:
                        break
            except OSError:
                time.sleep(.05)
        else:
            raise RuntimeError("test server did not start")

    def cli(self, *args, success=True):
        proc = subprocess.run([self.binary, "member", *args], cwd=self.base, env=self.env, capture_output=True, timeout=8)
        self.assertEqual(proc.returncode == 0, success, proc.stderr.decode(errors="replace"))
        return proc.stdout.decode("utf-8")

    def call(self, path, data=None, status=200, **headers):
        body = None if data is None else json.dumps(data).encode()
        req = Request(self.url + path, data=body, headers={"Content-Type": "application/json", **headers})
        try:
            res = LOCAL.open(req, timeout=10)
        except HTTPError as exc:
            res = exc
        with res:
            self.assertEqual(res.status, status)
            return res.read(), res.headers

    def invite(self, name):
        link = self.cli("invite", name, "--name", "共学成员").strip().splitlines()[-1]
        self.assertTrue(link.startswith(self.url + "/join#clj_" + name + "_"))
        return link.split("#")[1]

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

    def rpc(self, token, action, member=None, **extra):
        args = {"action": action, **extra}
        if member:
            args["member_id"] = member
        reply, _ = self.call("/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                              "params": {"name": "app_invite", "arguments": args}},
                              Authorization="Bearer " + token)
        return json.loads(reply)["result"]

    def add(self, member, *flags):
        return self.cli("add", member, *flags).split("bearer_token : ")[1].split()[0]

    def authorized(self, token, status=200, **headers):
        return self.call("/mcp", {"jsonrpc":"2.0", "id":1, "method":"tools/list"},
                         status, Authorization="Bearer " + token, **headers)

    def devices(self, token, action="list", ok=True, **fields):
        args = {"action": action, **fields}
        result, _ = self.call("/mcp", {
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": {"name": "app_devices", "arguments": args},
        }, Authorization="Bearer " + token)
        receipt = json.loads(result)["result"]
        self.assertEqual(not receipt.get("isError", False), ok, receipt.get("content"))
        if ok:
            self.assertNotIn("structuredContent", receipt)
        self.assertNotIn(digest(token), str(receipt))
        self.assertNotIn("clb_", str(receipt))
        if ok:
            self.assertEqual(receipt["content"], [])
            return receipt["_meta"]

    def request_device(self, token, member, approve=True):
        proof = secrets.token_hex(24)
        challenge = digest("device:" + proof)
        register = {"action": "register_device", "platform": "macOS", "challenge": challenge}
        reply, headers = self.call("/api/pair", register)
        self.assertIn("no-store", headers["Cache-Control"])
        code = json.loads(reply)["code"]
        self.assertRegex(code, r"^[A-F0-9]{10}$")
        poll = {"action": "check_device", "proof": proof}
        self.call("/api/pair", poll, 202)
        self.call("/api/pair", {"action": "claim", "proof": proof}, 202)
        ticket = "cld_" + member + "_" + proof
        self.call("/api/join", {"invite": ticket}, 410)
        inspected = self.devices(token, "inspect", code=code.lower()[:5]+" "+code[5:])["request"]
        self.assertEqual(inspected["platform"], "macOS")
        self.assertEqual(inspected["challenge"], challenge)
        self.devices(token, "approve", code=code, challenge="0"*64, ok=False)
        if approve:
            self.devices(token, "approve", code=code, challenge=challenge)
            self.devices(token, "approve", code=code, challenge=challenge, ok=False)
            self.devices(token, "inspect", code=code, ok=False)
            approved, _ = self.call("/api/pair", poll)
            self.assertEqual(json.loads(approved), {"kind": "device", "member_id": member})
            self.call("/api/join", {"invite": "cld_not_this_user_" + proof}, 410)
            self.call("/api/join", {"invite": ticket})
        return ticket, code


class Invitations(ServerCase):
    def test_links_and_zip_privacy(self):
        code = self.invite("download")
        html, headers = self.call("/join")
        self.assertNotIn(code.encode(), html)
        self.assertEqual(sha256(html).digest(), sha256((ROOT / "web/dist/join.html").read_bytes()).digest())
        self.assertIn(b'data-slot="card"', html)
        self.assertIn(b'href="./install/CoLib.zip"', html)
        self.assertNotIn(b"<!--join-card-->", html)
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertEqual(headers["Referrer-Policy"], "no-referrer")
        self.assertIn("frame-ancestors 'none'", headers["Content-Security-Policy"])
        path = "/install/CoLib.zip"
        public, h = self.call(path, Host="untrusted.invalid")
        self.call(path, status=304, **{"If-None-Match": h["ETag"]})
        self.assertNotIn(code.encode(), public)
        self.assertNotIn(b"private-override-sentinel", public)
        with ZipFile(BytesIO(public)) as kit:
            self.assertNotIn("invitation.txt", kit.namelist())
            kit_data = json.loads(kit.read("client.json"))
            self.assertIn(f'>v{kit_data["version"]}</span>'.encode(), html)
            self.assertEqual(kit_data["url"], self.url)
            self.assertEqual(kit_data["skill"]["references/agent-guide.md"],
                             (Path(__file__).resolve().parents[1] / "AGENT_GUIDE.md").read_text("utf-8"))
        self.call(path, {"invite": "invalid"}, 410)
        for _ in range(2):
            personal, headers = self.call(path, {"invite": code})
            self.assertIn("no-store", headers["Cache-Control"])
            with ZipFile(BytesIO(personal)) as kit:
                self.assertEqual(kit.read("invitation.txt").decode(), code)
                self.assertNotIn(b"private-override-sentinel", kit.read("client.json"))
        self.assertNotIn("download", self.cli("list"))
        self.call("/api/join", {"invite": "x" * 2048}, 413)
        self.call("/api/join", {"invite": code, "admin": True}, 422)
        self.assertNotIn(code.encode(), (self.store / "state.db").read_bytes())
        self.assertNotIn(code.encode(), (self.store / "state.db-wal").read_bytes())

    def test_admin_only_private_receipts_and_stale_cancel(self):
        def rpc(token, action, cancel_id=None):
            args = {"action": action, "member_id": "fresh"}
            if cancel_id:
                args["cancel_id"] = cancel_id
            data = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": {"name": "app_invite", "arguments": args}}
            response, _ = self.call("/mcp", data, Authorization="Bearer " + token)
            return json.loads(response)["result"]

        ordinary = self.cli("add", "ordinary").split("bearer_token : ")[1].split()[0]
        admin = self.cli("add", "admin", "--admin").split("bearer_token : ")[1].split()[0]
        self.assertTrue(rpc(ordinary, "issue")["isError"])
        result = rpc(admin, "issue")
        self.assertNotIn("clj_", str(result["content"]))
        self.assertNotIn("clj_", str(result.get("structuredContent")))
        first = result["_meta"]
        second = rpc(admin, "issue")["_meta"]
        self.assertNotEqual(first, second)
        self.assertFalse(rpc(admin, "cancel", first["cancel_id"])["structuredContent"]["cancelled"])
        code = second["invitation_url"].split("#")[1]
        self.call("/api/join", {"invite": code})
        self.assertTrue(rpc(ordinary, "cancel", second["cancel_id"])["isError"])
        self.assertTrue(rpc(admin, "cancel", second["cancel_id"])["structuredContent"]["cancelled"])
        self.call("/api/join", {"invite": code}, 410)

    def test_device_link_remove_and_legacy_restart(self):
        member = "multi_device"
        old = self.add(member)
        other = self.add("other_device", "--admin")
        self.authorized(old, **{"X-CoLib-Platform": "Windows", "X-CoLib-Client": "Codex",
                               "X-CoLib-Version": "0.6.8"})
        self.call("/api/pair", {"action": "register_device", "challenge": "0"*64, "platform": "web"}, 400)
        ticket, _ = self.request_device(old, member)
        self.call("/api/join", {"invite": ticket, "token_hash": digest(old)}, 410)
        new = f"clb_{member}_" + "c"*40
        self.call("/api/join", {"invite": ticket, "token_hash": digest(new)})
        self.call("/api/join", {"invite": ticket, "token_hash": digest(new)}, 410)
        self.authorized(old)
        self.authorized(new)
        current, prior = self.devices(new)["devices"]
        self.assertTrue(current["current"])
        self.assertFalse(prior["current"])
        self.assertEqual([current["platform"], prior["platform"]], ["macOS", "Windows"])
        self.devices(new, "remove", id=current["id"], ok=False)
        self.devices(other, "remove", id=prior["id"], ok=False)
        self.devices(other, "rename", id=current["id"], name="not mine", ok=False)
        self.devices(new, "rename", id=current["id"], name="bad\nname", ok=False)
        self.devices(old, "rename", id=current["id"], name="MacBook")
        self.assertEqual(self.devices(new)["devices"][0]["name"], "MacBook")
        pending, _ = self.request_device(old, member)
        self.devices(new, "remove", id=prior["id"])
        self.call("/api/join", {"invite": pending}, 410)
        self.authorized(old, 401)
        self.authorized(new)
        self.cli("list")  # Reopen the same DB and run the legacy migration a second time.
        self.authorized(old, 401)
        self.assertEqual(len(self.devices(new)["devices"]), 1)

    def test_device_expiry_race_and_recovery(self):
        member = "recovery_devices"
        admin = self.add("device_admin", "--admin")
        first = self.add(member)
        expired, stale = self.request_device(first, member, approve=False)
        with sqlite3.connect(self.store / "state.db") as db:
            db.execute("UPDATE device_requests SET expires=0 WHERE code=?", (stale,))
        db.close()
        self.devices(first, "inspect", code=stale, ok=False)
        self.call("/api/join", {"invite": expired}, 410)
        ticket, _ = self.request_device(first, member)
        candidates = ["clb_" + member + "_" + char*40 for char in "12"]
        def redeem(value):
            body = json.dumps({"invite": ticket, "token_hash": digest(value)}).encode()
            try:
                with LOCAL.open(Request(self.url+"/api/join", data=body,
                                      headers={"Content-Type": "application/json"}), timeout=10) as r:
                    return r.status
            except HTTPError as error:
                with error:
                    return error.code
        with ThreadPoolExecutor(max_workers=2) as workers:
            results = list(workers.map(redeem, candidates))
        self.assertEqual(sorted(results), [200, 410])
        linked = candidates[results.index(200)]
        pending, _ = self.request_device(linked, member)
        reset = self.rpc(admin, "reinvite", member)["_meta"]["invitation_url"].split("#")[1]
        self.call("/api/join", {"invite": reset, "token_hash": digest(linked)}, 410)
        self.authorized(first)
        self.authorized(linked)
        fresh = f"clb_{member}_" + "3"*40
        self.call("/api/join", {"invite": reset, "token_hash": digest(fresh)})
        self.call("/api/join", {"invite": pending}, 410)
        self.authorized(first, 401)
        self.authorized(linked, 401)
        self.authorized(fresh)
        self.assertEqual(len(self.devices(fresh)["devices"]), 1)
        alias, _ = self.request_device(fresh, member)
        self.rpc(admin, "disable", member)
        self.call("/api/join", {"invite": alias}, 410)
        self.authorized(fresh, 401)

    def test_zip_add_device(self):
        old = self.add("portable_mac")
        home = self.base / "portable_device"
        kit = home / "kit"
        with ZipFile(BytesIO(self.call("/install/CoLib.zip")[0])) as archive:
            archive.extractall(kit)
        cmd = [sys.executable, kit / "install.py", "--home-dir", home, "--client", "both",
               "--codex-mode", "skill", "--add-device"]
        with subprocess.Popen(cmd, cwd=kit, env=self.env, text=True, encoding="utf-8",
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                line = proc.stdout.readline()
                match = re.search(r"\b([0-9A-F]{5}) ([0-9A-F]{5})\b", line)
                self.assertIsNotNone(match, line)
                code = "".join(match.groups())
                request = self.devices(old, "inspect", code=code)["request"]
                self.devices(old, "approve", code=code, challenge=request["challenge"])
                out, err = proc.communicate("y\n", timeout=15)
                self.assertEqual(proc.returncode, 0, err)
                self.assertNotIn("clb_", out+err)
            finally:
                if proc.poll() is None:
                    proc.kill()
        new = json.loads((home / ".colib/credentials.json").read_text("utf-8"))["token"]
        self.assertNotEqual(old, new)
        self.authorized(old)
        self.authorized(new)
        self.assertEqual(len(self.devices(old)["devices"]), 2)
        self.assertIn("X-CoLib-Platform", (home / ".codex/config.toml").read_text("utf-8"))

    def test_admin_renew_disable_and_restore(self):
        admin = self.add("owner", "--admin")
        name = "rejoined"
        previous = self.add(name, "--name", "Old Name", "--color", "#123456")
        for action in ("list", "disable", "reinvite", "restore"):
            self.assertTrue(self.rpc(previous, action, name)["isError"])
        for action in ("disable", "reinvite", "restore"):
            self.assertTrue(self.rpc(admin, action, "owner")["isError"])
        self.assertTrue(self.rpc(admin,"reinvite","unknown")["isError"])
        self.assertTrue(self.rpc(admin,"restore",name)["isError"])
        self.assertTrue(self.rpc(admin,"issue",name)["isError"])

        def status():
            reply = self.rpc(admin,"list")
            self.assertNotIn("clb_",str(reply))
            self.assertNotIn("clj_",str(reply))
            self.assertNotIn("token_hash",str(reply))
            self.assertNotIn(digest(previous),str(reply))
            self.assertNotIn("structuredContent",reply)
            self.assertEqual(reply["content"],[])
            return next(m for m in reply["_meta"]["members"] if m["id"]==name)

        self.authorized(previous, **{"X-CoLib-Client":"Codex","X-CoLib-Version":"0.5.99"})
        member = status()
        self.assertEqual(member["client"], "Codex")
        self.assertEqual(member["version"], "0.5.99")
        self.assertIsInstance(member["last_seen"],int)
        self.assertIsNone(member["activated_at"])
        self.assertEqual(member["color"], "#123456")
        first = self.rpc(admin,"reinvite",name)["_meta"]
        self.assertEqual(status()["pending"],"replace")
        second = self.rpc(admin,"reinvite",name)["_meta"]
        self.assertFalse(self.rpc(admin,"cancel",name,cancel_id=first["cancel_id"])["structuredContent"]["cancelled"])
        self.call("/api/join", {"invite":first["invitation_url"].split("#")[1]},410)
        self.authorized(previous)
        self.assertTrue(self.rpc(admin,"cancel",name,cancel_id=status()["cancel_id"])["structuredContent"]["cancelled"])
        self.call("/api/join", {"invite":second["invitation_url"].split("#")[1]},410)
        self.authorized(previous)
        expiring=self.cli("reinvite",name).strip().split("#")[-1]
        with sqlite3.connect(self.store / "state.db") as db:
            db.execute("UPDATE member_invitations SET expires_at=1 WHERE member_id=?", (name,))
        db.close()
        self.call("/api/join",{"invite":expiring},410)
        self.authorized(previous)

        code = self.rpc(admin,"reinvite",name)["_meta"]["invitation_url"].split("#")[1]
        self.call("/api/join", {"invite":code,"token_hash":digest(previous)},410)
        self.authorized(previous)
        self.call("/install/CoLib.zip",{"invite":code})
        self.authorized(previous)
        new = f"clb_{name}_" + "a"*40
        self.call("/api/join",{"invite":code,"token_hash":digest(new)})
        self.authorized(previous,401)
        self.authorized(new)
        member = status()
        self.assertEqual((member["display_name"],member["role"],member["color"]),("Old Name","member","#123456"))
        self.assertIsNone(member["pending"])
        self.assertIsInstance(member["activated_at"],int)
        code = self.rpc(admin,"reinvite",name)["_meta"]["invitation_url"].split("#")[1]
        self.assertTrue(self.rpc(admin,"disable",name)["structuredContent"]["disabled"])
        self.authorized(new,401)
        self.call("/api/join", {"invite":code},410)
        self.assertTrue(status()["revoked"])
        self.assertTrue(self.rpc(admin,"reinvite",name)["isError"])
        restore = self.rpc(admin,"restore",name)["_meta"]["invitation_url"].split("#")[1]
        self.authorized(new,401)
        self.assertTrue(status()["revoked"])
        restored=f"clb_{name}_"+"b"*40
        self.call("/api/join",{"invite":restore,"token_hash":digest(restored)})
        self.authorized(new,401)
        self.authorized(restored)
        self.assertFalse(status()["revoked"])
        pending=self.cli("reinvite",name).strip().split("#")[-1]
        self.cli("rotate",name)
        self.call("/api/join",{"invite":pending},410)

    def test_legacy_database_preserves_identities_and_outstanding_links(self):
        # Simulate the exact 0.5.1 table, including a live, unconsumed link.
        folder = self.base / "migration"
        folder.mkdir()
        old_link = "clj_legacy_" + "d" * 48
        db = sqlite3.connect(folder / "state.db")
        try:
            with db:
                db.execute("""CREATE TABLE member_invitations (
                        member_id TEXT PRIMARY KEY,display_name TEXT NOT NULL,
                        invite_hash TEXT NOT NULL UNIQUE,expires_at INTEGER NOT NULL)""")
                db.execute("INSERT INTO member_invitations VALUES(?,?,?,?)",
                           ("legacy", "Old invite", digest(old_link), int(time.time())+3600))
            for _ in range(2):
                proc = subprocess.run([BIN, "--data-dir", folder, "member","list"],
                                      cwd=folder,env=self.env,capture_output=True,timeout=12)
                self.assertEqual(proc.returncode,0)
            record = db.execute("SELECT invite_hash,kind FROM member_invitations WHERE member_id='legacy'").fetchone()
            self.assertEqual(record,(digest(old_link),"join"))
            self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(),[])
        finally:
            db.close()

    def test_earlier_notices_are_private_paged_and_read_only(self):
        token = self.add("many_notices")
        other = self.add("notice_other", "--admin")
        with sqlite3.connect(self.store / "state.db") as db:
            db.executemany(
                "INSERT INTO inbox(member_id,actor_id,kind,target,title,created_at,seen,event) "
                "VALUES('many_notices','peer','wiki','page',?,'2025-01-01',?,?)",
                [(str(i), i % 2, str(i)) for i in range(85)],
            )
        db.close()
        unread = self.mcp(token, "notifications")
        self.assertEqual(unread["unread"], 43)
        self.assertEqual(len(unread["items"]), 40)
        tail = self.mcp(token, "notifications", after=unread["next"])
        self.assertEqual([n["title"] for n in tail["items"]], ["4", "2", "0"])
        self.assertNotIn("next", tail)
        foreign = self.mcp(other, "notifications", after=unread["next"], unread_only=False)
        self.assertEqual(foreign["items"], [])
        for bad in ["", "-1", "2-10", "0-0", "1-abc", None, []]:
            self.mcp(token, "notifications", after=bad, reject=True)

        board = self.mcp(token, "app_sync")
        page = board["inbox"]
        self.assertEqual(page["cursor"], unread["cursor"])
        messages = page["items"].copy()
        while page.get("next"):
            page = self.mcp(token, "notifications", after=page["next"], unread_only=False)
            self.assertEqual(unread["cursor"], page["cursor"])
            messages.extend(page["items"])
            self.assertLessEqual(len(messages), 85)
        expected = [*range(84, -1, -2), *range(83, -1, -2)]
        self.assertEqual([int(n["title"]) for n in messages], expected)
        unchanged = self.mcp(token, "app_sync", since=board["revision"], inbox_cursor=unread["cursor"])["inbox"]
        self.assertNotIn("items", unchanged)
        self.assertEqual(unchanged["unread"], 43)
        marked = self.mcp(token, "app_seen", id=messages[0]["id"], through=True)
        self.assertEqual(marked["unread"], 0)
        earlier = self.mcp(token, "notifications", after=marked["next"], unread_only=False)
        self.assertEqual(earlier["items"][0]["title"], "44")
        self.assertEqual(self.mcp(token, "notifications")["items"], [])

    def test_visible_time_opt_in_is_private_and_never_updates_the_board(self):
        token = self.add("online_test")
        other = self.add("unrelated_admin", "--admin")
        tab = secrets.token_hex(16)
        def poll():
            reply,_ = self.call("/mcp", {"jsonrpc":"2.0","id":8,"method":"tools/call",
                "params":{"name":"app_sync","arguments":{"visible_tab":tab}}}, Authorization="Bearer " + token)
            return json.loads(reply)["result"]["structuredContent"]
        initial = poll()
        self.assertNotIn("time_enabled",initial)
        self.assertFalse(self.devices(token)["online"]["enabled"])
        self.devices(token,"time_enable")
        live = poll()
        self.assertTrue(live["time_enabled"])
        self.assertNotIn("time_paused",live)
        self.assertNotIn("online",live)
        self.assertNotIn("last_at",live)
        self.assertNotIn(tab,str(live))
        self.devices(token,"time_stop",visible_tab="not-a-tab",ok=False)
        self.assertFalse(self.devices(other, member_id="online_test")["online"]["enabled"])
        time.sleep(1.05)
        self.devices(token,"time_stop",visible_tab=tab)
        recorded = self.devices(token,"time_pause")["online"]
        self.assertGreaterEqual(recorded["total"],1)
        self.assertFalse(recorded["enabled"])
        self.assertEqual(self.devices(other)["online"]["total"],0)
        self.assertEqual(self.devices(token,"time_clear")["online"]["total"],0)
        final = poll()
        self.assertNotIn("time_enabled",final)
        self.assertEqual(initial["revision"],final["revision"])

    def test_bundled_import_script_recovers_real_receipt_and_submits_one_revision(self):
        token = self.add("import_test")
        def call(name, arguments):
            reply,_ = self.call("/mcp", {"jsonrpc":"2.0", "id":88,"method":"tools/call",
                "params":{"name":name,"arguments":arguments}},Authorization="Bearer " + token)
            result = json.loads(reply)["result"]
            self.assertNotIn("isError",result)
            return result["structuredContent"]
        scope = call("locate", {"view":"guide","section":"upload"})["import_scope"]
        with TemporaryDirectory() as lab:
            base = Path(lab)
            notes = base / "笔记"
            notes.mkdir()
            original = notes / "2020-02-29-轨道.md"
            original.write_text("# 轨道\n\n第一版。\n",encoding="utf-8")
            kit = ZipFile(BytesIO(self.call("/install/CoLib.zip")[0]))
            program = base / "inspect-notes.py"
            program.write_text(json.loads(kit.read("client.json"))["skill"]["scripts/inspect-notes.py"],encoding="utf-8")
            def local(*args):
                return json.loads(subprocess.check_output([sys.executable,"-I","-B",program,notes,
                    "--state-dir",base / "local","--scope",scope,*args],env=self.env))
            plan = local("--init","--plan")["plan"][0]
            request = local("--begin",plan["path"],"--sha256",plan["sha256"])
            self.assertEqual(request["state"],"prepared")
            payload = {"request_id":request["request_id"],"raw":{"title":"orbit",
                       "note_date":request["note_date"],"content":original.read_text("utf8")}}
            payload["wiki_updates"]=[{"slug":"orbit","tags":["推导","天文","轨道","力场"],
                "markdown_body":"# 轨道\n\n{{colib:raw-citation}}"}]
            call("commit",payload)
            interrupted = local("--plan")["plan"][0]["import"]
            self.assertEqual(interrupted["state"],"pending")
            reply = call("locate",{"view":"receipt","request_id":interrupted["request_id"]})["receipt"]
            local("--finish",interrupted["request_id"],"--raw-path",reply["raw_path"],
                  "--commit-hash",reply["commit_hash"])
            self.assertEqual(local("--plan")["progress"],{"saved":1})
            original.write_text("# 轨道\n\n第二版。\n",encoding="utf-8")
            edited = local("--plan")["plan"][0]
            self.assertEqual(edited["import"]["state"],"changed")
            parent = edited["import"]["raw_path"]
            second = local("--begin",edited["path"],"--sha256",edited["sha256"],"--revision-of",parent)
            new = call("commit",{"request_id":second["request_id"],"raw":{"title":"orbit",
                         "revision_of":second["revision_of"],"content":original.read_text("utf8")},
                         "wiki_updates":[dict(payload["wiki_updates"][0],base_sha=reply["wiki_pages"][0]["base_sha"],
                                              markdown_body="# 轨道\n\n第二版 {{colib:raw-citation}}")]})
            self.assertEqual(new["raw_revision"]["number"],2)
            local("--finish",second["request_id"],"--raw-path",new["raw_path"])
            self.assertEqual(local("--plan")["progress"],{"saved":1})
            check = call("read",{"targets":[parent,new["raw_path"]],"pin_to_panel":False})["items"]
            self.assertIn("第一版",check[0]["markdown"])
            self.assertIn("第二版",check[1]["markdown"])
            self.assertEqual(check[0]["latest_raw"],new["raw_path"])
            self.assertEqual(new["note_date"],"2020-02-29")

    def test_scoped_live_guides_and_version_hints(self):
        token=self.add("guide_user")
        def tool(name,args,version=None):
            headers={"Authorization":"Bearer "+token}
            if version:
                headers["X-CoLib-Version"]=version
            reply,_=self.call("/mcp",{"jsonrpc":"2.0","id":9,"method":"tools/call",
                "params":{"name":name,"arguments":args}},**headers)
            return json.loads(reply)["result"]

        for section in ("overview","init","constitution","query","upload","handwriting","bounty"):
            info=tool("locate",{"view":"guide","section":section})
            self.assertEqual(info["structuredContent"]["section"],section)
            self.assertTrue(info["content"][0]["text"])
        self.assertTrue(tool("locate",{"view":"guide","section":"../secret"})["isError"])
        override=self.store/"prompts/skill/init-workflow.md"
        override.write_text("dynamic init",encoding="utf8")
        self.assertEqual(tool("locate",{"view":"guide","section":"init"})["content"][0]["text"],"dynamic init")
        override.unlink()
        legacy=tool("app_sync",{},"0.5.1")["structuredContent"]
        self.assertEqual(legacy["client_update"]["url"],self.url+"/join")
        self.assertTrue(legacy["release"]["unseen"])
        version=legacy["client_update"]["version"]
        self.devices(token,"seen",ok=False,version="0.0.0")
        self.devices(token,"seen",version=version)
        fresh=tool("app_sync",{"since":legacy["revision"]},version)["structuredContent"]
        self.assertFalse(fresh["release"]["unseen"])
        self.assertTrue(fresh["release"]["updated"])
        marked=tool("app_devices",{"action":"seen","version":version},version)
        self.assertTrue(marked["_meta"]["seen"])
        self.assertFalse(tool("app_sync",{},version)["structuredContent"]["release"]["updated"])
        self.assertNotIn("client_update",fresh)
        self.assertNotIn("patch",fresh)
        self.assertNotIn("last_seen",str(legacy))

    def test_pairing_is_scoped_and_does_not_consume_an_invite(self):
        name="device_user"
        old=self.add(name)
        def pair(action,status=200,cookie="",**extra):
            result,headers=self.call("/api/pair",{"action":action,**extra},status,Cookie=cookie,Origin=self.url)
            self.assertIn("no-store",headers["Cache-Control"])
            return json.loads(result),headers.get("Set-Cookie","")
        self.call("/api/pair",{"action":"inspect"},403,Origin="https://example.invalid")
        pair("inspect",410)
        for i in range(2):
            code=self.cli("reinvite",name).strip().split("#")[-1]
            proof=str(i+1)*48
            challenge=digest(proof)
            _,cookie=pair("remember",invite=code)
            self.assertIn("HttpOnly",cookie)
            self.assertNotIn(code,cookie)
            cookie=cookie.split(";")[0]
            info,_=pair("inspect",cookie=cookie)
            self.assertEqual(info,{"member_id":name,"kind":"replace"})
            pair("approve",410,cookie,challenge=challenge,member_id="other")
            pair("claim",202,proof=proof)
            pair("approve",200,cookie,challenge=challenge,member_id=name)
            pair("approve",410,cookie,challenge=challenge,member_id=name)
            pair("claim",202,proof="a"*48)
            self.assertEqual(pair("claim",proof=proof)[0]["member_id"],name)
            alias=f"clp_{name}_{proof}"
            self.call("/api/join",{"invite":alias})
            self.call("/api/join",{"invite":"clp_wrong_"+proof},410)
            self.call("/install/CoLib.zip",{"invite":alias},410)
            self.authorized(old)
            if i==0:
                self.cli("reinvite",name)
                self.call("/api/join",{"invite":alias},410)
        new=f"clb_{name}_"+"e"*40
        self.call("/api/join",{"invite":alias,"token_hash":digest(new)})
        self.authorized(old,401)
        self.authorized(new)
        self.call("/api/join",{"invite":alias},410)
        self.call("/api/join",{"invite":code},410)

    def test_renew_expire_cancel(self):
        old = self.invite("pending")
        code = self.invite("pending")
        self.call("/api/join", {"invite": old}, 410)
        with sqlite3.connect(self.store / "state.db") as db:
            db.execute("UPDATE member_invitations SET expires_at=0 WHERE member_id='pending'")
        db.close()
        self.call("/api/join", {"invite": code}, 410)
        self.call("/install/CoLib.zip", {"invite": code}, 410)
        code = self.invite("pending")
        self.cli("revoke", "pending")
        self.call("/api/join", {"invite": code}, 410)

    def test_first_activation_wins_and_rotation_is_explicit(self):
        name = "two_devices"
        code = self.invite(name)
        tokens = ["clb_" + name + "_" + digit * 40 for digit in "12"]

        def race(token):
            req = Request(self.url + "/api/join", data=json.dumps(
                {"invite": code, "token_hash": digest(token)}).encode(),
                headers={"Content-Type": "application/json"})
            try:
                with LOCAL.open(req, timeout=8) as res:
                    return res.status
            except HTTPError as exc:
                exc.close()
                return exc.code

        with ThreadPoolExecutor(max_workers=2) as jobs:
            result = list(jobs.map(race, tokens))
        self.assertEqual(sorted(result), [200, 410])
        self.cli("add", name, "--admin", success=False)
        self.cli("invite", name, success=False)
        self.call("/api/join", {"invite": code}, 410)
        self.call("/install/CoLib.zip", {"invite": code}, 410)
        token = tokens[result.index(200)]
        self.call("/api/dashboard", status=401, Authorization="Bearer " + tokens[result.index(410)])
        payload, _ = self.call("/api/dashboard", Authorization="Bearer " + token)
        actual = next(m for m in json.loads(payload)["members"] if m["id"] == name)
        self.assertEqual(actual["role"], "member")
        self.assertEqual(actual["display_name"], "共学成员")
        self.assertNotIn(token.encode(), payload)
        self.cli("revoke", name)
        self.call("/api/dashboard", status=401, Authorization="Bearer " + token)
        self.cli("invite", name, success=False)
        self.cli("rotate", name)
        self.call("/api/dashboard", status=401, Authorization="Bearer " + token)

    def setup_client(self, windows):
        name = "win_member" if windows else "unix_member"
        code = self.invite(name)
        original = self.base / name
        kit = original / "邀请包"
        home = original / "用户"
        creds = home / ".colib/credentials.json"
        config = home / ".codex/config.toml"
        config.parent.mkdir(parents=True)
        config.write_text('model = "example"\n', encoding="utf8")
        personal, _ = self.call("/install/CoLib.zip", {"invite": code})
        with ZipFile(BytesIO(personal)) as zipfile:
            zipfile.extractall(kit)

        def run(check=False, ok=True, other=None):
            dest = other or home
            if windows:
                cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
                       kit / "install.ps1", "-HomeDir", dest, "-Client", "Both", "-CodexMode", "Skill"]
                if check:
                    cmd.append("-CheckOnly")
            else:
                cmd = [sys.executable, kit / "install.py", "--home-dir", dest, "--client", "both", "--codex-mode", "skill"]
                if check:
                    cmd.append("--check-only")
            proc = subprocess.run(cmd, cwd=kit, env=self.env, stdin=subprocess.DEVNULL,
                                  capture_output=True, timeout=30)
            output = proc.stdout + proc.stderr
            self.assertNotIn(code.encode(), output)
            self.assertNotIn(b"clb_", output)
            self.assertEqual(proc.returncode == 0, ok, output.decode("utf8", "replace"))

        run(check=True)
        self.assertFalse(creds.exists())
        self.assertFalse((home / ".colib").exists())
        self.call("/api/join", {"invite": code})
        # Simulate a local failure *after* a successful, one-time registration.
        blocked = home / ".codex/skills"
        blocked.write_text("occupied", encoding="utf8")
        run(ok=False)
        self.assertTrue(creds.is_file())
        self.assertEqual(config.read_text(encoding="utf-8"), 'model = "example"\n')
        blocked.unlink()
        token = json.loads(creds.read_text(encoding="utf8"))["token"]
        self.assertTrue(token.startswith("clb_" + name + "_"))
        self.assertNotIn(token.encode(), personal)
        # Simulate a lost network response. The staged token must be reused.
        creds.rename(creds.parent / f"join-{digest(code)[:24]}.json")
        run()
        self.assertIn(token, config.read_text("utf8"))
        self.assertIn(token, (home / ".gemini/config/plugins/colib/mcp_config.json").read_text("utf8"))
        self.assertEqual(json.loads(creds.read_text(encoding="utf8"))["token"], token)
        run()
        run(other=original / "second", ok=False)
        self.assertFalse((original / "second/.colib/credentials.json").exists())
        self.call("/api/join", {"invite": code}, 410)
        # Re-inviting the same local user must not silently reuse an old credential.
        wrong = self.invite(name+"_other")
        (kit / "invitation.txt").write_text(wrong,encoding="utf8")
        run(ok=False)
        self.authorized(token)
        replacement = self.cli("reinvite",name).strip().split("#")[-1]
        (kit / "invitation.txt").write_text(replacement,encoding="utf8")
        run(check=True)
        self.authorized(token)
        run()
        self.authorized(token,401)
        token = json.loads(creds.read_text("utf8"))["token"]
        self.authorized(token)
        self.assertIn(token,config.read_text("utf8"))
        run()
        (kit / "invitation.txt").unlink()
        run()
        self.assertEqual(json.loads(creds.read_text(encoding="utf8"))["token"], token)

    def test_portable_real_registration(self):
        self.setup_client(False)

    @unittest.skipUnless(os.name == "nt", "Windows PowerShell")
    def test_windows_real_registration(self):
        self.setup_client(True)


if __name__ == "__main__":
    unittest.main()
