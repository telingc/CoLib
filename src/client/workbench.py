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
URI = "ui://colib-local/v" + VERSION + "/notebook.html"
DEFAULTS = {"cards": True, "extracts": True, "attempts": True}
PENDING = ("queued", "working", "failed")
LOCKED = (*PENDING, "pending", "saved", "withdrawn", "changed_pending")
CHANGED = "原稿或排除规则有变化，请重新初始化并勾选。"


def require(condition, msg="请求已过期，请刷新本次整理。"):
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


def source_text(state, batch, row):
    # Re-run the same privacy filters for the one approved relative path. Never
    # follow editor links, image URLs, includes, symlinks or project programs.
    root = Path(batch["root"])
    focus = Path(row["path"])
    require(root.is_dir() and not notes.linked(root) and notes.normalized(root) == batch["workspace"]
            and focus.parts and not focus.anchor and ".." not in focus.parts and ":" not in row["path"], CHANGED)
    profile = notes.profile_for(root, state)
    require(profile and root.is_relative_to(Path(profile["root_dir"]).resolve()), CHANGED)
    plan = notes.inventory(root, profile, True, focus)["plan"]
    require(len(plan) == 1 and plan[0]["path"] == row["path"]
            and "unmapped" not in plan[0]["flags"] and plan[0]["sha256"] == row["sha"], CHANGED)
    path = root / focus
    require(not notes.linked(path) and path.resolve().is_relative_to(root) and path.stat().st_size <= notes.MAX_BYTES, CHANGED)
    raw = path.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == row["sha"], CHANGED)
    return raw.decode("utf-8-sig")


def suggest(row, prefs):
    signals = row["signals"]
    if "quick_card" in signals and prefs["cards"]:
        return "skip", "复习卡片，默认略过。"
    if "brief" in signals and prefs["extracts"] and "personal_question_or_view" not in signals:
        return "skip", "可能是短摘录或模板，待 Agent 复核。"
    if prefs["attempts"] and "personal_question_or_view" in signals:
        return "review", "发现个人见解或疑问，等待核对上下文。"
    if "reasoning" in signals:
        return "review", "包含推理过程，等待核对完整性。"
    return "review", "等待 Agent 阅读原稿。"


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
                old.update(id=token(), path=p["path"], title=Path(p["path"]).stem, checked=False)
            if old and old["sha"] == digest:
                row = old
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
                row["group"], row["reason"] = suggest(row, batch["prefs"])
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
        folders = {Path(r["path"]).parts[0] for r in rows if len(Path(r["path"]).parts)>1}
        display = next(iter(folders)) if len(folders) == 1 and all(len(Path(r["path"]).parts)>1 for r in rows) else root.name
        batch.update(rows=rows, limited=result["limited"], scan=token(),name=display)
        save(db, batch)
        return {"init": mode, "batch": batch["id"], "scan": batch["scan"], "count": len(rows),
                "reference_dates": sum(bool(r["hint"]) for r in rows), "limited": batch["limited"],
                "to_read": sum(need_read(r) for r in rows), "prefs": batch["prefs"],
                "next": "立即用本机 workbench(batch=…) 打开选稿，随后用 organize 的 list 和 classify 分批复核。不要输出清单文件。"}


def need_read(row):
    return not row["ranked"] and row["state"] not in LOCKED and not row.get("ignored")


