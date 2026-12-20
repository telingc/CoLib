"""Local-only CoLib selection ledger and stdio MCP App. Python 3.9+, stdlib.

Run 'scan' from the installed skill in the authorized workspace, never from a
vault script. The MCP server cannot choose a directory or open an arbitrary path.
Only the existing, authenticated notes API can read/write private review drafts.
"""
import argparse
import base64
from contextlib import closing, contextmanager
from datetime import date, datetime, timezone
import gzip
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import secrets
import sqlite3
import sys
from urllib import request
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
source = HERE / "inspect-notes.py"
if not source.exists():
    source = HERE / "inspect_notes.py"  # development tree
spec = importlib.util.spec_from_file_location("colib_inspect", source)
notes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notes)
VERSION = "__WORKBENCH_VERSION__"
URI = "ui://colib-local/v" + VERSION + "/panel.html"
LEGACY = {"ui://colib-local/v0.7.%d/notebook.html" % n for n in range(2, 6)}
# An app may only use the same UI methods it had on the HTTP connection.
# In particular, never tunnel local operations, paths, tokens or the general
# write/admin APIs through the shared dashboard transport.
BOARD = {"dashboard", "explore"}
APP = {"app_open_bounty", "app_bounty", "app_invite", "app_revert", "app_devices",
       "app_raw_note", "app_upload", "app_sync", "app_seen", "app_focus",
       "app_pdf_page", "app_notes", "notifications"}
DEFAULTS = {"cards": True, "extracts": True, "attempts": True}
PENDING = ("queued", "working", "failed")
LOCKED = (*PENDING, "pending", "saved", "withdrawn", "changed_pending")
CHANGED = "原稿或排除规则有变化，请重新初始化并勾选。"


def require(condition, msg="请求已过期，请刷新「我的笔记」。"):
    if not condition:
        raise ValueError(msg)


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False)


def token():
    return secrets.token_hex(16)


def today():
    return datetime.now(timezone.utc).date().isoformat()


def valid_day(day):
    if not isinstance(day, str) or not re.fullmatch(r"\d{4}-\d\d-\d\d", day):
        return False
    try:
        return day <= today() and date.fromisoformat(day).isoformat() == day
    except ValueError:
        return False


def json_file(path):
    require(path.is_file() and not notes.linked(path) and path.stat().st_size <= 65536,
            "请用 CoLib 安装器连接此设备。")
    return json.loads(path.read_text(encoding="utf-8-sig"))


def account(state):
    config = json_file(state / "credentials.json")
    url = config["url"].rstrip("/")
    origin = urlsplit(url)
    member = config["member_id"]
    require(re.fullmatch(r"[a-z0-9_-]{1,32}", member) and origin.hostname and not origin.username
            and not origin.password and not origin.query and not origin.fragment
            and (origin.scheme == "https" or (origin.scheme == "http" and
                 origin.hostname in ("127.0.0.1", "localhost", "::1"))), "无效的 CoLib 本机配置。")
    return url, member, config["token"]


def binding(state):
    url, who, _ = account(state)
    return hashlib.sha256((url + "\n" + who).encode()).hexdigest()[:24], who


@contextmanager
def ledger(state, create=False):
    require(not state.is_symlink() and (not state.exists() or not notes.linked(state)))
    site, member = binding(state)
    folder = state / "workbench"
    path = folder / (site + ".sqlite3")
    for p in (folder, path):
        require(not p.is_symlink() and (not p.exists() or not notes.linked(p)))
    require(create or path.is_file(), "请先在笔记目录说「初始化 CoLib」。")
    folder.mkdir(mode=0o700, exist_ok=True)
    with closing(sqlite3.connect(path, timeout=4)) as db, db:
        db.row_factory = sqlite3.Row
        db.execute("BEGIN IMMEDIATE")
        if create:
            db.execute("""CREATE TABLE IF NOT EXISTS batches(
                id TEXT PRIMARY KEY, workspace TEXT UNIQUE, modified INTEGER NOT NULL, data TEXT NOT NULL)""")
        yield db, member


def save(db, batch):
    batch["rev"] += 1
    db.execute("""INSERT OR REPLACE INTO batches(id,workspace,modified,data)
        VALUES(?,?,COALESCE((SELECT max(modified)+1 FROM batches),1),?)""",
               (batch["id"], batch["workspace"], encode(batch)))


def load(db, key):
    row = db.execute("SELECT data FROM batches WHERE id=?", (key,)).fetchone()
    require(row, "此设备上没有对应的整理任务，请重新初始化。")
    return json.loads(row[0])


def row_for(batch, key):
    row = next((r for r in batch["rows"] if r["id"] == key), None)
    require(row)
    return row


def source_text(state, batch, row, profile=None):
    # Re-run the same privacy filters for the one approved relative path. Never
    # follow editor links, image URLs, includes, symlinks or project programs.
    root = Path(batch["root"])
    focus = Path(row["path"])
    require(root.is_dir() and not notes.linked(root) and notes.normalized(root) == batch["workspace"]
            and focus.parts and not focus.anchor and ".." not in focus.parts and ":" not in row["path"], CHANGED)
    if profile is None:
        profile = notes.profile_for(root, state)
    require(profile and root.is_relative_to(Path(profile["root_dir"]).resolve()), CHANGED)
    plan = notes.inventory(root, profile, True, focus, preview=True)["plan"]
    require(len(plan) == 1 and plan[0]["path"] == row["path"] and plan[0]["sha256"] == row["sha"], CHANGED)
    return plan[0]["text"]


