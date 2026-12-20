"""On-device selection invariants. No real profile, model, network or server."""
import importlib.util
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("bench", ROOT / "src/client/workbench.py")
w = importlib.util.module_from_spec(spec)
spec.loader.exec_module(w)
SCOPE = "writer." + "1" * 24


class LocalSelection(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "笔记"
        self.root.mkdir()
        self.state = self.root.parent / "state"
        self.state.mkdir()
        self.creds = self.state / "credentials.json"
        self.creds.write_text(json.dumps(dict(member_id="writer", token="test",
                                              url="https://group.invalid")), encoding="utf8")
        self.paper = self.root / "note.md"
        self.paper.write_text("# 推导\n\n我发现这里的对称性很重要。", encoding="utf8")
        self.network = patch.object(w.request, "build_opener", side_effect=AssertionError("Unexpected network"))
        self.network.start()
        self.addCleanup(self.network.stop)

    def scan(self):
        self.out = w.scan(self.root, self.state, SCOPE)
        self.key = self.out["batch"]
        self.scan_id = self.out["scan"]
        self.meta = w.call(self.state, False, "workbench", {"batch": self.key})["_meta"]
        self.entry = self.ui("list")["rows"][0]

    def ui(self, action, **kwargs):
        return w.call(self.state, False, "app_local", {**self.meta, "scan": self.scan_id,
                       "action": action, **kwargs})["_meta"]

    def agent(self, action, **kwargs):
        return w.call(self.state, False, "organize", {"batch": self.key, "action": action,
                      **kwargs})["structuredContent"]

    def test_unified_board_keeps_batch_local_and_cannot_proxy_private_operations(self):
        self.scan()
        args = {"view":"notebook", "batch":self.key}
        reply = {"content":[], "structuredContent":{"mode":"notebook", "viewer_id":"writer"}}
        with patch.object(w, "board_rpc", return_value=reply) as rpc:
            page = w.board_call(self.state, False, "dashboard", args)
            rpc.assert_called_once_with(self.state, "tools/call",
                                        {"name":"dashboard", "arguments":{"view":"notebook"}})
            self.assertEqual(page["_meta"]["secret"], self.meta["secret"])
            self.assertNotIn(self.key, json.dumps(page["structuredContent"]))
            for name, params in (("app_local", args), ("commit", {}), ("admin", {}),
                                 ("organize", {}), ("explore", args), ("app_sync", args),
                                 ("dashboard", dict(args, target=str(self.paper))),
                                 ("dashboard", {"secret":"no"})):
                with self.assertRaises(ValueError):
                    w.board_call(self.state, False, name, params)
            self.assertEqual(rpc.call_count, 1)
        with self.assertRaises(ValueError):
            w.board_call(self.state, True, "app_notes", {"action":"list"})

    def test_one_board_resource_and_backwards_compatible_read(self):
        self.scan()
        def rpc(method, args=None, paired=True):
            return w.dispatch(self.state, True, method, args or {}, paired)
        self.assertEqual([r["uri"] for r in rpc("resources/list")["resources"]], [w.URI])
        self.assertNotIn("notebook.html", w.URI)
        with patch.object(w, "assets", return_value="same board"):
            for uri in [w.URI, *w.LEGACY]:
                self.assertEqual(rpc("resources/read", {"uri":uri})["contents"][0]["text"], "same board")
        for paired in (False, True):
            tools = rpc("tools/list", paired=paired)["tools"]
            self.assertNotIn("workbench", [t["name"] for t in tools])
            self.assertEqual([t["name"] for t in tools if "openai/ui" in t.get("_meta", {})],
                             ["dashboard", "explore"] if paired else [])
        attached = rpc("tools/call", {"name":"app_local","arguments":{"action":"attach","batch":self.key}})
        self.assertEqual(attached["_meta"]["secret"], self.meta["secret"])
        self.assertTrue(attached["_meta"]["offline"])
        with self.assertRaises(ValueError):
            rpc("tools/call", {"name":"app_local","arguments":{"action":"attach","batch":"0"*32}})

    def pick(self):
        key = self.entry["id"]
        self.ui("choose", changes=[{"id": key, "checked": True, "date": "2023-12-10"}])
        self.ui("submit", picks={key:"2023-12-10"})

    def test_source_preview_is_scoped_and_private(self):
        self.scan()
        for name, text in [("hidden.md", "#private\n\nnever"), ("key.md", "draft: true"),
                           ("summary.md", "目录"), ("test.pdf", "binary")]:
            (self.root / name).write_text(text, encoding="utf8")
        self.scan()
        self.assertEqual(self.out["count"], 1)
        self.assertEqual(self.agent("next")["state"], "idle")
        self.assertNotIn("path", self.entry)
        self.assertNotIn("sha", self.entry)
        self.assertNotIn("推导", json.dumps(self.ui("list"), ensure_ascii=False))
        self.assertIn("推导", self.ui("preview", id=self.entry["id"])["text"])
        with self.assertRaises(ValueError):
            self.ui("preview", id="../test.pdf")
        with self.assertRaises(ValueError):
            self.agent("submit")
        with self.assertRaises(ValueError):
            w.call(self.state, False, "app_local", dict(batch=self.key, action="list"))
        with self.assertRaises(ValueError):
            self.ui("review", review={"action":"admin"})
        with self.assertRaises(ValueError):
            w.call(self.state, True, "app_local", {**self.meta,"action":"submit"})

    def test_preferences_and_reclassification_only_for_changed_items(self):
        self.scan()
        prefs = {"attempts":True,"cards":False,"extracts":False}
        next_scan = self.ui("prefs", prefs=prefs)["scan"]
        with self.assertRaises(ValueError):
            self.agent("classify", scan=self.scan_id,
                       items=[dict(id=self.entry["id"], group="skip", reason="先前的结果")])
        self.scan_id = next_scan
        self.agent("classify", scan=self.scan_id,
                   items=[dict(id=self.entry["id"], group="pick", reason="对称性的见解")])
        self.scan()
        self.assertEqual(self.out["to_read"],0)
        self.assertEqual(self.agent("list")["prefs"],prefs)
        self.assertTrue(self.entry["checked"])
        self.ui("choose", changes=[dict(id=self.entry["id"], checked=True)])
        self.paper = self.paper.rename(self.root/"renamed.md")
        self.scan()
        self.assertEqual(self.out["to_read"],0)
        self.assertFalse(self.entry["checked"])
        self.paper.write_text("改变了观点",encoding="utf8")
        self.scan()
        self.assertEqual(self.out["to_read"],1)
        self.assertEqual(self.entry["state"],"changed")
        self.ui("choose", changes=[dict(id=self.entry["id"],ignored=True)])
        self.scan()
        self.assertTrue(self.entry["ignored"])
        self.assertEqual(self.out["to_read"],0)

    def test_unknown_or_changed_dates_never_authorize_upload(self):
        self.scan()
        key=self.entry["id"]
        for day in ("2024-02-31", "3999-01-01", "2024/02/06"):
            with self.assertRaises(ValueError):
                self.ui("choose", changes=[dict(id=key,checked=True,date=day)])
        self.ui("choose",changes=[dict(id=key,checked=True)])
        with self.assertRaises(ValueError):
            self.ui("submit",picks={key:""})
        self.ui("choose",changes=[dict(id=key,date="2024-10-01")])
        with self.assertRaises(ValueError):
            self.ui("submit",picks={key:"2024-10-02"})
        self.assertEqual(self.agent("next")["state"],"idle")

    def test_undated_ideas_are_selected_but_never_queued_until_a_click(self):
        self.scan()
        key = self.entry["id"]
        self.assertTrue(self.entry["auto_date"])
        self.assertTrue(self.entry["checked"])
        self.assertEqual(self.agent("list")["remaining"], 0)
        self.assertEqual(self.agent("next")["state"], "idle")
        with patch.object(w, "today", return_value="2026-05-02"):
            with self.assertRaises(ValueError):
                self.ui("submit", picks={key:"2026-05-01"})
            self.assertEqual(self.ui("list")["rows"][0]["date"], "2026-05-02")
            self.ui("submit", picks={key:"2026-05-02"})
        self.assertEqual(self.agent("next")["date"], "2026-05-02")

    def test_preselection_is_bounded_and_never_refills_on_uncheck(self):
        for n in range(54):
            (self.root / f"thought-{n}.md").write_text(f"我想检验猜想 {n}。", encoding="utf8")
        self.scan()
        selected = [r for r in self.ui("list")["rows"] if r["checked"]]
        self.assertEqual(len(selected), 50)
        self.ui("choose",changes=[dict(id=selected[0]["id"],checked=False)])
        self.scan()
        self.assertEqual(sum(r["checked"] for r in self.ui("list")["rows"]),49)
        self.assertEqual(self.agent("next")["state"],"idle")

    def test_late_ranking_after_uncheck_does_not_expand_selection(self):
        (self.root / "unsure.md").write_text("非齐次方程及其边界条件", encoding="utf8")
        self.scan()
        item, = self.agent("list")["todo"]
        self.assertTrue(self.entry["checked"])
        self.ui("choose", changes=[dict(id=self.entry["id"], checked=False)])
        self.agent("classify", scan=self.scan_id, items=[dict(id=item["id"], group="pick")])
        self.assertTrue(all(r["ranked"] and not r["checked"] for r in self.ui("list")["rows"]))
        self.assertEqual(self.agent("next")["state"], "idle")

    def test_quick_notes_can_be_ideas_but_templates_and_duplicates_are_not_preselected(self):
        examples = {"card": "deck: vocab\n\n给出定义",
                    "my-card": "deck: vocab\n\n我发现这个定义会排除零。",
                    "outline": "# 标题\n## 内容\n<!-- 暂空 -->",
                    "short": "这个边界是开的吗？",
                    "duplicate": self.paper.read_text(encoding="utf8"),
                    "path": "我想核对 file:///tmp/private.png",
                    "quote": "> 一段引文"}
        for name, content in examples.items():
            (self.root / (name + ".md")).write_text(content, encoding="utf8")
        self.scan()
        rows = {r["title"]: r for r in self.ui("list")["rows"]}
        self.assertTrue(rows["my-card"]["checked"])
        for name in ("card","outline","quote"):
            self.assertEqual(rows[name]["group"],"skip")
        self.assertFalse(rows["path"]["checked"])
        self.assertEqual(sum(rows[n]["checked"] for n in ("duplicate","note")),1)
        key = rows["short"]["id"]
        self.assertNotEqual(rows["short"]["group"],"skip")
        self.ui("choose",changes=[dict(id=key,checked=True)])
        self.agent("classify",scan=self.scan_id,items=[dict(id=key,group="skip",reason="较短")])
        item = next(r for r in self.ui("list")["rows"] if r["id"] == key)
        self.assertTrue(item["checked"])
        self.assertNotEqual(item["group"],"skip")

    def test_clear_returns_to_source_day_and_private_globs_are_enforced_per_read(self):
        self.paper.write_text("---\nnote_date: 2023-07-01\n---\n我猜边界不变。",encoding="utf8")
        self.scan()
        key = self.entry["id"]
        for value, expected in (("2023-08-01","2023-08-01"),("","2023-07-01")):
            self.assertEqual(self.ui("choose",changes=[dict(id=key,date=value)])["rows"][0]["date"],expected)
        profile=next((self.state/"profiles").glob("*.json"))
        data=json.loads(profile.read_text(encoding="utf8"))
        data["exclude_globs"]=["*.md"]
        profile.write_text(json.dumps(data),encoding="utf8")
        with self.assertRaises(ValueError):
            self.ui("preview",id=key)
        with self.assertRaises(ValueError):
            self.ui("submit",picks={key:"2023-07-01"})
        self.assertEqual(self.agent("next")["state"],"idle")

    def test_prepare_is_bound_to_source_lease_and_owner_and_never_takes_model_raw(self):
        self.scan()
        self.pick()
        reply = w.call(self.state, False, "organize", dict(action="next",batch=self.key))
        self.assertEqual(reply["content"][1]["text"],self.paper.read_bytes().decode("utf8"))
        work = reply["structuredContent"]
        self.assertNotIn("original", work)
        args = dict(action="prepare",batch=self.key,id=work["id"],lease=work["lease"],wiki_updates=[
            dict(slug="field", tags=["甲","乙","丙","丁"], markdown_body="# 电场")])
        for changes in ({"raw":{"content":"touched"}},{"date":"2024-10-09"},{"action":"confirm"},
                        {"lease":"another"},{"wiki_updates":[]},{"wiki_updates":[{"title":"oops"}]},
                        {"wiki_updates":[dict(args["wiki_updates"][0],markdown_body="file:///tmp/raw")]}):
            with self.assertRaises(ValueError):
                w.call(self.state,False,"organize",{**args,**changes})
        with self.assertRaises(ValueError):
            w.call(self.state,True,"organize",args)
        expected = self.paper.read_bytes()
        self.paper.write_text("发生变化",encoding="utf8")
        with self.assertRaises(ValueError):
            w.call(self.state,False,"organize",args)
        self.paper.write_bytes(expected)
        with patch.object(w, "remote",return_value={"draft_id":"d-"+"a"*32}) as send:
            self.assertEqual(w.call(self.state,False,"organize",args)["structuredContent"]["state"],"pending")
            submitted=send.call_args.args[2]
            self.assertTrue(send.call_args.kwargs["from_selection"])
            self.assertEqual(submitted["request"]["raw"]["content"].encode("utf8"),expected)
            self.assertNotIn(str(self.root),json.dumps(submitted,ensure_ascii=False))
            self.assertEqual(submitted["request"]["raw"]["note_date"],work["date"])
            self.assertEqual(submitted["request_id"],work["request"])
            self.assertEqual(submitted["action"],"prepare")
            self.assertEqual(self.agent("next")["state"],"idle")
            with self.assertRaises(ValueError):
                w.call(self.state,False,"organize",args)
            send.assert_called_once()
        self.assertEqual(self.ui("list")["rows"][0]["state"],"pending")

    def test_old_worker_cannot_resume_or_confirm_on_behalf_of_member(self):
        self.scan()
        self.pick()
        first=self.agent("next")
        self.assertEqual(self.agent("next")["state"],"busy")
        self.ui("pause",paused=True)
        self.assertEqual(self.agent("next")["state"],"paused")
        self.ui("pause",paused=False)
        second=self.agent("next")
        self.assertEqual(first["request"],second["request"])
        with self.assertRaises(ValueError):
            self.agent("check",id=first["id"],lease=first["lease"])
        self.assertEqual(self.agent("check",id=second["id"],lease=second["lease"])["state"],"authorized")
        with self.assertRaises(ValueError):
            self.agent("confirm",id=second["id"],lease=second["lease"])

    def test_private_or_changed_after_selection_invalidates_authority(self):
        self.scan()
        self.pick()
        self.paper.write_text("改过的内容",encoding="utf8")
        self.assertEqual(self.agent("next")["state"],"changed")
        with self.assertRaises(ValueError):
            self.ui("retry",id=self.entry["id"])
        self.scan()
        self.assertEqual(self.agent("next")["state"],"idle")
        self.pick()
        first=self.agent("next")
        self.paper.write_text("#private\n\n新内容",encoding="utf8")
        with self.assertRaises(ValueError):
            self.agent("check",id=first["id"],lease=first["lease"])
        with self.assertRaises(ValueError):
            self.ui("preview",id=self.entry["id"])

    def test_lost_mapping_never_relaxes_preview_or_selection_rules(self):
        self.scan()
        profile = next((self.state / "profiles").glob("*.json"))
        profile.rename(profile.with_suffix(".disabled"))
        with self.assertRaises(ValueError):
            self.ui("preview", id=self.entry["id"])
        with self.assertRaises(ValueError):
            self.pick()
        self.assertEqual(self.agent("next")["state"], "idle")

    def test_scoped_account_and_multitab_guards(self):
        self.scan()
        old=self.scan_id
        self.scan()
        with self.assertRaises(ValueError):
            self.ui("choose",scan=old,changes=[dict(id=self.entry["id"],checked=True)])
        newer=w.scan(self.root,self.state,"writer."+"2"*24)
        self.assertNotEqual(self.key,newer["batch"])
        with self.assertRaises(ValueError):
            self.ui("list")
        self.creds.write_text(json.dumps(dict(url="https://elsewhere.invalid",member_id="writer",token="test")))
        with self.assertRaises(ValueError):
            w.call(self.state,False,"workbench",{"batch":newer["batch"]})

    def test_explicit_dates_and_quiet_atlas_are_different(self):
        self.paper.write_text("""---
atlas_id: question-x
atlas_question_id: core-changed
atlas_question_created: 2025-02-20
atlas_question_history:
  - id: core-question-x
    created: 2025-01-02T15:04:03.000Z
atlas_updated: 2025-07-01
---
# 推导""", encoding="utf8")
        self.scan()
        self.assertEqual((self.entry["hint_kind"],self.entry["hint"],self.entry["date"]),("建题","2025-01-02",w.today()))
        self.assertTrue(self.entry["auto_date"])
        profile=next((self.state/"profiles").glob("*.json"))
        data=json.loads(profile.read_text(encoding="utf8"))
        data["workflow"]["date_fields"]=["studied_on","atlas_updated","updated"]
        profile.write_text(json.dumps(data),encoding="utf8")
        self.paper.write_text("---\nstudied_on: 2025-01-28\nupdated: 2025-02-01\n---\n",encoding="utf8")
        self.scan()
        self.assertEqual(self.entry["date"],"2025-01-28")
        self.paper.write_text("---\natlas_card_date: 2024-02-29\n---\n",encoding="utf8")
        self.scan()
        self.assertEqual(self.entry["hint_kind"],"建卡")
        self.assertEqual(self.entry["date"], w.today())
        self.assertTrue(self.entry["auto_date"])
        self.assertEqual(self.entry["group"],"skip")

    def test_changed_while_in_progress_needs_new_approval_and_rechecks_receipt(self):
        self.scan()
        self.pick()
        old = self.agent("next")
        self.paper.write_text("新的推导和结论", encoding="utf8")
        self.scan()
        self.assertEqual(self.entry["state"], "changed_pending")
        with self.assertRaises(ValueError):
            self.agent("check", id=old["id"], lease=old["lease"])
        with patch.object(w, "remote", return_value={"statuses":{old["request"]:"unknown"}}):
            item = self.ui("sync")["rows"][0]
        self.assertEqual(item["state"], "changed")
        self.assertFalse(item["checked"])
        self.assertEqual(self.agent("next")["state"], "idle")
        self.pick()
        self.assertNotEqual(self.agent("next")["request"], old["request"])

    def test_each_revision_tracks_its_own_receipt(self):
        self.scan()
        previous = None
        for i in (1, 2, 3):
            self.pick()
            row = self.agent("next")
            self.assertEqual(row["previous"], previous)
            previous = f"raw/writer/2023/2023-12-10-note-{i}.md"
            reply = {"statuses":{row["request"]:"saved"}, "paths":{row["request"]:previous}}
            with patch.object(w, "remote", return_value=reply):
                self.ui("sync")
            self.paper.write_text(f"修订 {i}", encoding="utf8")
            self.scan()
            self.assertEqual(self.entry["state"], "changed")

    def test_handles_a_withdrawn_receipt_without_offering_it_again(self):
        self.scan()
        self.pick()
        claimed=self.agent("next")
        with patch.object(w,"remote",return_value={"statuses":{claimed["request"]:"withdrawn"}}):
            self.ui("sync")
        self.scan()
        self.assertEqual(self.entry["state"],"withdrawn")
        self.assertEqual(self.out["to_read"],0)
        with self.assertRaises(ValueError):
            self.pick()


if __name__ == "__main__":
    unittest.main()
