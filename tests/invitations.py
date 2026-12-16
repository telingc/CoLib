"""Use a disposable server, no real users, notes or client settings."""
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from io import BytesIO
import json
import os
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


class Invitations(unittest.TestCase):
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
        server = subprocess.Popen([BIN, "serve"], cwd=cls.base, env=cls.env,
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        cls.addClassCleanup(server.wait, 8)
        cls.addClassCleanup(server.terminate)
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
        proc = subprocess.run([BIN, "member", *args], cwd=self.base, env=self.env, capture_output=True, timeout=8)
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