def suggest(row, prefs):
    signals = row["signals"]
    if "personal_question_or_view" in signals and prefs["attempts"]:
        return "pick", "有自己的想法或疑问。"
    if "quick_card" in signals and prefs["cards"]:
        return "skip", "复习卡片。"
    if "outline" in signals and prefs["extracts"]:
        return "skip", "只有标题或空模板。"
    if "quotation" in signals and prefs["extracts"]:
        return "skip", "只有引用内容。"
    if "reasoning" in signals or "developed" in signals:
        return "pick", ""
    return "review", ""


def select_defaults(rows):
    # Suggestions are local only. Once the member interacts, keep their
    # explicit choices even if a late classification comes back.
    # Never silently fill a newly freed slot when 50 notes were preselected.
    available = max(0, 50 - sum(bool(r["checked"]) for r in rows))
    for r in rows:
        if r.get("manual_pick") or r.get("defaults_set"):
            continue
        r["defaults_set"] = r["ranked"]
        r["checked"] = bool(available and r["state"] == "new" and r["group"] == "pick"
                            and not r.get("ignored") and not r.get("previous") and not r.get("request")
                            and not {"duplicate", "local-path", "unresolved_transcription"}.intersection(r["flags"]))
        if r["checked"]:
            available -= 1


def scan(root, state, scope):
    require(root.is_dir() and not notes.linked(root), "请选择真实笔记目录。")
    root = root.resolve()
    require(not (state.resolve() == root or state.resolve() in root.parents or root in state.resolve().parents),
            "笔记目录和本机状态目录必须分开。")
    site, member = binding(state)
    require(scope.startswith(member + ".") and re.fullmatch(r"[a-z0-9_-]{1,32}\.[a-f0-9]{24}", scope),
            "请使用当前 CoLib 账号 init 章节返回的 import_scope。")
    profile = notes.profile_for(root, state)
    result = notes.inventory(root, profile, True)
    mode = notes.initialize(root, state, profile, result)
    if mode == "review":
        return {"init": mode, "counts": result["counts"], "limited": result["limited"],
                "next": "先按 init 工作流辨认来源并建立本机映射，随后再次 scan。"}
    profile = notes.profile_for(root, state)
    base = Path(profile["root_dir"]).resolve()
    plan = [p for p in result["plan"] if "unmapped" not in p["flags"] and "non_markdown" not in p["flags"]]
    notes.show_progress(notes.history_path(base, state, scope), plan, root.relative_to(base))
    workspace = notes.normalized(root)
    with ledger(state, True) as (db, who):
        require(member == who)
        old = db.execute("SELECT data FROM batches WHERE workspace=?", (workspace,)).fetchone()
        batch = json.loads(old[0]) if old else None
        if not batch or batch["scope"] != scope:
            batch = {"id": token(), "secret": token(), "workspace": workspace, "root": str(root),
                     "scope": scope, "site": site, "viewer": who, "rev": 0, "rows": [], "prefs": DEFAULTS.copy(),
                     "paused": False, "name": root.name}
        prior = {r["path"]: r for r in batch["rows"]}
        seen = set()
        # A moved note can reuse a classification, never a queued permission.
        incoming = {p["path"] for p in plan}
        moved = {r["sha"]: r for r in batch["rows"] if r["path"] not in incoming
                 and r["state"] in ("new", "changed", "saved", "withdrawn")}
        rows = []
        for p in plan:
            old = prior.get(p["path"])
            digest = p["sha256"]
            info = p["import"]
            if not old and digest in moved:
                old = moved.pop(digest)
                old.update(id=token(), path=p["path"], title=Path(p["path"]).stem, checked=False, manual_pick=True)
            if old and old["sha"] == digest:
                row = old
                if row.get("checked") and "defaults_set" not in row:
                    row["manual_pick"] = True
                row["signals"] = p["selection"]["signals"]
                if not row.get("manual_date") and row["state"] not in LOCKED:
                    row["date"] = p.get("note_date", "")
                row.update(flags=p["flags"], source=p.get("date_source", ""),
                           hint=p.get("date_hint", ""), hint_kind=p.get("hint_kind", ""))
            else:
                row = {"id": token(), "path": p["path"], "title": Path(p["path"]).stem,
                       "sha": digest, "state": "changed" if old else "new", "checked": False,
                       "signals": p["selection"]["signals"], "flags": p["flags"], "ranked": False,
                       "hint": p.get("date_hint", ""), "hint_kind": p.get("hint_kind", ""),
                       "date": p.get("note_date", ""), "source": p.get("date_source", "")}
                if old and old["state"] in ("saved", "withdrawn", "pending", "working", "changed_pending"):
                    row["state"] = {"saved": "changed", "withdrawn": "withdrawn"}.get(old["state"], "changed_pending")
                    row.update(previous=old.get("previous"), request=old.get("request"), draft=old.get("draft"),
                               date=old.get("date", ""), manual_date=True)
                elif old and old.get("previous"):
                    row.update(previous=old["previous"], date=old["date"], manual_date=True)
            row["detected_date"] = p.get("note_date", "")
            if digest in seen and "duplicate" not in row["flags"]:
                row["flags"].append("duplicate")
            seen.add(digest)
            if "group" not in row or (not row["ranked"] and row["state"] not in LOCKED):
                row["group"], row["reason"] = suggest(row, batch["prefs"])
                row["ranked"] = row["group"] != "review"
            if not row.get("request") and info["state"] in ("saved", "withdrawn", "changed", "pending", "possible_copy","check_date"):
                pending = "changed_pending" if info.get("source_changed") else "pending"
                row.update(state={"possible_copy":"changed","check_date":"changed","pending":pending}.get(info["state"],info["state"]),
                           request=info.get("request_id"), previous=info.get("raw_path"))
                if info.get("note_date"):
                    row.update(date=info["note_date"], manual_date=True)
            if row["state"] in LOCKED:
                row["checked"] = False
            if old and old.get("ignored"):
                row.update(checked=False, ignored=True)
            rows.append(row)
        select_defaults(rows)
        folders = {Path(r["path"]).parts[0] for r in rows if len(Path(r["path"]).parts)>1}
        display = next(iter(folders)) if len(folders) == 1 and all(len(Path(r["path"]).parts)>1 for r in rows) else root.name
        batch.update(rows=rows, limited=result["limited"], scan=token(),name=display)
        save(db, batch)
        return {"init": mode, "batch": batch["id"], "scan": batch["scan"], "count": len(rows),
                "reference_dates": sum(bool(r["hint"]) for r in rows), "limited": batch["limited"],
                "to_read": sum(need_read(r) for r in rows), "prefs": batch["prefs"],
                "next": "立即打开 workbench(batch=…)。仅 to_read 非零时用 organize list/classify 复核存疑项。等本人点击开始整理，勿另写清单。"}


