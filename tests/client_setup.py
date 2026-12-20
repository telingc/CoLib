"""Run after cargo build. Only temporary homes and synthetic credentials are used."""
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
import unittest
from urllib.parse import unquote
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parent.parent
BIN = os.environ.get("COLIB_TEST_BINARY", ROOT / "target/debug" / ("colib.exe" if os.name == "nt" else "colib"))
FAKE = "clb_xavier_" + "1" * 40


def set_file(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


class Workspace(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "物理笔记 A"
        self.state = Path(temp.name) / ".colib"
        self.root.mkdir()

    def inspect(self, *args):
        source = ROOT / "src/client/inspect_notes.py"
        raw = subprocess.check_output([sys.executable, "-I", "-B", source, self.root, "--state-dir", self.state, *args])
        return json.loads(raw)

    def journal(self, *args, scope="yukawa." + "a"*24, fail=False, root=None, state=None):
        command = [sys.executable, "-I", "-B", ROOT / "src/client/inspect_notes.py",
                   root or self.root, "--state-dir", state or self.state, "--scope", scope, *args]
        run = subprocess.run(command, capture_output=True, timeout=10)
        if fail:
            self.assertNotEqual(run.returncode, 0, run.stdout)
            self.assertNotIn(b"Traceback", run.stderr)
            return
        self.assertEqual(run.returncode, 0, run.stderr)
        return json.loads(run.stdout)

    def test_local_shortlist_keeps_short_questions_and_holds_flashcards(self):
        set_file(self.root / "速记小卡片/2020-02-29-通量.md", "# 通量\n面积分的定义")
        set_file(self.root / "2020-02-29-公式.md", "电势::功与电荷之比")
        set_file(self.root / "2020-02-29-猜想.md", "我想知道圆反演能否解释镜像电荷。")
        set_file(self.root / "2020-02-29-演算.md", "假设平面接地，因此边界条件可以写成零电势。")
        set_file(self.root / "2020-03-01-模板.md", "# 公式\n$$x=1$$")
        self.inspect("--init")
        report = self.journal("--plan")
        self.assertEqual(report["selection"], {"hold": 2, "consider": 2, "review": 1})
        self.assertNotIn("圆反演", json.dumps(report, ensure_ascii=False))
        candidates = {row["path"]: row for row in report["plan"]}
        idea = candidates["2020-02-29-猜想.md"]["selection"]
        self.assertIn("brief", idea["signals"])
        self.assertEqual(idea["suggestion"], "consider")
        card = candidates["2020-02-29-公式.md"]
        args = ["--begin", card["path"], "--sha256", card["sha256"]]
        self.journal(*args, fail=True)
        saved = self.journal(*args, "--include-card")
        self.assertEqual(saved["state"], "prepared")

    def test_withdrawal_blocks_automatic_reimport_and_scope_cannot_be_crossed(self):
        source = self.root / "2020-02-29-轨道.md"
        set_file(source, "我发现轨道可由这个反例说明。")
        self.inspect("--init")
        item = self.journal("--plan")["plan"][0]
        begin = ["--begin", item["path"], "--sha256", item["sha256"]]
        key = self.journal(*begin)["request_id"]
        raw = "raw/yukawa/2020/2020-02-29-orbit.md"
        self.journal("--finish", key, "--raw-path", raw)
        self.journal("--withdrawn", key, scope="xavier." + "b"*24, fail=True)
        self.journal("--withdrawn", key, "--withdrawn", "missing", fail=True)
        self.assertEqual(self.journal("--plan")["progress"], {"saved": 1})
        self.journal("--withdrawn", key)
        self.assertEqual(self.journal("--plan")["progress"], {"withdrawn": 1})
        self.assertEqual(self.journal(*begin)["state"], "withdrawn")
        self.journal("--finish", key, "--raw-path", raw, fail=True)
        self.journal("--restored", key)
        self.assertEqual(self.journal("--plan")["progress"], {"saved": 1})

    def test_local_receipt_is_scoped_to_site_member_and_root_and_tracks_revisions(self):
        path = self.root / "课程/2020-02-29-电势.md"
        text = "# 原推导\n" + "local-only-detail"
        set_file(path, text)
        rel = path.relative_to(self.root).as_posix()
        self.assertEqual(self.inspect("--init")["init"], "created")
        first = self.journal("--plan")
        self.assertEqual(first["progress"], {"new": 1})
        self.assertFalse((self.state / "imports").exists())
        before = first["plan"][0]["sha256"]
        start = self.journal("--begin", rel, "--sha256", before)
        request = start["request_id"]
        self.assertEqual(start["state"], "prepared")
        self.assertEqual(self.journal("--begin", rel, "--sha256", before)["request_id"], request)
        original = "raw/yukawa/2020/2020-02-29-电势.md"
        for wrong in (original.replace("yukawa","xavier"),original.replace("02-29","02-28"),"../private.md"):
            self.journal("--finish", request, "--raw-path", wrong, fail=True)
        self.assertEqual(self.journal("--plan")["progress"], {"pending": 1})
        self.journal("--finish", request, "--raw-path", original, "--commit-hash", "1"*40,
                     "--wiki-path", "wiki/electric-potential.md")
        self.assertEqual(self.journal("--finish", request, "--raw-path", original)["state"], "saved")
        self.assertEqual(self.journal("--plan", root=path.parent)["progress"], {"saved":1})
        self.journal("--failed", request, fail=True)
        for scope in ("xavier." + "a"*24, "yukawa." + "b"*24):
            self.assertEqual(self.journal("--plan",scope=scope)["progress"], {"new": 1})
        set_file(path, text + "\n第二版")
        current = self.journal("--plan")["plan"][0]
        self.assertEqual(current["import"]["state"], "changed")
        self.assertEqual(current["import"]["raw_path"], original)
        self.journal("--begin", rel, "--sha256", before, "--revision-of", original, fail=True)
        new = ["--begin", rel, "--sha256", current["sha256"]]
        self.journal(*new, fail=True)
        self.journal(*new, "--revision-of", original.replace("yukawa","xavier"), fail=True)
        next_request = self.journal(*new, "--revision-of", original)["request_id"]
        self.assertNotEqual(request,next_request)
        self.journal("--finish", next_request, "--raw-path", original[:-3] + "--v3.md", fail=True)
        self.journal("--finish", next_request, "--raw-path", original[:-3] + "--v2.md")
        set_file(self.root / "2020-02-29-copy.md",path.read_text("utf8"))
        self.assertEqual(self.journal("--plan")["progress"], {"saved":1,"possible_copy":1})
        copy = self.journal("--begin","2020-02-29-copy.md","--sha256",current["sha256"])
        self.assertEqual(copy["state"],"possible_copy")
        self.assertEqual(copy["raw_path"],original[:-3] + "--v2.md")
        self.assertEqual(path.read_text("utf8"),text + "\n第二版")
        for db in (self.state / "imports").rglob("*sqlite3"):
            self.assertNotIn(b"local-only-detail",db.read_bytes())
            self.assertNotIn(str(self.root).encode(),db.read_bytes())

    def test_concurrent_preparations_and_recovery_after_edit_or_failed_request(self):
        path = self.root / "2020-02-29-lab.md"
        set_file(path,"First")
        self.inspect("--init")
        digest = self.journal("--plan")["plan"][0]["sha256"]
        begin = ["--begin",path.name,"--sha256",digest]
        with ThreadPoolExecutor(2) as pool:
            entries = list(pool.map(lambda _:self.journal(*begin),range(2)))
        self.assertEqual({r["state"] for r in entries}, {"prepared","pending"})
        self.assertEqual(len({r["request_id"] for r in entries}),1)
        request = entries[0]["request_id"]
        set_file(path,"Changed while offline")
        item = self.journal("--plan")["plan"][0]
        self.assertTrue(item["import"]["source_changed"])
        pending = ["--begin",path.name,"--sha256",item["sha256"]]
        self.assertEqual(self.journal(*pending)["state"],"pending")
        self.assertEqual(self.journal("--failed",request)["state"],"failed")
        start = self.journal(*pending)
        self.assertNotEqual(start["request_id"],request)
        self.journal("--finish", request, "--raw-path","raw/yukawa/2020/2020-02-29-lab.md",fail=True)
        self.assertEqual(self.journal("--plan")["plan"][0]["import"]["request_id"],start["request_id"])

    def test_progress_cannot_bypass_exclusions_redirect_state_or_leak_markers(self):
        path = self.root / "2020-02-29-fine.md"
        set_file(path,"ordinary")
        self.inspect("--init")
        self.journal("--plan",scope="yukawa../x",fail=True)
        self.journal("--plan",state=self.root / ".colib",fail=True)
        digest = hashlib.sha256(b"ordinary").hexdigest()
        for name in ("drafts/2020-02-29-draft.md","private/2020-02-29-day.md","../2020-02-29-other.md"):
            set_file(self.root / name,"ordinary")
            self.journal("--begin",name,"--sha256",digest,fail=True)
        set_file(path,"⟦待核：第 1 页⟧")
        note = self.journal("--plan")["plan"][0]
        self.assertIn("unresolved_transcription",note["flags"])
        self.journal("--begin",path.name,"--sha256",note["sha256"],fail=True)
        self.assertFalse((self.state / "imports").exists())
        self.assertFalse((self.root / ".colib").exists())

    def test_quick_init_and_dated_plan_leave_notes_untouched(self):
        files = {
            "z.md": "---\ncreated: '2021-05-11T23:00:00+08:00'\nupdated: 2025-11-01\n---\n# 最后",
            "2020年2月29日-课.md": "---\ndate: 2020-02-29\n---\n# 早课",
            "2020/02/29-课.md": "# 同日笔记",
            "a.md": "# 概念\n笔记日期：2019.3.2\n正文有 2021-06-03 的参考文献",
            "b.md": "# 概念\n笔记日期：2019.3.2\n正文有 2021-06-03 的参考文献",
            "20210201-conflict.md": "---\nnote_date: 2021-02-03\n---\n# 不一致",
            "unknown.md": "---\nupdated: 2020-01-20\n---\n# 不要使用修改日\n题目引用 1999-10-01",
            "bad.md": "---\ndate: 2023-02-29\n---",
            "9999-01-01.md": "# 超前",
            "2020-02-16-草图.md": "# 图\n![[missing-image.png]]",
            "2020-01-01-private.md": "#private",
            "drafts/never.md": "不能出现",
        }
        for path, text in files.items():
            set_file(self.root / path, text)
        before = {f: f.read_bytes() for f in self.root.rglob("*") if f.is_file()}
        basic = self.inspect()
        self.assertNotIn("plan", basic)
        self.assertFalse(self.state.exists())
        result = self.inspect("--init", "--plan")
        self.assertEqual(result["init"], "created")
        self.assertEqual(result["dates"], {
            "ready": 4, "held": 6, "first": "2019-03-02", "last": "2021-05-11",
            "months": {"2019-03": 1, "2020-02": 2, "2021-05": 1},
            "issues": {"missing_date": 1, "future_date": 1, "conflicting_dates": 1,
                       "invalid_date": 1, "attachment": 1, "duplicate": 1},
        })
        self.assertEqual([p["path"] for p in result["plan"] if not p["flags"]],
                         ["a.md", "2020/02/29-课.md", "2020年2月29日-课.md", "z.md"])
        page = self.inspect("--plan", "--offset", "1", "--limit", "2")
        self.assertEqual(page["next_offset"], 3)
        self.assertEqual(page["plan"], result["plan"][1:3])
        self.assertEqual(page["dates"], result["dates"])
        for secret in ["missing-image.png", "never.md", "private.md", "早课", str(self.root)]:
            self.assertNotIn(secret, str(result))
        profile = self.state / "profiles" / (result["profile_key"] + ".json")
        data = json.loads(profile.read_text(encoding="utf-8"))
        self.assertEqual(Path(data["root_dir"]), self.root.resolve())
        self.assertTrue(data["transform"]["keep_local_files_readonly"])
        data["exclude_globs"].append("a.md")
        set_file(profile, json.dumps(data))
        again = self.inspect("--init", "--plan")
        self.assertEqual(again["init"], "existing")
        self.assertNotIn("a.md", [p["path"] for p in again["plan"]])
        self.assertEqual(json.loads(profile.read_text(encoding="utf-8")), data)
        self.assertEqual(before, {f: f.read_bytes() for f in self.root.rglob("*") if f.is_file()})

    def test_quick_init_defers_program_sources_and_honors_mapped_inputs(self):
        set_file(self.root / "build.py", "raise SystemExit('do not run')")
        set_file(self.root / "src/2018-08-10.md", "# 源文件")
        set_file(self.root / "other/2018-08-11.md", "# 聚合")
        self.assertEqual(self.inspect("--init")["init"], "review")
        self.assertFalse(self.state.exists())
        set_file(self.state / "profiles/mapped.json", json.dumps({
            "version": 3, "root_dir": str(self.root),
            "workflow": {"sources": ["src/*.md"], "metadata": ["build.py"]},
        }))
        planned = self.inspect("--plan")
        self.assertEqual(planned["dates"]["ready"], 1)
        self.assertEqual(planned["dates"]["issues"], {"unmapped": 1})
        self.assertEqual(planned["plan"][0]["path"], "src/2018-08-10.md")

    def test_no_implicit_choice_for_ranges_or_conflicting_copies(self):
        set_file(self.root / "2019-11-22.md", "# 原文")
        set_file(self.root / "复印/2023-11-22.md", "# 原文")
        set_file(self.root / "range.md", "---\ndate: 2024-02-26 - 2024-02-27\n---\n# 两次课")
        self.assertEqual(self.inspect()["dates"]["issues"], {"conflicting_dates": 3})

    def test_preflight_counts_without_reading_or_exposing_targets(self):
        set_file(self.root / "one.md", "# 草图\n![[hidden-link.pdf]]\n![](file:///C:/unshared/diagram.png)\nTODO: finish")
        set_file(self.root / "two.tex", r"\includegraphics{~/hidden-path/plot.svg}")
        set_file(self.root / "three.md", "# 题 2.3\n待补证")
        set_file(self.root / "private.md", "TODO\n![[secret.png]]")
        set_file(self.root / "generated/page.md", "TODO")
        result = self.inspect()
        self.assertEqual(result["preflight"], {"attachment": 2, "local-path": 2, "unfinished": 2})
        self.assertEqual(result["counts"]["source_candidate"], 3)
        for fragment in ("hidden-link", "unshared", "hidden-path", "secret.png"):
            self.assertNotIn(fragment, str(result))

    def test_program_sources_privacy_and_generated_pages(self):
        set_file(self.root / "build.py", "raise SystemExit('the user build must never run')")
        set_file(self.root / "_quarto.yml", "project:\n  type: book")
        set_file(self.root / "lectures/a.md", "---\nweek: 1\n---\n# 电势\n[[势能]]\n$V$ ")
        set_file(self.root / "site/a.md", "content")
        set_file(self.root / "copy.md", "<!-- autogenerated -->")
        set_file(self.root / "Private/never.md", "private")
        set_file(self.root / "lectures/not-for-export.md", "# Something\n#private")
        set_file(self.root / "lectures/no-tag.md", "text\n#封存")
        set_file(self.root / "config/secrets.md", "private")
        set_file(self.root / "lectures/blocked/data.md", "not in scope")
        set_file(self.root / "lectures/old/book.pdf", "stub")
        set_file(self.state / "profiles/v2.json", json.dumps({
            "version": 2, "root_dir": str(self.root),
            "exclude_globs": ["**/blocked/**"], "transform": {"strip_tags": ["#封存"]},
        }))
        before = {f: f.read_bytes() for f in self.root.rglob("*") if f.is_file()}
        result = self.inspect()
        self.assertEqual(result["existing_version"], 2)
        self.assertEqual(result["counts"], {"workflow": 2, "source_candidate": 1, "generated_candidate": 2, "pdf": 1})
        self.assertEqual(result["examples"]["source_candidate"][0]["syntax"], ["wikilink", "yaml"])
        self.assertNotIn("never", str(result))
        self.assertNotIn("blocked", str(result))
        self.assertNotIn(str(self.root), str(result))
        self.assertFalse(result["limited"])
        self.assertEqual(before, {f: f.read_bytes() for f in self.root.rglob("*") if f.is_file()})
        self.assertEqual(self.inspect(), result)
        self.root = self.root.parent / "other" / self.root.name
        self.root.mkdir(parents=True)
        self.assertNotEqual(self.inspect()["profile_key"], result["profile_key"])


class Setup(unittest.TestCase):
    def setUp(self):
        # Native Codex refuses to create its helper binaries under system TEMP.
        # Use a disposable, ignored home beside the build for this test only.
        parent = None
        if self._testMethodName.startswith("test_native_marketplace"):
            parent = ROOT / "target"
            parent.mkdir(exist_ok=True)
        temp = TemporaryDirectory(dir=parent)
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.home = self.base / "测试 Home"
        self.kit = self.base / "客户端 Kit"
        self.creds = self.base / "only-me.json"
        self.config = self.home / ".codex/config.toml"
        self.state = self.home / ".colib"
        self.old = ('model = "my-model"\n[mcp_servers.colib]\nurl = "http://localhost/old"\n'
                    '[mcp_servers.colib.http_headers]\nAuthorization = "old"\n'
                    '[mcp_servers.other]\ncommand = "other"\n[features]\ncolor = true\n')
        set_file(self.config, self.old)
        set_file(self.state / "profiles/old.json", "{}")
        set_file(self.state / "AGENTS.md", "不要改动个人偏好")
        set_file(self.creds, json.dumps({"member_id": "xavier", "token": FAKE, "url": "https://team.example.invalid"}))
        self.env = dict(os.environ, CODEX_HOME=str(self.home / ".codex"), HOME=str(self.home),
                        PYTHONUTF8="1", COLIB_DATA_DIR=str(self.base / "no-database"))
        if os.name == "nt":
            # Match Install-CoLib.cmd when invoked from PowerShell 7.
            self.env["PSModulePath"] = os.path.join(os.environ["SystemRoot"], r"System32\WindowsPowerShell\v1.0\Modules")
        subprocess.run([BIN, "export-kit", "--url", "https://ignored.example.invalid", "--out", self.base / "export.zip"],
                       env=self.env, cwd=self.base, capture_output=True, check=True)
        with ZipFile(self.base / "export.zip") as archive:
            self.assertFalse(any(FAKE.encode() in archive.read(name) for name in archive.namelist()))
            archive.extractall(self.kit)

    def install(self, windows, *, mode="skill", ok=True, check=False, with_creds=True):
        if windows:
            cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", self.kit / "install.ps1",
                   "-Client", "Both", "-HomeDir", self.home, "-CodexMode", mode, "-Offline"]
            if with_creds:
                cmd.extend(["-Credentials", self.creds])
            if check:
                cmd.append("-CheckOnly")
        else:
            cmd = [sys.executable, self.kit / "install.py", "--client", "both", "--home-dir", self.home,
                   "--codex-mode", mode, "--offline"]
            if with_creds:
                cmd.extend(["--credentials", self.creds])
            if check:
                cmd.append("--check-only")
        res = subprocess.run(cmd, env=self.env, cwd=self.kit, capture_output=True, timeout=50)
        self.assertNotIn(FAKE.encode(), res.stdout + res.stderr)
        self.assertEqual(res.returncode == 0, ok, (res.stdout + res.stderr).decode("utf-8", "replace"))

    def verify(self, win):
        self.install(win, check=True)
        self.assertEqual(self.config.read_text("utf8"), self.old)
        self.assertFalse((self.state / "credentials.json").exists())
        self.install(win)
        self.assertEqual((self.state / "profiles/old.json").read_text(), "{}")
        self.assertEqual((self.state / "AGENTS.md").read_text("utf8"), "不要改动个人偏好")
        saved = self.config.read_text("utf8")
        self.assertIn('[mcp_servers.other]\ncommand = "other"', saved)
        self.assertIn('model = "my-model"', saved)
        self.assertEqual(saved.count("[mcp_servers.colib]"), 1)
        self.assertEqual(saved.count("[mcp_servers.colib_local]"), 1)
        local = saved.split("[mcp_servers.colib_local]",1)[1].splitlines()
        command = json.loads(next(s.split("=",1)[1] for s in local if s.startswith("command = ")))
        argv = json.loads(next(s.split("=",1)[1] for s in local if s.startswith("args = ")))
        self.assertEqual(argv[:2], ["-I","-B"])
        # Windows TEMP can use an 8.3 alias while the installer resolves the
        # long path. Verify the actual directory and each host's own script.
        self.assertTrue(Path(argv[-1]).samefile(self.state))
        local_script = Path("skills/colib-librarian/scripts/workbench.py")
        self.assertTrue(Path(argv[2]).samefile(self.home / ".codex" / local_script))
        self.assertNotIn(FAKE," ".join(argv))
        listing = json.dumps({"jsonrpc":"2.0", "id":1, "method":"tools/list"}) + "\n"
        rpc = subprocess.run([command, *argv, "--offline"],input=listing.encode(), env=self.env,
                             cwd=self.home,capture_output=True,check=True, timeout=12)
        entries = json.loads(rpc.stdout)["result"]["tools"]
        self.assertIn('--board', argv)
        self.assertIn('X-CoLib-Board = "local"', saved)
        self.assertTrue({"dashboard","explore","organize","app_local"} <= {t["name"] for t in entries})
        self.assertNotIn("workbench", [t["name"] for t in entries])
        self.assertEqual([t["name"] for t in entries if "openai/ui" in t.get("_meta", {})],
                         ["dashboard", "explore"])
        self.assertNotIn(FAKE.encode(), rpc.stdout+rpc.stderr)
        self.assertIn("lucide-book-open", (self.home/".codex/skills/colib-librarian/assets/tool-dark.svg").read_text("utf8"))
        config = json.loads((self.home/".gemini/config/plugins/colib/mcp_config.json").read_text("utf8"))
        gemini = config["mcpServers"]["colib_local"]
        self.assertEqual(config["mcpServers"]["colib"]["headers"]["X-CoLib-Board"], "local")
        self.assertIn("--board", gemini["args"])
        self.assertTrue(Path(gemini["args"][-1]).samefile(self.state))
        self.assertTrue(Path(gemini["args"][2]).samefile(self.home / ".gemini/config/plugins/colib" / local_script))
        self.assertNotIn(FAKE, json.dumps(gemini))
        self.assertIn("https://team.example.invalid/mcp", saved)
        self.assertIn(FAKE, saved)
        self.assertNotIn("/old", saved)
        backups = list((self.state / "backups").glob("*/codex/config.toml"))
        self.assertEqual(len(backups), 1)
        self.assertEqual(backups[0].read_text("utf8"), self.old)
        for host in (self.home / ".codex", self.home / ".gemini/config/plugins/colib"):
            skill = host / "skills/colib-librarian"
            self.assertIn("@xavier", (skill / "SKILL.md").read_text("utf8"))
            self.assertTrue((skill / "references/bounty-review.md").is_file())
            self.assertTrue((skill / "references/agent-guide.md").is_file())
            self.assertTrue((skill / "scripts/inspect-notes.py").is_file())
            self.assertTrue((skill / "scripts/review.py").is_file())
            self.assertEqual((skill / "assets/review.html").read_text("utf8").count("__COLIB_REVIEW__"), 1)
            self.assertIn("初始化 CoLib", (skill / "SKILL.md").read_text("utf8"))
            self.assertIn("raw.note_date", (skill / "references/upload-transform.md").read_text("utf8"))
            self.assertIn("--init", (skill / "scripts/inspect-notes.py").read_text("utf8"))
            for p in skill.rglob("*"):
                if p.is_file():
                    self.assertNotIn(FAKE.encode(), p.read_bytes())
        self.install(win, with_creds=False)
        self.assertEqual(len(list((self.state / "backups").glob("*"))), 1)
        self.assertEqual(self.config.read_text("utf8"), saved)
        with (self.kit / "client.json").open("ab") as f:
            f.write(b" ")
        self.install(win, ok=False)
        self.assertEqual(self.config.read_text("utf8"), saved)

    def test_custom_codex_policy_and_multiline_instructions_survive(self):
        prefix = ('developer_instructions = """\n示例表只是一段说明。\n[mcp_servers.colib]\n'
                  'url = "keep this example"\n"""\n# a comment about """ strings\n')
        options = 'enabled = false\ntool_timeout_sec = 91\ndisabled_tools = [\n    "commit", "admin",\n]\n'
        old = (prefix + '[mcp_servers."colib"]  # use custom limits\nurl = "old"\n' + options +
               '[mcp_servers."colib".http_headers]\n"Authorization" = "stale"\nX-Region = "keep"\n' +
               '[mcp_servers.files]\ncommand = "local"\n')
        for win in ([False, True] if os.name == "nt" else [False]):
            self.config.write_bytes(old.replace("\n", "\r\n").encode("utf8"))
            self.install(win)
            result = self.config.read_text("utf8")
            self.assertTrue(result.startswith(prefix))
            self.assertIn(options, result)
            self.assertIn('X-Region = "keep"', result)
            self.assertIn('[mcp_servers.files]\ncommand = "local"', result)
            self.assertNotIn('stale', result)
            self.assertNotIn('url = "old"', result)
            self.assertEqual(result.count(FAKE), 1)
            self.assertNotIn(b"\n", self.config.read_bytes().replace(b"\r\n", b""))
            self.assertNotIn("X-CoLib-Board", result)
            self.assertNotIn("--board", result)
            self.install(win, with_creds=False)
            self.assertEqual(result, self.config.read_text("utf8"))

    def test_updates_only_pair_the_managed_companion(self):
        for win in ([False, True] if os.name == "nt" else [False]):
            self.config.write_text(self.old, encoding="utf8")
            self.install(win)
            saved = self.config.read_text("utf8")
            legacy = saved.replace('"--board", ', '').replace('"--board",', '').replace('X-CoLib-Board = "local"\n', '')
            self.assertNotIn("--board", legacy)
            self.config.write_text(legacy, encoding="utf8")
            self.install(win, with_creds=False)
            self.assertEqual(self.config.read_text("utf8"), saved)
            custom = legacy.replace('tool_timeout_sec = 100', 'tool_timeout_sec = 85')
            self.config.write_text(custom, encoding="utf8")
            self.install(win, with_creds=False)
            self.assertEqual(self.config.read_text("utf8"), custom)

    def test_ambiguous_duplicate_tables_leave_original_untouched(self):
        broken = self.old + '\n[mcp_servers.colib]\nurl = "second"\n'
        set_file(self.config, broken)
        for win in ([False, True] if os.name == "nt" else [False]):
            self.install(win, ok=False)
            self.assertEqual(self.config.read_text("utf8"), broken)
            self.assertFalse((self.state / "credentials.json").exists())

    @unittest.skipUnless(shutil.which("curl"), "requires curl")
    def test_packaged_unicode_transfers(self):
        """Exercise the actual generated argv, multipart fields and URL encoding."""
        self.install(False)
        scripts = self.home / ".codex/skills/colib-librarian/scripts"
        doc = self.base / "物理讲义 01, 02; [实验].pdf"
        content = b"%PDF-1.4\n\x00\xfe\x88\n%%EOF"
        doc.write_bytes(content)
        slug, title = "磁学-讲义", "磁学 讲义"
        events = []

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *args):
                pass

            def reply(self, body):
                ok = self.headers.get("Authorization") == "Bearer " + FAKE
                self.send_response(200 if ok else 401)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(body)

            def do_POST(self):
                # Windows curl versions differ on whether multipart lengths
                # are known up front. Support both HTTP/1.1 framing modes.
                if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
                    body = bytearray()
                    while True:
                        line = self.rfile.readline(1024)
                        if not line:
                            self.close_connection = True
                            return
                        size = int(line.split(b";", 1)[0], 16)
                        if size < 0 or len(body) + size > 1024 * 1024:
                            self.send_error(413)
                            return
                        if size == 0:
                            while self.rfile.readline(1024) not in (b"", b"\r\n"):
                                pass
                            break
                        body.extend(self.rfile.read(size))
                        if self.rfile.read(2) != b"\r\n":
                            self.send_error(400)
                            return
                elif self.headers.get("Content-Length"):
                    body = self.rfile.read(int(self.headers["Content-Length"]))
                else:
                    # Never print header values or file data when diagnosing
                    # a malformed request from a platform-specific curl.
                    print("Missing upload framing, fields:", list(self.headers.keys()),
                          "defects:", [type(error).__name__ for error in self.headers.defects])
                    self.send_error(411)
                    return
                events.append((self.path, bytes(body)))
                self.reply(b"{}")

            def do_GET(self):
                events.append((unquote(self.path), b""))
                self.reply(content)

        with HTTPServer(("127.0.0.1", 0), Handler) as server:
            worker = Thread(target=server.serve_forever, args=(0.05,), daemon=True)
            worker.start()
            try:
                # Exercise the streaming branch even on hosts where curl
                # chooses Content-Length for every file in this fixture.
                probe = HTTPConnection("127.0.0.1", server.server_port, timeout=5)
                try:
                    probe.request("POST", "/api/upload", iter((content[:5], content[5:])),
                                  {"Authorization":"Bearer "+FAKE}, encode_chunked=True)
                    self.assertEqual(probe.getresponse().read(), b"{}")
                    self.assertEqual(events.pop(), ("/api/upload", content))
                finally:
                    probe.close()
                cred = self.state / "credentials.json"
                set_file(cred, json.dumps({"url": f"http://127.0.0.1:{server.server_port}", "token": FAKE}))
                env = dict(self.env, COLIB_CREDENTIALS=cred.as_posix(), NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
                env.pop("COLIB_URL", None)
                env.pop("COLIB_TOKEN", None)

                def call(*args):
                    result = subprocess.run(args, env=env, cwd=self.base, capture_output=True, timeout=20)
                    self.assertNotIn(FAKE.encode(), result.stdout + result.stderr)
                    self.assertEqual(result.returncode, 0, result.stderr)

                if os.name == "nt":
                    path = self.base / "本地 下载.pdf"
                    ps = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]
                    call(*ps, scripts / "upload.ps1", "-FilePath", doc, "-Title", title, "-Kind", "lecture")
                    call(*ps, scripts / "download.ps1", "-BookSlug", slug, "-OutPath", path)
                    self.assertEqual(path.read_bytes(), content)
                    # Reproduce Windows PowerShell's UTF-8 pipe preamble even
                    # on PCs where the default console code page is not UTF-8.
                    shim = self.base / "utf8.ps1"
                    set_file(shim, """param($Script)
$saved = [Console]::InputEncoding
try {
  [Console]::InputEncoding = [Text.Encoding]::UTF8
  & $Script @args
  if (![Console]::InputEncoding.GetPreamble().Length) { throw "Console encoding changed" }
  exit $LASTEXITCODE
} finally { [Console]::InputEncoding = $saved }
""")
                    path = self.base / "UTF8 讲义.pdf"
                    call(*ps, shim, scripts / "upload.ps1", doc, title, "lecture")
                    call(*ps, shim, scripts / "download.ps1", slug, path)
                    self.assertEqual(path.read_bytes(), content)
                bash = os.environ.get("COLIB_TEST_GIT_BASH") if os.name == "nt" else "bash"
                if bash:
                    path = self.base / "另存 讲义.pdf"
                    call(bash, (scripts / "upload.sh").as_posix(), doc.as_posix(), title, "lecture")
                    call(bash, (scripts / "download.sh").as_posix(), slug, path.as_posix())
                    self.assertEqual(path.read_bytes(), content)
                self.assertEqual(len(events), 2 * (2 * int(os.name == "nt") + int(bool(bash))))
                for i in range(0, len(events), 2):
                    self.assertEqual(events[i][0], "/api/upload")
                    for value in (content, title.encode(), b"lecture"):
                        self.assertIn(value, events[i][1])
                    self.assertNotIn(b"note_date", events[i][1])
                    self.assertEqual(events[i+1][0], f"/api/books/{slug}/pdf")
                events.clear()
                note = self.base / "2020-02-29 习题.md"
                set_file(note, "# 电势")
                if os.name == "nt":
                    call(*ps, scripts / "upload.ps1", "-FilePath", note, "-NoteDate", "2020-02-29")
                if bash:
                    call(bash, (scripts / "upload.sh").as_posix(), note.as_posix(), "电势", "note", "2020-02-29")
                self.assertEqual(len(events), int(os.name == "nt") + int(bool(bash)))
                for route, body in events:
                    self.assertEqual(route, "/api/upload")
                    self.assertIn(b'name="note_date"\r\n\r\n2020-02-29\r\n', body)
                    self.assertIn(note.read_bytes(), body)
                events.clear()
                parent = "raw/xavier/2020/2020-02-29-field.md"
                if os.name == "nt":
                    call(*ps, scripts / "upload.ps1", "-FilePath", note, "-Title", "电势",
                         "-Kind", "handwritten", "-RevisionOf", parent, "-TranscriptionConfirmed")
                if bash:
                    call(bash, (scripts / "upload.sh").as_posix(), note.as_posix(), "电势", "handwritten",
                         "--revision-of", parent, "--transcription-confirmed")
                self.assertEqual(len(events), int(os.name == "nt") + int(bool(bash)))
                for route, body in events:
                    self.assertEqual(route, "/api/upload")
                    self.assertNotIn(b"note_date", body)
                    self.assertIn(b'name="revision_of"\r\n\r\n' + parent.encode() + b"\r\n", body)
                    self.assertIn(b'name="transcription_confirmed"\r\n\r\ntrue\r\n', body)
                    self.assertIn(b'name="kind"\r\n\r\nhandwritten\r\n', body)
                    self.assertIn(note.read_bytes(), body)
            finally:
                server.shutdown()
                worker.join()

    def test_portable(self):
        self.verify(False)

    @unittest.skipUnless(os.name == "nt", "Windows PowerShell")
    def test_windows(self):
        self.verify(True)

    def test_rolls_back_when_a_later_path_is_unwritable(self):
        set_file(self.home / ".codex/skills", "not a directory")
        for win in ([False, True] if os.name == "nt" else [False]):
            self.install(win, ok=False)
            self.assertEqual(self.config.read_text("utf8"), self.old)
            self.assertFalse((self.state / "credentials.json").exists())
            self.assertFalse((self.home / ".gemini/config/plugins/colib/mcp_config.json").exists())

    @unittest.skipUnless(shutil.which("codex") and os.environ.get("COLIB_TEST_PLUGIN"), "optional native CLI check")
    def test_native_marketplace(self):
        for win in ([False, True] if os.name == "nt" else [False]):
            self.install(win, mode="plugin")
            self.install(win, mode="auto", with_creds=False)
            copies = list((self.home / ".codex/plugins/cache/colib-team/colib").glob("*/plugin.json"))
            self.assertEqual(len(copies), 1)
            cache = copies[0].parent
            self.assertTrue((cache / "skills/colib-librarian/SKILL.md").is_file())
            self.assertFalse((self.home / ".codex/skills/colib-librarian/SKILL.md").exists())
            self.assertIn("colib@colib-team", self.config.read_text("utf8"))
            self.assertNotIn(FAKE, (cache / "plugin.json").read_text("utf8"))
            manifest = json.loads((cache / "plugin.json").read_text("utf8"))
            interface = manifest["extensions"]["com.openai"]["interface"]
            for field, asset in [("logo", "colib.svg"), ("logoDark", "colib-dark.svg")]:
                path = (cache / interface[field]).resolve()
                self.assertTrue(path.is_relative_to(cache.resolve()))
                self.assertEqual(path.read_text("utf8"), (ROOT / "web/src" / asset).read_text("utf8"))
            self.assertNotEqual(interface["logoDark"], interface["composerIconDark"])
            self.assertNotEqual(interface["logo"], interface["composerIcon"])
            self.assertIn("lucide-book-open", (cache / interface["composerIconDark"]).read_text("utf8"))

    @unittest.skipUnless(shutil.which("codex") and os.environ.get("COLIB_TEST_PLUGIN"), "optional native CLI check")
    def test_native_marketplace_version_change(self):
        # Check the actual CLI's plugin cache in a disposable profile, not
        # just the source marketplace used for registration.
        win = os.name == "nt"
        setup=self.kit/("install.ps1" if win else "install.py")
        normal=setup.read_bytes()
        bundle=self.kit/"client.json"
        current=bundle.read_bytes()
        version=json.loads(current)["version"]
        prior=current.replace(f'"version": "{version}"'.encode(), b'"version": "0.5.99"')
        self.assertNotEqual(current,prior)
        setup.write_bytes(normal.replace(hashlib.sha256(current).hexdigest().encode(),hashlib.sha256(prior).hexdigest().encode()))
        bundle.write_bytes(prior)
        self.install(win,mode="plugin")
        bundle.write_bytes(current)
        setup.write_bytes(normal)
        self.install(win,mode="auto",with_creds=False)
        cache=self.home/".codex/plugins/cache/colib-team/colib"
        versions=[json.loads(path.read_text("utf8"))["version"] for path in cache.glob("*/plugin.json")]
        self.assertIn(version,versions)
        self.assertEqual(self.config.read_text("utf8").count("X-CoLib-Version"),1)


if __name__ == "__main__":
    unittest.main()
