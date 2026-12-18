"""Exercise the README's first-run path with a temporary data root, token and home."""
from io import BytesIO
import json
import os
from pathlib import Path
import re
import socket
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import unittest
from urllib.error import HTTPError, URLError
from urllib.request import Request, ProxyHandler, build_opener
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parent.parent
DEFAULT = ROOT / "target/debug" / ("colib.exe" if os.name == "nt" else "colib")
BIN = Path(os.environ.get("COLIB_TEST_BINARY", DEFAULT)).resolve()
LOCAL = build_opener(ProxyHandler({}))


class Bootstrap(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.home = self.base / "home"
        self.home.mkdir()
        self.env = {k: v for k, v in os.environ.items() if not k.startswith(("COLIB_", "GIT_", "CODEX_"))}
        self.env.update(HOME=str(self.home), USERPROFILE=str(self.home), GIT_CONFIG_NOSYSTEM="1",
                        GIT_CONFIG_GLOBAL=str(self.home / ".gitconfig"), GIT_TERMINAL_PROMPT="0",
                        PYTHONUTF8="1", NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        self.url = f"http://127.0.0.1:{port}"
        self.vault = self.base / "store/vault"
        (self.base / ".env").write_text(
            f"COLIB_DATA_DIR=./store\nCOLIB_HOST=127.0.0.1\nCOLIB_PORT={port}\n"
            f"COLIB_PUBLIC_URL={self.url}\nCOLIB_GIT_AUTO_PUSH=false\n",encoding="utf8")

    def cli(self, *args, success=True):
        run = subprocess.run([BIN,*args],cwd=self.base,env=self.env,timeout=20,capture_output=True)
        self.assertEqual(run.returncode == 0,success,run.stderr.decode("utf8",errors="replace")[:300])
        return run.stdout.decode("utf8")

    def git(self, *args):
        return subprocess.check_output(["git","-C",self.vault,*args],env=self.env,timeout=10).strip()

    def get(self, path):
        with LOCAL.open(self.url+path,timeout=4) as response:
            return response.read()

    def start(self):
        server = subprocess.Popen([BIN,"serve"],cwd=self.base,env=self.env,
                                  stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        self.addCleanup(server.wait,10)
        self.addCleanup(server.terminate)
        for _ in range(120):
            try:
                return json.loads(self.get("/health"))
            except URLError:
                if server.poll() is not None:
                    self.fail("Local bootstrap exited")
                time.sleep(.05)
        self.fail("Temporary server did not listen")

    def test_fresh_workspace_and_first_admin_with_no_publish_keys(self):
        member = self.cli("member","add","owner","--admin")
        token = re.search(r"bearer_token\s*:\s*(\S+)",member)[1]
        self.assertTrue(token.startswith("clb_owner_"))
        self.assertTrue((self.base/"store/state.db").exists())
        self.cli("init-vault")
        self.assertEqual(self.git("branch","--show-current"),b"main")
        self.assertEqual(self.git("status","--porcelain"),b"")
        self.assertFalse(self.git("remote"))
        head = self.git("rev-parse","HEAD")
        self.cli("init-vault")
        self.assertEqual(head,self.git("rev-parse","HEAD"))
        self.cli("member","add","owner","--admin",success=False)
        self.assertNotIn(token,self.cli("member","list"))
        health = self.start()
        self.assertEqual(health["status"],"ok")
        self.assertEqual(health["version"],json.loads((ROOT/"web/package.json").read_text("utf8"))["version"])
        self.assertIn(b"CoLib.zip",self.get("/join"))
        request = Request(self.url+"/mcp",data=b'{"jsonrpc":"2.0","id":1,"method":"tools/list"}',
                          headers={"Content-Type":"application/json"})
        with self.assertRaises(HTTPError) as failed:
            LOCAL.open(request,timeout=5)
        self.assertEqual(failed.exception.code,401)
        failed.exception.close()
        request.add_header("Authorization","Bearer "+token)
        with LOCAL.open(request,timeout=5) as response:
            tools = json.load(response)["result"]["tools"]
        self.assertIn("admin",{item["name"] for item in tools})
        kit = self.base / "kit"
        with ZipFile(BytesIO(self.get("/install/CoLib.zip"))) as archive:
            manifest=archive.read("client.json")
            self.assertNotIn(token.encode(),manifest)
            self.assertEqual(json.loads(manifest)["url"],self.url)
            archive.extractall(kit)
        proof = self.base/"fixture.json"
        proof.write_text(json.dumps({"member_id":"owner","url":self.url,"token":token}),encoding="utf8")
        result = subprocess.run([sys.executable,"-B",kit/"install.py","--client","codex","--codex-mode","skill",
                                 "--home-dir", self.home, "--credentials",proof], cwd=kit,env=self.env,
                                 capture_output=True,timeout=20)
        self.assertNotIn(token.encode(), result.stdout+result.stderr)
        self.assertEqual(result.returncode,0,result.stderr.decode("utf8",errors="replace")[:300])
        config = (self.home/".codex/config.toml").read_text("utf-8-sig")
        self.assertIn(self.url+"/mcp",config)
        self.assertIn(token,config)
        self.assertTrue((self.home/".codex/skills/colib-librarian/assets/review.html").is_file())
        self.assertEqual(self.git("status","--porcelain"),b"")
        invitation = self.cli("member","invite","guest")
        self.assertIn(self.url+"/join#clj_guest_",invitation)
        self.assertNotIn(token,invitation)

    def data_action(self, action, *paths, success=True):
        run = subprocess.run([sys.executable,"-B",ROOT/"scripts/data_admin.py",action,*paths],
                             cwd=self.base,env=self.env,timeout=25,capture_output=True)
        self.assertEqual(run.returncode == 0,success,run.stderr.decode("utf8",errors="replace"))
        if success:
            return json.loads(run.stdout)
        self.assertNotIn(b"Traceback",run.stderr)

    def test_offline_backup_omits_cache_preserves_wal_and_only_restores_to_new_directories(self):
        self.cli("member","add","owner","--admin")
        self.cli("init-vault")
        storage = self.base / "store"
        originals = storage / "library/pdfs"
        originals.mkdir(parents=True,exist_ok=True)
        photo = originals / "book.pdf"
        photo.write_bytes(b"%PDF-1.7\nsynthetic book")
        cache = storage / "tmp/pdf-cache/book"
        cache.mkdir(parents=True)
        (cache/"p1.pdf").write_bytes(b"page")
        (self.vault/"raw/untracked.md").write_text("原始演算",encoding="utf8")
        stats = self.data_action("size",storage)
        self.assertEqual(stats["bytes"]["pdf_cache"],4)
        self.assertEqual(stats["bytes"]["pdf_originals"],photo.stat().st_size)
        self.assertGreater(stats["bytes"]["git_history"],0)
        backup = self.base / "cold-copy"
        restored = self.base / "restore-1"
        self.data_action("backup",storage,storage/"nested",success=False)
        self.assertFalse((storage/"nested").exists())
        conn=sqlite3.connect(storage/"state.db")
        try:
            self.assertEqual(conn.execute("PRAGMA journal_mode=wal").fetchone()[0],"wal")
            conn.execute("PRAGMA wal_autocheckpoint=0")
            conn.execute("UPDATE members SET display_name='待合并日志' WHERE id='owner'")
            conn.commit()
            self.assertGreater((storage/"state.db-wal").stat().st_size,0)
            saved = self.data_action("backup",storage,backup)
        finally:
            conn.close()
        self.assertFalse((backup/"data/tmp").exists())
        self.assertEqual(self.data_action("verify",backup),saved)
        self.assertEqual(self.data_action("restore",backup,restored),saved)
        self.assertEqual((restored/"library/pdfs/book.pdf").read_bytes(),photo.read_bytes())
        self.assertEqual((restored/"vault/raw/untracked.md").read_text("utf8"),"原始演算")
        self.assertIn("待合并日志", self.cli("--data-dir",restored,"member","list"))
        self.assertEqual(subprocess.check_output(["git","-C",restored/"vault","rev-parse","HEAD"],
                         env=self.env,timeout=10).strip(),self.git("rev-parse","HEAD"))
        self.data_action("backup",storage,backup,success=False)
        self.data_action("restore",backup,storage,success=False)
        self.data_action("restore",backup,restored,success=False)
        (backup/"data/library/pdfs/book.pdf").write_bytes(b"%PDF-tampered")
        self.data_action("verify",backup,success=False)
        self.data_action("restore",backup,self.base/"tamper-target",success=False)
        self.assertFalse((self.base/"tamper-target").exists())
        self.assertEqual(photo.read_bytes(),b"%PDF-1.7\nsynthetic book")

    def test_failed_initial_commit_is_visible_and_retry_keeps_the_owner(self):
        self.cli("member","add","owner","--admin")
        self.vault.mkdir()
        self.git("init","-b","main")
        hook = self.vault/".git/hooks/pre-commit"
        hook.parent.mkdir(parents=True,exist_ok=True)
        hook.write_bytes(b"#!/bin/sh\nexit 1\n")
        hook.chmod(0o700)
        self.assertNotIn("Initialized",self.cli("init-vault",success=False))
        hook.unlink()
        self.cli("init-vault")
        self.assertEqual(self.git("rev-list","--count","HEAD"),b"1")
        self.assertIn("role=admin",self.cli("member","list"))


if __name__ == "__main__":
    unittest.main()