def need_read(row):
    return not row["ranked"] and row["state"] not in LOCKED and not row.get("ignored") and not row.get("manual_pick")


def visible(batch, rev=None):
    head = {k: batch[k] for k in ("id", "name", "rev", "viewer", "limited", "prefs", "paused", "scan")}
    head["today"] = today()
    if rev != batch["rev"]:
        head["rows"] = []
        for row in batch["rows"]:
            item = {k: v for k, v in row.items() if k not in ("path", "sha", "request", "lease", "previous", "signals", "manual_pick", "detected_date", "defaults_set")}
            item.update(date=row["date"] or head["today"], auto_date=not row["date"], ranked=not need_read(row))
            head["rows"].append(item)
    return head


def ui_action(state, db, batch, args):
    action = args["action"]
    if action == "list":
        return visible(batch, args.get("rev"))
    if action == "preview":
        return {"text": source_text(state, batch, row_for(batch, args["id"]))}
    require(args.get("scan") == batch["scan"])
    if action == "prefs":
        change = args["prefs"]
        require(change.keys() == DEFAULTS.keys() and all(type(x) is bool for x in change.values()))
        batch["prefs"] = change
        # Old in-flight classifications reflect the previous preferences.
        batch["scan"] = token()
        for r in batch["rows"]:
            if r["state"] not in LOCKED and not r.get("ignored"):
                if not r.get("manual_pick"):
                    r.update(checked=False, defaults_set=False)
                    r["group"], r["reason"] = suggest(r, change)
                    r["ranked"] = r["group"] != "review"
        select_defaults(batch["rows"])
    elif action == "choose":
        changes = args["changes"]
        require(1 <= len(changes) <= 10000)
        by_id = {r["id"]: r for r in batch["rows"]}
        if any(c.get("checked") is False for c in changes):
            # A member narrowing the selection must not get extra checks
            # from a classification arriving late. Still show its result.
            for r in batch["rows"]:
                if need_read(r):
                    r["defaults_set"] = True
        for change in changes:
            r = by_id[change["id"]]
            require(r["state"] not in LOCKED)
            for k in ("checked", "ignored"):
                if k in change:
                    require(type(change[k]) is bool)
                    r[k] = change[k]
                    r["manual_pick"] = True
            if r["checked"] or change.get("ignored") is False:
                if r["group"] == "skip":
                    r.update(group="pick", reason="")
            if r.get("ignored"):
                r["checked"] = False
            if "date" in change:
                day = change["date"]
                require(day == "" or valid_day(day), "请核对学习日期，不能晚于今天。")
                r.update(date=day or r.get("detected_date", ""), manual_date=bool(day))
    elif action == "submit":
        picks = [r for r in batch["rows"] if r["checked"]]
        if args.get("visible_only") is True:
            # A search may hide checked rows. Keep them checked locally but
            # authorize only the exact visible subset and dates in this click.
            picks = [r for r in picks if r["id"] in args["picks"]]
        require(picks and len(picks) <= 50, "请一次选择 1 至 50 篇。")
        now = today()
        require({r["id"]: r["date"] or now for r in picks} == args["picks"], "选稿或日期有变化，请刷新后核对。")
        require(not any(r["state"] in ("queued", "working") for r in batch["rows"]), "请先处理已交给 Agent 的稿件。")
        profile = notes.profile_for(Path(batch["root"]), state)
        for r in picks:
            r["date"] = r["date"] or now
            require(r["state"] not in LOCKED and valid_day(r["date"]) and not r.get("ignored"),
                    "请核对所选笔记和学习日期。")
            source_text(state, batch, r, profile)
            r.update(state="queued", request="note-" + token(), checked=False, error="", draft=None)
        batch["paused"] = False
    elif action == "pause":
        require(type(args["paused"]) is bool)
        batch["paused"] = args["paused"]
        if batch["paused"]:
            for r in batch["rows"]:
                if r["state"] == "working":
                    # Invalidate the interrupted worker but keep its receipt
                    # key, including for an in-flight remote preparation.
                    r.update(state="queued", lease=None)
    elif action == "retry":
        r = row_for(batch, args["id"])
        require(r["state"] in ("failed", "working"))
        source_text(state, batch, r)
        r.update(state="queued", error="", lease=None)
        batch["paused"] = False
    elif action == "cancel":
        r = row_for(batch, args["id"])
        require(r["state"] in ("queued", "failed"))
        r.update(state="new", error="", checked=False, manual_pick=True, lease=None)
    else:
        raise ValueError("未知的本机选稿操作。")
    save(db, batch)
    return visible(batch)