def visible(batch, rev=None):
    head = {k: batch[k] for k in ("id", "name", "rev", "viewer", "limited", "prefs", "paused", "scan")}
    head["today"] = today()
    if rev != batch["rev"]:
        head["rows"] = [{k: v for k, v in row.items() if k not in ("path", "sha", "request", "lease", "previous")}
                        for row in batch["rows"]]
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
                r["ranked"] = False
                r["group"], r["reason"] = suggest(r, change)
    elif action == "choose":
        changes = args["changes"]
        require(1 <= len(changes) <= 10000)
        by_id = {r["id"]: r for r in batch["rows"]}
        for change in changes:
            r = by_id[change["id"]]
            require(r["state"] not in LOCKED)
            for k in ("checked", "ignored"):
                if k in change:
                    require(type(change[k]) is bool)
                    r[k] = change[k]
            if r.get("ignored"):
                r["checked"] = False
            if "date" in change:
                day = change["date"]
                require(day == "" or valid_day(day), "请核对学习日期，不能晚于今天。")
                r.update(date=day, manual_date=True)
    elif action == "submit":
        picks = [r for r in batch["rows"] if r["checked"]]
        require(picks and len(picks) <= 50, "请一次选择 1 至 50 篇。")
        require({r["id"]: r["date"] for r in picks} == args["picks"], "选稿范围有变化，请核对后重试。")
        require(not any(r["state"] in ("queued", "working") for r in batch["rows"]), "请先处理已交给 Agent 的稿件。")
        for r in picks:
            require(r["state"] not in LOCKED and valid_day(r["date"]) and not r.get("ignored"),
                    "请补充所选笔记的学习日期。")
            source_text(state, batch, r)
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
        r.update(state="new", error="", checked=False, lease=None)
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
            reason = item["reason"].strip()
            require(item["group"] in ("pick", "review", "skip") and 1 <= len(reason) <= 180
                    and not notes.PRIVATE_BODY.search(reason), "请只给简短的选稿理由。")
            if need_read(r):
                r.update(group=item["group"], reason=reason, ranked=True)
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
            source_text(state, batch, r)
        except (OSError, ValueError):
            r.update(state="failed", error=CHANGED)
            save(db, batch)
            return {"state": "changed", "next": "跳过此项，继续 next。"}
        r.update(state="working", lease=token())
        save(db, batch)
        return {**{k: r.get(k) for k in ("state", "id", "lease", "path", "sha", "date", "request", "previous", "flags", "reason")},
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


def remote(state, batch, args, offline):
    # This connection is only for authenticated personal reviews and receipt
    # checks. Never forward local tool arguments, candidate metadata or paths.
    require(not offline, "此选稿窗口仅在本机验收，不连接共享库。")
    url, who, secret = account(state)
    require(who == batch["viewer"] and hashlib.sha256((url + "\n" + who).encode()).hexdigest()[:24] == batch["site"],
            "本机成员已变更，请重新初始化。")
    require(args["action"] in ("clock", "status", "list", "get", "prepare", "confirm", "discard", "request_edit"))
    body = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "app_notes", "arguments": {**args, "viewer_id": who}}}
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
                changes.update(request=None, error="旧草稿已丢弃，可重新选择。")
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
    return gzip.decompress(base64.b64decode(path.read_bytes())).decode()


def icons():
    result = []
    for kind in ("light", "dark"):
        path = HERE.parent / "assets" / ("tool-" + kind + ".svg")
        if path.is_file():
            result.append({"theme": kind, "sizes": ["any"], "mimeType": "image/svg+xml",
                           "src": "data:image/svg+xml;base64," + base64.b64encode(path.read_bytes()).decode()})
    return result


def schema(props, keys):
    return {"type": "object", "additionalProperties": False, "properties": props, "required": keys}