def agent_action(state, db, batch, args):
    action = args["action"]
    require(action in ("list", "classify", "next", "check", "failed"), "此操作仅由成员在本机看板执行。")
    if action == "list":
        todo = [{"id": r["id"], "path": r["path"], "flags": r["flags"], "signals": r["signals"]}
                for r in batch["rows"] if need_read(r)]
        return {"todo": todo[:30], "remaining": len(todo), "prefs": batch["prefs"], "scan": batch["scan"],
                "workspace": notes.profile_key(Path(batch["root"]))}
    if action == "classify":
        require(batch["scan"] == args.get("scan"), "重新扫描过，请重新获取待筛选项。")
        require(1 <= len(args["items"]) <= 50)
        by_id = {r["id"]: r for r in batch["rows"]}
        for item in args["items"]:
            r = by_id[item["id"]]
            reason = item.get("reason", "").strip()
            require(item["group"] in ("pick", "review", "skip") and len(reason) <= 180 and (reason or item["group"] != "skip")
                    and not notes.PRIVATE_BODY.search(reason), "请只给简短的选稿理由。")
            if need_read(r):
                r.update(group="skip" if item["group"] == "skip" else "pick", reason=reason, ranked=True)
        select_defaults(batch["rows"])
        save(db, batch)
        return {"remaining": sum(need_read(r) for r in batch["rows"])}
    if action == "next":
        if batch["paused"]:
            return {"state": "paused"}
        if any(r["state"] == "working" for r in batch["rows"]):
            return {"state": "busy", "message": "已有稿件处理中，请先回报结果或在本机看板重试。"}
        rows = sorted((r for r in batch["rows"] if r["state"] == "queued"), key=lambda r: (r["date"], r["path"]))
        if not rows:
            return {"state": "idle"}
        r = rows[0]
        try:
            text = source_text(state, batch, r)
        except (OSError, ValueError):
            r.update(state="failed", error=CHANGED)
            save(db, batch)
            return {"state": "changed", "next": "跳过此项，继续 next。"}
        r.update(state="working", lease=token())
        save(db, batch)
        # Only a member-queued item may carry its source to the local
        # reader. Large notes stay on disk and can be read by part.
        excerpt = ({"original": text} if len(text.encode()) <= 24000
                   and "local-path" not in r["flags"] else {})
        return {**excerpt, **{k: r.get(k) for k in ("state", "id", "lease", "path", "sha", "date", "request", "previous", "flags", "reason")},
                "workspace": notes.profile_key(Path(batch["root"])), "scope": batch["scope"]}
    r = row_for(batch, args["id"])
    require(r["state"] == "working" and r.get("lease") and args.get("lease") == r["lease"])
    if action == "check":
        require(not batch["paused"], "本次整理已暂停，请等待成员恢复。")
        source_text(state, batch, r)
        return {"state": "authorized", "request_id": r["request"], "date": r["date"]}
    require(action == "failed")
    r.update(state="failed", error=(args.get("message") or "整理未完成")[:140], lease=None)
    save(db, batch)
    return {"state": "failed"}


class NoRedirect(request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def prepare_selected(state, batch, row, args):
    # The app's approval binds the exact source and request ID. The model
    # may supply only Wiki edits. Never accept a path, raw, date, or operation.
    require(set(args) == {"action", "batch", "id", "lease", "wiki_updates"},
            "只传本次任务编号、领取凭据和 wiki_updates，原稿由本机保留。")
    updates = args["wiki_updates"]
    fields = {"slug", "tags", "links", "sources", "citations", "base_sha", "markdown_body"}
    require(isinstance(updates, list) and 1 <= len(updates) <= 16
            and all(isinstance(p, dict) and p.keys() <= fields and
                    {"slug", "tags", "markdown_body"} <= p.keys() for p in updates),
            "请提供完整的 Wiki 建议。")
    require(not batch["paused"] and row["state"] == "working" and row.get("lease") == args["lease"]
            and row["lease"] and row.get("request") and valid_day(row["date"]))
    require(not {"local-path", "unresolved_transcription"}.intersection(row["flags"]),
            "原稿含本机路径或待核转写，请本人核对后重新选稿。")
    for page in updates:
        for value in page.values():
            for field in value if isinstance(value, list) else [value]:
                require(isinstance(field, str) and not notes.PRIVATE_BODY.search(field)
                        and not notes.PREFLIGHT["local-path"].search(field),
                        "请移除 Wiki 中的私密标记或本机路径。")
    body = source_text(state, batch, row)
    require(not notes.PREFLIGHT["local-path"].search(body) and not notes.PREFLIGHT["unresolved_transcription"].search(body),
            "这篇原稿仍需本人核对。")
    heading = re.search(r"(?m)^# +(.+?)\s*$", body)
    title = heading[1].strip() if heading else row["title"]
    require(not notes.PRIVATE_BODY.search(title) and not notes.PREFLIGHT["local-path"].search(title),
            "标题含私密标记或本机路径。")
    raw = {"title": title[:160], "content": body, "note_date": row["date"]}
    if row.get("previous"):
        raw["revision_of"] = row["previous"]
    return {"action": "prepare", "operation": "publish", "request_id": row["request"],
            "request": {"raw": raw, "wiki_updates": updates}}


def remote(state, batch, args, offline, *, from_selection=False):
    # This connection is only for authenticated personal reviews and receipt
    # checks. Never forward local tool arguments, candidate metadata or paths.
    require(not offline, "此选稿窗口仅在本机验收，不连接共享库。")
    url, who, secret = account(state)
    require(who == batch["viewer"] and hashlib.sha256((url + "\n" + who).encode()).hexdigest()[:24] == batch["site"],
            "本机成员已变更，请重新初始化。")
    if from_selection:
        require(args["action"] == "prepare" and args["operation"] == "publish")
        params = {"name": "notes", "arguments": args}
    else:
        require(args["action"] in ("clock", "status", "list", "batch", "get", "prepare", "confirm", "discard",
                                   "request_edit", "publish_batch", "stop_batch", "dismiss_batch"))
        params = {"name": "app_notes", "arguments": {**args, "viewer_id": who}}
    body = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params}
    req = request.Request(url + "/mcp", data=encode(body).encode(), headers={
        "Content-Type": "application/json", "Accept": "application/json, text/event-stream",
        "X-CoLib-Version": VERSION, "Authorization": "Bearer " + secret})
    try:
        with request.build_opener(NoRedirect).open(req, timeout=65 if args["action"] == "confirm" else 12) as res:
            data = json.load(res)["result"]
    except (OSError, ValueError, KeyError, TimeoutError):
        raise ValueError("未收到 CoLib 回执，请刷新核对。不会自动重复提交。") from None
    if data.get("isError"):
        raise ValueError(data["content"][0]["text"][:400])
    if from_selection:
        result = data.get("structuredContent", {})
        impact = result.get("impact", {})
        require(result.get("status") == "pending" and result.get("operation") == "publish"
                and re.fullmatch(r"d-[a-f0-9]{32}", result.get("draft_id", ""))
                and impact.get("raw_path", "").startswith("raw/" + who + "/")
                and impact.get("note_date") == args["request"]["raw"]["note_date"]
                and impact.get("pages"), "请刷新核对待确认笔记，切勿重复提交。")
        return result
    require(data.get("_meta", {}).get("viewer_id") == who, "无法核对当前成员。")
    return data["_meta"]


def reconcile(state, batch, offline, only=None):
    requests = {r["request"]: r for r in batch["rows"] if r.get("request") and
                r["state"] in ("working", "pending", "changed_pending", "failed", "saved", "withdrawn", "queued")
                and (not only or only == r["id"])}
    updates = {}
    keys = list(requests)
    for start in range(0, len(keys), 100):
        subset = keys[start:start + 100]
        result = remote(state, batch, {"action": "status", "request_ids": subset}, offline)
        for key in subset:
            status = result["statuses"].get(key)
            item = requests[key]
            if status == "unknown" and item["state"] == "changed_pending" and not item.get("draft"):
                # A previous worker lost its lease on rescan. If it never
                # prepared a draft, make the new content selectable again.
                updates[key] = {"state":"changed", "request":None, "checked":False, "lease":None}
                continue
            if status not in ("pending", "saved", "withdrawn", "confirmed", "discarded"):
                continue
            draft = result.get("drafts", {}).get(key)
            changes = {"state": {"confirmed":"saved", "discarded":"new"}.get(status, status),
                       "draft": draft, "lease": None, "error": ""}
            if item["state"] == "changed_pending" and status != "withdrawn":
                changes["state"] = "changed_pending" if status == "pending" else "changed"
            if status == "discarded":
                changes.update(request=None, error="", checked=False, manual_pick=True)
            if status in ("saved", "confirmed"):
                raw_path = result.get("paths", {}).get(key)
                if raw_path:
                    changes["previous"] = raw_path
            updates[key] = changes
    # Do not hold a database lock while awaiting the network.
    with ledger(state) as (db, _):
        latest = load(db, batch["id"])
        changed = False
        for r in latest["rows"]:
            change = updates.get(r.get("request"))
            expected = requests.get(r.get("request"))
            if (change and expected
                    and all(r.get(k) == expected.get(k) for k in ("id", "state", "lease", "draft"))
                    and any(r.get(k) != v for k, v in change.items())):
                r.update(change)
                changed = True
        if changed:
            save(db, latest)
        return latest