def tools():
    string = {"type": "string"}
    row = schema({"id": string, "group": {"enum": ["pick", "review", "skip"], "type": "string"},
                  "reason": {"type": "string", "maxLength": 180}}, ["id", "group", "reason"])
    return [
        {"name": "workbench", "title": "本次整理", "icons": icons(),
         "description": "Open the local CoLib notebook tab immediately after the installed workbench.py scan. Use batch from scan. Omit batch only to resume the last session.",
         "inputSchema": schema({"batch": string}, []),
         "_meta": {"ui": {"resourceUri": URI}, "openai/ui": {"entrypoints": [{"type": "thread"}]},
                   "com.google.antigravity/ui": {"entrypoints": [{"type": "aux_pane", "title":"本次整理", "hideFloatingComposer":True}]}}},
        {"name": "organize", "title": "整理笔记", "icons": icons(),
         "description": "Local selection only. list unranked sources, classify with scan and items. Never select for the user. After their request, next claims one checked source. check id+lease before notes.prepare using that request_id. Then done verifies a private receipt or failed records an issue. No publishing.",
         "inputSchema": schema({"action": {"type":"string","enum":["list","classify","next","check","done","failed"]},
                                "batch": string, "id": string, "lease": string, "scan": string, "message": string,
                                "items": {"type":"array", "items":row, "maxItems":50}}, ["action","batch"])},
        {"name":"app_local", "description":"Private UI of the on-device notebook.",
         "inputSchema":{"type":"object","required":["batch","secret","action"],"additionalProperties":True},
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
            return {"content":[{"type":"text","text":"已准备本机选稿视图。请继续分批筛选，勿另写清单或投稿。"}],
                    "structuredContent":{"batch":key, "count":len(batch["rows"])},
                    "_meta":{"batch":key, "secret":batch["secret"], "viewer":member, "offline":offline}}
        if name == "app_local":
            require(secrets.compare_digest(batch["secret"], args.get("secret", "")))
            require(not offline or args["action"] != "submit", "离线验收不会提交选稿。")
            if args["action"] not in ("review", "sync"):
                return {"content":[], "_meta":ui_action(state, db, batch, args)}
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
    latest = reconcile(state, batch, offline, args["id"])
    row = row_for(latest, args["id"])
    require(row["state"] in ("pending", "saved"), "还未查到私有草稿回执。请核对请求编号，勿重新投稿。")
    return agent_result({"state":row["state"], "draft_id":row["draft"]})


def agent_result(data):
    return {"content":[{"type":"text","text":encode(data)}],"structuredContent":data}


def dispatch(state, offline, method, args):
    if method == "initialize":
        version = args.get("protocolVersion")
        return {"protocolVersion": version if version in ("2025-03-26","2025-06-18","2025-11-25") else "2025-11-25",
                "capabilities":{"tools":{},"resources":{}},
                "serverInfo":{"name":"colib_local","version":VERSION,"icons":icons()},
                "instructions":"「初始化 CoLib」必须连续完成本机 scan、workbench 展示、organize 分批筛选，勿写 Markdown 清单。仅本人在选稿界面决定整理范围。"}
    if method == "tools/list":
        return {"tools":tools()}
    if method == "tools/call":
        return call(state, offline, args["name"], args.get("arguments", {}))
    if method == "resources/list":
        return {"resources":[{"uri":URI,"name":"CoLib · 我的笔记","mimeType":"text/html;profile=mcp-app"}]}
    if method == "resources/read":
        require(args.get("uri") in (URI, "ui://colib-local/v0.7.2/notebook.html"))
        return {"contents":[{"uri":args["uri"],"mimeType":"text/html;profile=mcp-app","text":assets(),
                             "_meta":{"ui":{"prefersBorder":False,"csp":{"connectDomains":[],"resourceDomains":[]}},
                                      "openai/ui":{"availableDisplayModes":["fullscreen","inline"],"preferredDisplayMode":"fullscreen"}}}]}
    if method == "ping":
        return {}
    if method == "resources/templates/list":
        return {"resourceTemplates":[]}
    if method == "prompts/list":
        return {"prompts":[]}
    return None


def serve(state, offline):
    for raw in sys.stdin.buffer:
        reply = {"jsonrpc":"2.0", "id":None}
        method = None
        try:
            msg = json.loads(raw)
            if "id" not in msg:
                continue
            method = msg["method"]
            reply["id"] = msg["id"]
            result = dispatch(state, offline, method, msg.get("params") or {})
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
    cli = parser.parse_args()
    if cli.command == "stdio":
        serve(cli.state_dir, cli.offline)
    else:
        try:
            require(cli.root is not None, "请选择真实笔记根目录。")
            sys.stdout.buffer.write((encode(scan(cli.root, cli.state_dir, cli.scope)) + "\n").encode())
        except Exception as exc:
            sys.exit(str(exc) if type(exc) is ValueError else "无法在本机准备选稿，请核对映射与目录权限。")