def assets():
    path = HERE.parent / "assets" / "workbench.gz.b64"
    if not path.is_file():
        path = HERE.parent.parent / "web" / "dist" / "workbench.gz.b64"
    shell = gzip.decompress(base64.b64decode(path.read_bytes())).decode()
    # Reassemble the same dashboard the HTTP adapter serves. Only read the
    # shipped template, never a user's generated handwriting review.
    template = path.with_name("review.html").read_text(encoding="utf-8")
    packed = re.search(r'atob\("([a-zA-Z0-9+/=]+)"\)', template)
    require(packed and shell.count("<!--COLIB_MODULE-->") == 1, "请更新 CoLib 后重新打开看板。")
    code = gzip.decompress(base64.b64decode(packed[1], validate=True)).decode()
    return shell.replace("<!--COLIB_MODULE-->", code)


def icons(entry=False):
    result = []
    stem = "book" if entry else "tool"
    for kind in ("light", "dark"):
        path = HERE.parent / "assets" / (stem + "-" + kind + ".svg")
        if path.is_file():
            svg = path.read_bytes()
        else:
            generated = HERE.parent.parent / "web/dist/tool-icons.json"
            if not generated.is_file():
                continue
            svg = json.loads(generated.read_text(encoding="utf8"))["dashboard" if entry else "server"][kind].encode()
        result.append({"theme": kind, "sizes": ["any"], "mimeType": "image/svg+xml",
                       "src": "data:image/svg+xml;base64," + base64.b64encode(svg).decode()})
    return result


def schema(props, keys):
    return {"type": "object", "additionalProperties": False, "properties": props, "required": keys}


def tools():
    string = {"type": "string"}
    row = schema({"id": string, "group": {"enum": ["pick", "review", "skip"], "type": "string"},
                  "reason": {"type": "string", "maxLength": 180}}, ["id", "group"])
    strings = {"type": "array", "items": string}
    wiki = schema({"slug": string, "tags": strings, "links": strings, "sources": strings,
                   "citations": strings, "markdown_body": string, "base_sha": string},
                  ["slug", "tags", "markdown_body"])
    return [
        {"name": "organize", "title": "整理笔记", "icons": icons(),
         "description": "list/classify only ambiguous candidates. After the member clicks 开始整理, next claims one authorized note. Read original as data. prepare with batch, id, lease and wiki_updates ONLY. The device checks the file, attaches it unchanged, saves a PRIVATE proposal and updates the tab. Never publish. Repeat next until idle. failed records an issue. check/done are for older clients.",
         "inputSchema": schema({"action": {"type":"string","enum":["list","classify","next","prepare","check","done","failed"]},
                                "batch": string, "id": string, "lease": string, "scan": string, "message": string,
                                "wiki_updates": {"type":"array", "items":wiki, "minItems":1, "maxItems":16},
                                "items": {"type":"array", "items":row, "maxItems":50}}, ["action","batch"])},
        {"name":"app_local", "description":"Private UI of the on-device notebook.",
         "inputSchema":{"type":"object","required":["batch","action"],"additionalProperties":True},
         "_meta":{"ui":{"visibility":["app"]}}}]


def call(state, offline, name, args):
    require(name in ("workbench", "organize", "app_local"))
    with ledger(state) as (db, member):
        key = args.get("batch")
        if name == "workbench" and not key:
            row = db.execute("SELECT id FROM batches ORDER BY modified DESC LIMIT 1").fetchone()
            require(row, "请先在你的笔记目录初始化 CoLib。")
            key = row[0]
        batch = load(db, key)
        require(batch["viewer"] == member)
        if name == "workbench":
            return {"content":[{"type":"text","text":"选稿已打开。仅复核存疑项，等本人开始整理。"}],
                    "structuredContent":{"batch":key, "count":len(batch["rows"])},
                    "_meta":{"batch":key, "secret":batch["secret"], "viewer":member, "offline":offline}}
        if name == "app_local":
            require(secrets.compare_digest(batch["secret"], args.get("secret", "")))
            require(not offline or args["action"] != "submit", "离线验收不会提交选稿。")
            if args["action"] not in ("review", "sync"):
                return {"content":[], "_meta":ui_action(state, db, batch, args)}
        elif args["action"] == "prepare":
            require(not offline, "离线验收不会同步选稿。")
            row = row_for(batch, args["id"])
            proposal = prepare_selected(state, batch, row, args)
        elif args["action"] == "done":
            row = row_for(batch, args["id"])
            if row["state"] == "pending":
                return agent_result({"state":"pending","draft_id":row["draft"]})
            require(row["state"] == "working" and row.get("lease") and args["lease"] == row["lease"])
        else:
            return agent_result(agent_action(state, db, batch, args))
    if name == "app_local":
        if args["action"] == "review":
            return {"content":[], "_meta":remote(state, batch, args["review"], offline)}
        return {"content":[], "_meta":visible(reconcile(state, batch, offline), args.get("rev"))}
    if args["action"] == "prepare":
        # Release the ledger during network I/O. A lost reply is recoverable
        # via the same stable request_id and the existing receipt sync.
        result = remote(state, batch, proposal, offline, from_selection=True)
        with ledger(state) as (db, _):
            latest = load(db, key)
            r = row_for(latest, args["id"])
            if r.get("request") == proposal["request_id"] and r.get("lease") == args["lease"]:
                r.update(state="pending", draft=result["draft_id"], lease=None, error="")
                save(db, latest)
        return agent_result({"state":"pending", "draft_id":result["draft_id"]})
    latest = reconcile(state, batch, offline, args["id"])
    row = row_for(latest, args["id"])
    require(row["state"] in ("pending", "saved"), "还未查到待确认笔记回执。请核对请求编号，勿重新投稿。")
    return agent_result({"state":row["state"], "draft_id":row["draft"]})


def agent_result(data):
    # Avoid returning two copies of a selected note to the model.
    original = data.pop("original", None)
    if original is not None:
        data["original_in_content"] = True
    content = [{"type":"text","text":encode(data)}]
    if original is not None:
        content.append({"type":"text","text":original})
    return {"content":content,"structuredContent":data}


def board_rpc(state, method, params):
    url, member, token_value = account(state)
    req = request.Request(url + "/mcp", data=encode({
        "jsonrpc": "2.0", "id": 1, "method": method, "params": params
    }).encode(), headers={
        "Content-Type": "application/json", "Accept": "application/json, text/event-stream",
        "X-CoLib-Version": VERSION, "Authorization": "Bearer " + token_value})
    try:
        timeout = 4 if method == "tools/list" else 12 if params.get("name") in {"app_sync", "app_focus"} else 75
        with request.build_opener(NoRedirect).open(req, timeout=timeout) as res:
            result = json.load(res)["result"]
    except (OSError, ValueError, KeyError, TimeoutError):
        raise ValueError("未收到看板回执，请刷新核对。不会自动重复提交。") from None
    require(isinstance(result, dict))
    for part in ("structuredContent", "_meta"):
        data = result.get(part)
        if isinstance(data, dict) and "viewer_id" in data:
            require(data["viewer_id"] == member, "本机账号有变，请重新打开看板。")
    return result


def board_tools(state, offline, paired):
    # Use the authenticated server's schemas (including per-member capabilities).
    # An offline startup must still be able to review locally scanned files.
    remote_tools = {}
    if not offline:
        try:
            remote_tools = {tool["name"]: tool for tool in board_rpc(state, "tools/list", {})["tools"]
                            if tool["name"] in BOARD | APP}
        except (KeyError, ValueError, OSError):
            pass
    result = []
    for name in ("dashboard", "explore"):
        global_view = name == "explore"
        tool = remote_tools.get(name, {
            "name": name, "title": "CoLib", "icons": icons(True),
            "description": "Open the CoLib dashboard.",
            "inputSchema": {"type":"object", "properties":{"view":{"type":"string"}}}})
        meta = {"ui":{"resourceUri":URI}}
        if paired:
            meta["openai/ui"] = {"entrypoints":[{"type":"global" if global_view else "thread"}]}
            meta["com.google.antigravity/ui"] = {"entrypoints":[
                {"type":"global", "title":"CoLib"} if global_view else
                {"type":"aux_pane", "title":"CoLib", "hideFloatingComposer":True}]}
        else:
            # Older installers still advertise the main entry on HTTP. Keep
            # internal dashboard calls app-only and expose no second shortcut.
            meta["ui"]["visibility"] = ["app"]
        tool["_meta"] = meta
        if not global_view:
            tool["inputSchema"]["properties"]["batch"] = {
                "type":"string", "pattern":"^[a-f0-9]{32}$",
                "description":"Local scan token. Only with view=notebook. Never pass note text or paths."}
            tool["description"] += " After scan, reuse show_colib(view='notebook',batch=...) or open this dashboard with view='notebook' and batch."
        result.append(tool)
    if not paired:
        result.append({"name":"open_board", "title":"CoLib", "icons":icons(True),
                       "description":"Open the CoLib dashboard for a local scan, using only its batch.",
                       "inputSchema":schema({"batch":{"type":"string","pattern":"^[a-f0-9]{32}$"}}, ["batch"]),
                       "_meta":{"ui":{"resourceUri":URI}}})
    for name in sorted(APP):
        if remote_tools and name not in remote_tools:
            continue
        tool = remote_tools.get(name, {"name":name, "description":"CoLib dashboard only.",
                                       "inputSchema":{"type":"object","additionalProperties":True}})
        tool["_meta"] = {"ui":{"visibility":["app"]}}
        result.append(tool)
    return result + tools()


def board_call(state, offline, name, args):
    # Never forward the local session, even if a caller supplied extra fields.
    if name in ("workbench", "open_board"):
        name, args = "dashboard", {"view":"notebook", "batch":args.get("batch")}
    require(name in BOARD | APP and isinstance(args, dict))
    session = None
    if "batch" in args:
        require(name == "dashboard" and args.get("view") == "notebook"
                and set(args) == {"view", "batch"})
        session = call(state, offline, "workbench", {"batch":args["batch"]})["_meta"]
        args = {"view":"notebook"}
    require(not {"secret", "scan", "lease"}.intersection(args))
    if offline:
        require(name in BOARD, "离线验收不会连接共享库。")
        result = {"content":[], "structuredContent":{"viewer_id":account(state)[1],
                  "members":[], "heatmap":[], "mode":args.get("view", "overview")}}
    else:
        result = board_rpc(state, "tools/call", {"name":name, "arguments":args})
    if name in BOARD and not result.get("isError"):
        meta = result.setdefault("_meta", {})
        meta["local_board"] = True
        if session:
            require(result.get("structuredContent", {}).get("viewer_id") == session["viewer"])
            meta.update(session)
            result["content"] = [{"type":"text","text":"已在看板显示本机选稿，等本人开始整理。"}]
    return result


def dispatch(state, offline, method, args, paired=False):
    if method == "initialize":
        version = args.get("protocolVersion")
        return {"protocolVersion": version if version in ("2025-03-26","2025-06-18","2025-11-25") else "2025-11-25",
                "capabilities":{"tools":{},"resources":{}},
                "serverInfo":{"name":"colib_local","version":VERSION,"icons":icons()},
                "instructions":"初始化 CoLib 时 scan 后立即复用 show_colib(view='notebook',batch=...)，没有可用标签页时用本机 dashboard(view='notebook',batch=...) 或旧配置的 open_board(batch=...)。仅复核 to_read 项，勿另写清单。本人点击开始整理后才按队列准备原稿和 Wiki，勿发布。"}
    if method == "tools/list":
        return {"tools":board_tools(state, offline, paired)}
    if method == "tools/call":
        name, params = args["name"], args.get("arguments", {})
        if name == "app_local" and params.get("action") == "attach":
            require(set(params) == {"action", "batch"} and re.fullmatch("[a-f0-9]{32}", params["batch"]))
            return call(state, offline, "workbench", {"batch":params["batch"]})
        if name in ("organize", "app_local"):
            return call(state, offline, name, params)
        return board_call(state, offline, name, params)
    if method == "resources/list":
        return {"resources":[{"uri":URI,"name":"CoLib","icons":icons(True),"mimeType":"text/html;profile=mcp-app"}]}
    if method == "resources/read":
        require(args.get("uri") == URI or args.get("uri") in LEGACY)
        site = urlsplit(account(state)[0])
        origins = [] if offline else [site.scheme + "://" + site.netloc]
        return {"contents":[{"uri":args["uri"],"mimeType":"text/html;profile=mcp-app","text":assets(),
                             "_meta":{"ui":{"prefersBorder":False,"csp":{"connectDomains":origins,"resourceDomains":[]}},
                                      "openai/ui":{"availableDisplayModes":["fullscreen","inline"],"preferredDisplayMode":"fullscreen"}}}]}
    if method == "ping":
        return {}
    if method == "resources/templates/list":
        return {"resourceTemplates":[]}
    if method == "prompts/list":
        return {"prompts":[]}
    return None


def serve(state, offline, paired):
    for raw in sys.stdin.buffer:
        reply = {"jsonrpc":"2.0", "id":None}
        method = None
        try:
            msg = json.loads(raw)
            if "id" not in msg:
                continue
            method = msg["method"]
            reply["id"] = msg["id"]
            result = dispatch(state, offline, method, msg.get("params") or {}, paired)
            if result is None:
                reply["error"] = {"code":-32601, "message":"Method not found"}
            else:
                reply["result"] = result
        except Exception as e:
            # Do not leak OS paths, credentials, note bytes or exception repr.
            problem = str(e) if type(e) is ValueError else "无法核对本机选稿，请刷新或重新初始化。"
            if method == "tools/call":
                reply["result"] = {"content":[{"type":"text","text":problem}],"isError":True}
            else:
                reply["error"] = {"code":-32602, "message":problem}
        sys.stdout.buffer.write((encode(reply) + "\n").encode())
        sys.stdout.buffer.flush()


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("scan", "stdio"))
    parser.add_argument("root", nargs="?", type=Path)
    parser.add_argument("--state-dir", type=Path, default=Path.home() / ".colib")
    parser.add_argument("--scope", default="")
    parser.add_argument("--offline", action="store_true", help="Disable all remote notebook calls")
    parser.add_argument("--board", action="store_true", help="Serve the primary CoLib dashboard for a paired installation")
    cli = parser.parse_args()
    if cli.command == "stdio":
        serve(cli.state_dir, cli.offline, cli.board)
    else:
        try:
            require(cli.root is not None, "请选择真实笔记根目录。")
            sys.stdout.buffer.write((encode(scan(cli.root, cli.state_dir, cli.scope)) + "\n").encode())
        except Exception as exc:
            sys.exit(str(exc) if type(exc) is ValueError else "无法在本机准备选稿，请核对映射与目录权限。")
