"""Inspect local notes without running project code or using the network.

Read-only by default. Explicit init or import actions use the local state directory only.
"""
import argparse
from contextlib import closing, nullcontext
from collections import Counter, defaultdict
from datetime import date, datetime, timezone
from fnmatch import fnmatchcase
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import secrets
import sqlite3
import stat
import sys
import tempfile

HIDDEN = {"private", "personal", "daily", "draft", "drafts", "backup", "backups",
          "secrets", "credentials", "wip", "trash", "日记", "私密", "草稿", "备份"}
IGNORE = HIDDEN | {"node_modules", "venv", "target", "vendor", "__pycache__", "cache", "coverage"}
OUTPUT = {"_site", "site", "dist", "_build", "build", "public", "generated", "out", "export", "exports"}
NOTES = {".md", ".markdown", ".mdx", ".qmd", ".org", ".tex", ".rst", ".typ", ".ipynb"}
CONFIG = {
    "readme.md": "readme", "agents.md": "workspace-rules", "summary.md": "navigation",
    "mkdocs.yml": "mkdocs", "mkdocs.yaml": "mkdocs", "_quarto.yml": "quarto",
    "_config.yml": "site", "_toc.yml": "navigation", "book.toml": "mdbook",
    "conf.py": "sphinx", "package.json": "node", "makefile": "make",
    "pyproject.toml": "python", "quartz.config.ts": "quartz", "hugo.toml": "hugo",
    "docusaurus.config.ts": "docusaurus", "docusaurus.config.js": "docusaurus",
    "index.yml": "navigation", "manifest.json": "manifest",
}
BUILD = re.compile(r"^(?:build|render|generate|compile|sync|export|publish|preprocess|convert|main)(?:[._-].*)?\.(?:py|js|mjs|ts|sh|ps1|lua|rb)$", re.I)
SENSITIVE = re.compile(r"(?:^|[_. -])(?:private|draft|secret|token|password|credential|keyfile|wip)s?(?:[_. -]|$)", re.I)
PRIVATE_BODY = re.compile(r"(?m)(?:^|\s)#(?:private|wip|draft)\b|^\s*(?:private|draft|sensitive)\s*:\s*(?:true|yes|1)\b|clb_[a-z0-9_-]+_[0-9a-f]{40}\b|-----BEGIN .*PRIVATE KEY-----", re.I)
GENERATED = re.compile(r"auto[- ]?generated|do not edit|generated (?:from|by)|请勿(?:手工|手动)?修改|自动生成", re.I)
HINTS = {
    "wikilink": r"(?<!!)\[\[.+?\]\]", "embedded": r"!\[\[.+?\]\]",
    "yaml": r"\A---\s*\n", "include": r"\\(?:input|include)\{|!\s*INCLUDE|{{[<%]?\s*include",
    "tex-macro": r"\\(?:newcommand|renewcommand|def|DeclareMathOperator)\b",
    "callout": r"^>\s*\[!\w+\]|^!!!\s+\w+", "cross-ref": r"\\(?:ref|eqref|label)\{|@(?:eq|fig)-",
}
MAX_BYTES = 512 * 1024
MAX_PATHS = 10000
MAX_READ = 24 * 1024 * 1024
MARKDOWN = {".md", ".markdown"}

# Only named metadata and unambiguous full dates count. File creation and
# modification times change on checkout or copy and are never consulted.
STAMP = re.compile(r"(?<!\d)(\d{4})(?:[-._/年](\d{1,2})[-._/月](\d{1,2})日?|(\d{2})(\d{2}))(?!\d)")
FIELD = re.compile(r"^(note_date|date|created|created_at|笔记日期|学习日期|创建日期|日期)\s*[:：]\s*(.*)$", re.I)


def note_day(rel, text, today, date_fields=()):
    found = {}
    invalid = False

    def record(match, source):
        nonlocal invalid
        if not match:
            invalid = True
            return
        year, m, d, mm, dd = match.groups()
        try:
            day = date(int(year), int(m or mm), int(d or dd))
        except ValueError:
            invalid = True
        else:
            found.setdefault(day, source)

    lines = text[:16384].splitlines()
    front = bool(lines and lines[0].strip() == "---")
    body_lines = 0
    for line in lines[1:] if front else lines:
        if front and line.strip() in ("---", "..."):
            front = False
            continue
        if not front:
            body_lines += 1
            if body_lines > 12 or line.lstrip().startswith(("```", "~~~")):
                break
        field = FIELD.match(line)
        if not field and front and isinstance(date_fields, list) and date_fields:
            candidate = re.match(r"^([\w.-]{1,64})\s*[:：]\s*(.*)$", line)
            if candidate and candidate[1] in date_fields and not re.search(
                    r"updated|modified|review|verified|atlas_|修改|更新|复习|审核", candidate[1], re.I):
                field = candidate
        if field:
            value = field[2].strip().lstrip("'\"")
            source = ("yaml." if front else "body.") + field[1].lower()
            value = value.split("#", 1)[0]
            record(STAMP.match(value), source)
            # A range (e.g. two lectures in one file) needs a human decision.
            for match in list(STAMP.finditer(value))[1:]:
                record(match, source)
    for match in STAMP.finditer(rel):
        record(match, "path")
    if invalid:
        return {"date_issue": "invalid_date"}
    if len(found) != 1:
        return {"date_issue": "conflicting_dates" if found else "missing_date"}
    day, source = next(iter(found.items()))
    if day > today:
        return {"date_issue": "future_date"}
    return {"note_date": day.isoformat(), "date_source": source}


def creation_hint(text, today):
    """Keep Quiet Atlas creation evidence distinct from a solution's study date.

    Only parse the small, known subset of its front matter. In particular, a
    replacement question's timestamp is never evidence for the original node.
    """
    front = re.match(r"\A---\r?\n(.*?)^(?:---|\.\.\.)[ \t]*\r?$", text[:32768], re.S | re.M)
    if not front:
        return {}
    fields, history = {}, []
    in_history = False
    current = None
    for line in front[1].splitlines():
        field = re.fullmatch(r"(atlas_[a-z_]+):\s*(.*)", line)
        if line and not line[0].isspace():
            in_history = bool(field and field[1] == "atlas_question_history")
            if field:
                if field[1] in fields:
                    return {}
                fields[field[1]] = field[2].strip(" '\"")
        elif in_history:
            match = re.fullmatch(r"  - id:\s*(.*)", line)
            if match:
                current = match[1].strip(" '\"")
            elif current and line.startswith("    created:"):
                history.append((current, line[12:].strip(" '\"")))
    values = set()
    if fields.get("atlas_card_date"):
        values.add(("建卡", fields["atlas_card_date"]))
    if fields.get("atlas_id"):
        original = "core-" + fields["atlas_id"]
        history.append((fields.get("atlas_question_id"), fields.get("atlas_question_created")))
        values.update(("建题", value) for key, value in history if key == original and value)
    if len(values) != 1:
        return {}
    kind, value = values.pop()
    if not re.fullmatch(r"\d{4}-\d\d-\d\d(?:T\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[-+]\d\d:\d\d)?)?", value):
        return {}
    try:
        day = datetime.fromisoformat(value.replace("Z", "+00:00")).date()
    except ValueError:
        return {}
    return {"date_hint": day.isoformat(), "hint_kind": kind} if day <= today else {}

# Signals are hints for the local preview. Never resolve an attachment path
# or copy a matched value into the inventory returned to the Agent.
PREFLIGHT = {
    "attachment": re.compile(r"!\[\[|!\[[^\]\r\n]*\]\s*[\[(]|<img\b|\\includegraphics\b", re.I),
    "local-path": re.compile(r"file://|(?<![a-z0-9])(?:[a-z]:[\\/](?!(?:quad|qquad|frac|begin|left|right)(?=\s|[{}]|$))|/(?:Users|home)/|~/)", re.I),
    "unresolved_transcription": re.compile(r"⟦待核"),
    "unfinished": re.compile(r"(?im)^[ \t]*(?:[#>*-]+[ \t]*)?(?:TODO\b|TBD\b|待续|待补(?:证|全|充)?|未完|仅题号)"),
}


# Suggestions for the member's local shortlist only. Never send excerpts, infer
# quality from length alone, or turn the shortlist into a publication preset.
CARD_PATH = re.compile(r"(?:速记|闪卡|记忆卡|小卡片|单词卡|(?:^|[/_. -])(?:flash[-_ ]?cards?|anki|quick[-_ ]?notes?)(?:[/_. -]|$))", re.I)
CARD_BODY = re.compile(r"(?im)^(?:deck|anki|flashcard|card_type|atlas_card_date|atlas_card_summary)\s*:|(?:^|\s)#(?:flashcard|anki|速记)\b|\{\{c\d+::|(?:^|\n)[^\n]{1,90}::[^\n]{1,160}$")
VOICE = re.compile(r"我(?:发现|认为|猜|想|觉得|原来|起初|试|还没|曾|不确定|理解|意识|的理解|的问题|的推导)|换个角度|直觉上|有没有可能|能否|为什么|是否可以|反例|猜想|I (?:think|wonder|noticed|suspect|realized|tried)\b", re.I)
REASONING = re.compile(r"因此|所以|从而|代入|由此|假设|注意到|可得|这意味着|推导|于是|边界条件|证明|because|therefore|hence|suppose", re.I)


def selection_hint(origin, text):
    sample = text[:32768]
    card = CARD_PATH.search(origin) or CARD_BODY.search(sample)
    narration = re.sub(r"(?ms)\A---\r?\n.*?^---\s*$|^\x60{3}.*?^\x60{3}[^\n]*|\$\$.*?\$\$|^#[^\n]*", "", sample)
    # Length never rejects an idea. Only pure quotations or a structural
    # skeleton without content are safe to set aside without a second look.
    body = re.sub(r"(?ms)\A---\r?\n.*?^---\s*$|<!--.*?-->|^#[^\n]*", "", sample)
    prose = re.sub(r"(?m)^ *[>│].*$", "", narration)
    signals = []
    if not re.search(r"[\w$?？]", body) and not (VOICE.search(sample) or re.search(r"[?？]", sample)):
        signals.append("outline")
    elif re.search(r"(?m)^ *>", body) and not re.search(r"[\w$?？]", re.sub(r"(?m)^ *>.*$", "", body)):
        signals.append("quotation")
    if len(re.findall(r"\w", prose)) >= 200 and len(re.findall(r"(?m)^#{1,6}\s+", sample)) >= 2:
        signals.append("developed")
    if card:
        signals.append("quick_card")
    if VOICE.search(prose):
        signals.append("personal_question_or_view")
    if len(REASONING.findall(narration)) >= 2:
        signals.append("reasoning")
    if len(re.findall(r"[\w\u3400-\u9fff]", narration)) < 45:
        signals.append("brief")
    if "personal_question_or_view" in signals:
        suggestion = "consider"
    elif card or "outline" in signals or "quotation" in signals:
        suggestion = "hold"
    elif "reasoning" in signals or "developed" in signals:
        suggestion = "consider"
    else:
        suggestion = "review"
    return {"suggestion": suggestion, "signals": signals}


def normalized(path):
    return os.path.normcase(str(path.resolve())).replace("\\", "/")


def profile_key(root):
    short = sha256(normalized(root).encode("utf-8")).hexdigest()[:12]
    name = re.sub(r"[^a-zA-Z0-9_-]+", "-", root.name).strip("-").lower()[:40] or "notes"
    return f"{name}-{short}"


def linked(path):
    meta = path.lstat()
    return stat.S_ISLNK(meta.st_mode) or bool(getattr(meta, "st_file_attributes", 0) & 0x400)


def profile_for(root, state):
    best = None
    folder = state / "profiles"
    if not folder.is_dir() or linked(folder):
        return {}
    for path in sorted(folder.glob("*.json")):
        if linked(path) or not path.is_file():
            continue
        if path.stat().st_size > 1024 * 1024:
            raise ValueError("发现过大的 profile，请先检查本地排除规则。")
        data = json.loads(path.read_text(encoding="utf-8-sig"))
        if not data.get("root_dir"):
            continue
        base = Path(data["root_dir"]).resolve()
        if base == root or base in root.parents:
            if best and best[0] == base:
                raise ValueError("命中同根的多份 profile，请先确认要沿用的排除规则。")
            if not best or len(base.parts) > len(best[0].parts):
                best = (base, data)
    return best[1] if best else {}


def inventory(root, profile, include_plan=False, focus=None, *, preview=False):
    if preview and (not include_plan or focus is None):
        raise ValueError("只允许预览单篇笔记。")
    if focus is not None and (not focus.parts or focus.anchor or ".." in focus.parts or ":" in str(focus)):
        raise ValueError("请选择笔记目录内的文件。")
    base = Path(profile.get("root_dir", root)).resolve()
    workflow = profile.get("workflow", {})
    globs = [g.replace("\\", "/").casefold() for g in profile.get("exclude_globs", [])]
    generated = [g.replace("\\", "/").casefold() for g in workflow.get("generated", [])]
    metadata = [g.replace("\\", "/").casefold() for g in workflow.get("metadata", [])]
    sources = [g.replace("\\", "/").casefold() for g in workflow.get("sources", [])]
    today = datetime.now(timezone.utc).date()
    plan = []
    private_tags = [t.casefold() for t in profile.get("transform", {}).get("strip_tags", []) if t]
    groups = defaultdict(list)
    counts = Counter()
    preflight = Counter()
    scanned = 0
    remaining = MAX_READ
    limited = False

    def matches(rel, rules):
        variants = (rel, rel + "/", rel + "/_")
        return any(fnmatchcase(v, pat) or (pat.startswith("**/") and fnmatchcase(v, pat[3:]))
                   for v in variants for pat in rules)

    def excluded(path):
        rel = path.relative_to(base)
        return any(p.startswith(".") or p.casefold() in IGNORE or SENSITIVE.search(p) for p in rel.parts) or matches(rel.as_posix().casefold(), globs)

    if root.name.casefold() in HIDDEN or root.name.startswith(".") or excluded(root) or root in (Path.home().resolve(), Path(root.anchor)):
        raise ValueError("此目录命中隐私或排除规则。")

    def add(kind, **fields):
        counts[kind] += 1
        if len(groups[kind]) < (20 if kind == "workflow" else 8):
            groups[kind].append(fields)

    # Queue small project descriptors before sampling content across folders.
    queue = [root]
    pending = []
    while queue and scanned < MAX_PATHS:
        here = queue.pop()
        try:
            # A scoped recheck only needs the ancestors of this file. Walk
            # each component through the same exclusion and link guards.
            source = (os.scandir(here) if focus is None else
                      nullcontext((here / focus.parts[len(here.relative_to(root).parts)],)))
            with source as entries:
                for entry in entries:
                    scanned += 1
                    if scanned >= MAX_PATHS:
                        limited = True
                        break
                    path = Path(entry.path) if focus is None else entry
                    lower = path.name.casefold()
                    if excluded(path) or linked(path):
                        continue
                    rel = path.relative_to(root).as_posix()
                    if matches(path.relative_to(base).as_posix().casefold(), generated):
                        add("generated_candidate", path=rel, signal="profile")
                        continue
                    is_dir = entry.is_dir(follow_symlinks=False) if focus is None else entry.is_dir()
                    if is_dir:
                        if focus is not None and path == root / focus:
                            continue
                        if lower in OUTPUT:
                            add("generated_candidate", path=rel, signal="folder-name")
                        elif len(path.relative_to(root).parts) < 12:
                            queue.append(path)
                        else:
                            limited = True
                    elif (entry.is_file(follow_symlinks=False) if focus is None else path == root / focus and entry.is_file()):
                        suffix = path.suffix.lower()
                        if suffix == ".pdf":
                            counts["pdf"] += 1
                        elif lower in CONFIG or BUILD.fullmatch(lower):
                            pending.append((0, rel, path))
                        elif suffix in NOTES:
                            pending.append((1, rel, path))
        except OSError:
            limited = True

    for priority, rel, path in sorted(pending):
        try:
            size = path.stat().st_size
            if size > MAX_BYTES or size > remaining or linked(path):
                limited = True
                continue
            if focus is not None and not path.resolve().is_relative_to(root):
                continue
            with path.open("rb") as handle:
                raw = handle.read(min(MAX_BYTES, remaining) + 1)
            if len(raw) > min(MAX_BYTES, remaining):
                limited = True
                continue
            remaining -= len(raw)
            text = raw.decode("utf-8-sig")
        except (OSError, UnicodeError):
            limited = True
            continue
        if PRIVATE_BODY.search(text) or any(tag in text.casefold() for tag in private_tags):
            continue
        if not priority:
            add("workflow", path=rel, signal=CONFIG.get(path.name.casefold(), "build-script"),
                sha256=sha256(raw).hexdigest())
        elif GENERATED.search(text[:1024]):
            add("generated_candidate", path=rel, signal="header")
        else:
            suffix = path.suffix.lower()
            if preview:
                origin = path.relative_to(base).as_posix().casefold()
                if suffix in MARKDOWN and not matches(origin, metadata) and (not sources or matches(origin, sources)):
                    return {"plan": [{"path": rel, "sha256": sha256(raw).hexdigest(), "text": text}]}
                continue
            hints = [] if suffix == ".ipynb" else [k for k, exp in HINTS.items() if re.search(exp, text[:16384], re.M)]
            flags = [key for key, regex in PREFLIGHT.items() if regex.search(text)]
            preflight.update(flags)
            origin = path.relative_to(base).as_posix().casefold()
            if suffix not in MARKDOWN:
                flags.append("non_markdown")
            if matches(origin, metadata) or (sources and not matches(origin, sources)):
                flags.append("unmapped")
            day = note_day(origin, text, today, workflow.get("date_fields", ()))
            if day.get("date_issue") == "missing_date" and "atlas_" in text[:32768]:
                day.update(creation_hint(text, today))
            if "date_issue" in day:
                flags.append(day["date_issue"])
            add("source_candidate", path=rel, format=suffix, syntax=hints, flags=flags, **day)
            plan.append({"path": rel, "sha256": sha256(raw).hexdigest(), "flags": flags,
                         "selection": selection_hint(origin, text), **day})
    plan.sort(key=lambda item: (item.get("note_date", "z"), item["path"]))
    seen = {}
    for item in plan:
        if item["flags"]:
            continue
        original = seen.setdefault(item["sha256"], item)
        if original is item:
            continue
        if item["note_date"] != original["note_date"]:
            if not original["flags"]:
                original["flags"].append("conflicting_dates")
            item["flags"].append("conflicting_dates")
        else:
            item["flags"].append("duplicate")
    ready = [item["note_date"] for item in plan if not item["flags"]]
    issues = Counter(issue for item in plan for issue in item["flags"])
    result = {"profile_key": profile_key(base), "existing_version": profile.get("version"),
              "limited": limited, "counts": dict(counts), "examples": dict(groups),
              "preflight": dict(preflight),
              "selection": dict(Counter(p["selection"]["suggestion"] for p in plan if not p["flags"])),
              "dates": {"ready": len(ready), "held": len(plan) - len(ready), "issues": dict(issues),
                        "first": ready[0] if ready else None, "last": ready[-1] if ready else None,
                        "months": dict(Counter(day[:7] for day in ready))}}
    if include_plan:
        result["plan"] = plan
    return result


def initialize(root, state, profile, result):
    if profile:
        return "existing"
    workflow = result["examples"].get("workflow", [])
    if (result["limited"] or not result["counts"].get("source_candidate")
            or result["counts"].get("generated_candidate")
            or "non_markdown" in result["dates"]["issues"]
            or len(workflow) != result["counts"].get("workflow", 0)
            or any(w["signal"] not in ("readme", "workspace-rules") for w in workflow)):
        return "review"
    # No writes inside the notes folder or through a redirected profile path.
    folder = state / "profiles"
    if (root == state.resolve() or root in state.resolve().parents or state.resolve() in root.parents
            or any(p.exists() and linked(p) for p in (state, folder))):
        raise ValueError("本机配置目录需独立于笔记目录，且不能是链接。")
    record = {
        "version": 3, "root_dir": str(root), "workspace_name": root.name,
        "note_style": "folder-tree",
        "workflow": {"ownership": "authored", "sources": ["*.md", "**/*.md", "*.markdown", "**/*.markdown"],
                     "generated": [], "metadata": [w["path"] for w in workflow],
                     "entrypoints": workflow, "on_unknown": "ask"},
        "exclude_globs": ["**/Private/**", "**/Daily/**", "**/drafts/**", "**/backup/**"],
        "title_source": "h1_then_filename",
        "transform": {"strip_tags": ["#private", "#wip"], "replace_local_embeds": "ask",
                      "keep_local_files_readonly": True},
    }
    folder.mkdir(parents=True, exist_ok=True)
    target = folder / (result["profile_key"] + ".json")
    # Publish a complete JSON file without replacing any concurrently created
    # profile, even if it has unexpected contents or is a link.
    pending = None
    try:
        with tempfile.NamedTemporaryFile(dir=folder, mode="w", encoding="utf-8", delete=False) as f:
            pending = Path(f.name)
            json.dump(record, f, ensure_ascii=False, indent=2)
        if os.name == "nt":
            # Windows rename fails if the destination exists. It also works
            # in restricted profiles where hard links are unavailable.
            pending.rename(target)
        else:
            os.link(pending, target)
    finally:
        if pending is not None:
            pending.unlink(missing_ok=True)
    return "created"


def history_path(root, state, scope):
    if not re.fullmatch(r"[a-z0-9_-]{1,32}\.[a-f0-9]{24}", scope):
        raise ValueError("请使用当前投稿指南返回的 import_scope。")
    parent = state / "imports"
    folder = parent / profile_key(root)
    path = folder / f"history-{scope}.sqlite3"
    if (root == state.resolve() or root in state.resolve().parents or state.resolve() in root.parents
            or any(p.is_symlink() or (p.exists() and linked(p)) for p in (state, parent, folder, path))):
        raise ValueError("进度目录必须独立于笔记目录，且不能是链接。")
    return path


def open_history(path, write=False):
    if write:
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        if not path.exists():
            path.touch(mode=0o600, exist_ok=True)
    mode = "rw" if write else "ro"
    db = sqlite3.connect(path.resolve().as_uri() + "?mode=" + mode, uri=True)
    db.row_factory = sqlite3.Row
    db.execute("PRAGMA trusted_schema=OFF")
    if write:
        db.execute("""CREATE TABLE IF NOT EXISTS imports (
                    request_id TEXT NOT NULL UNIQUE, source TEXT NOT NULL, digest TEXT NOT NULL,
                    day TEXT NOT NULL, parent TEXT, status TEXT NOT NULL, raw_path TEXT,
                    commit_hash TEXT, wiki TEXT)""")
        db.execute("CREATE INDEX IF NOT EXISTS import_source ON imports(source)")
    return db


def progress(item, last):
    if last is None:
        return {"state": "held" if item["flags"] else "new"}
    info = {"request_id": last["request_id"], "note_date": last["day"]}
    if last["status"] == "withdrawn":
        return {**info, "state": "withdrawn", "raw_path": last["raw_path"]}
    if last["status"] == "pending":
        info["state"] = "pending"
        info["source_changed"] = last["digest"] != item["sha256"]
    else:
        info["raw_path"] = last["raw_path"]
        if last["day"] != item.get("note_date"):
            info["state"] = "check_date"
        elif last["digest"] == item["sha256"]:
            info["state"] = "saved"
        else:
            info["state"] = "changed"
    return info


def show_progress(path, plan, relative):
    # Only advise on items that passed this scan's current privacy filters.
    latest = {}
    same = {}
    if path.exists():
        with closing(open_history(path)) as db:
            for row in db.execute("SELECT * FROM imports WHERE status != 'failed' ORDER BY rowid"):
                latest[row["source"]] = row
                if row["status"] in {"saved", "withdrawn"}:
                    same[(row["digest"], row["day"])] = row
    for item in plan:
        source = (relative / item["path"]).as_posix()
        row = latest.get(source)
        other = same.get((item["sha256"], item.get("note_date")))
        item["import"] = progress(item, row or other)
        if row is None and other and other["status"] != "withdrawn":
            item["import"]["state"] = "possible_copy"
    return dict(Counter(item["import"]["state"] for item in plan))


def check_raw(path, who, day):
    prefix = f"raw/{who}/{day[:4]}/{day}-"
    if not (path and path.startswith(prefix) and re.fullmatch(r"[\w-]+\.md", path[len(prefix):])):
        raise ValueError("回执的成员、原稿日期或路径不符，请按请求编号重新查回执。")


def begin_import(db, args, item, source):
    previous = db.execute("""SELECT * FROM imports WHERE source=? AND status != 'failed'
                             ORDER BY rowid DESC LIMIT 1""", (source,)).fetchone()
    if previous is None and not (args.as_new or args.revision_of):
        other = db.execute("""SELECT * FROM imports WHERE digest=? AND day=? AND status IN ('saved','withdrawn')
                              ORDER BY rowid DESC LIMIT 1""", (item["sha256"],item["note_date"])).fetchone()
        if other and other["status"] == "withdrawn":
            return progress(item, other)
        if other:
            return {**progress(item, other), "state":"possible_copy"}
    info = progress(item, previous)
    if info["state"] == "withdrawn" and not args.as_new:
        return info
    if info["state"] in {"saved", "pending"}:
        return info
    if info["state"] == "check_date" and not args.as_new:
        raise ValueError("原日期变化，请先确认这是另一篇新笔记。")
    if info["state"] == "changed" and not (args.revision_of or args.as_new):
        raise ValueError("内容发生变化。请先读上版回执，核实是否修订。")
    request = "note-" + secrets.token_hex(16)
    db.execute("""INSERT INTO imports (request_id,source,digest,day,parent,status)
                  VALUES (?,?,?,?,?,'pending')""",
               (request,source,item["sha256"],item["note_date"],args.revision_of))
    return {"state": "prepared", "request_id": request, "note_date": item["note_date"],
            "revision_of": args.revision_of}


def finish_import(db, args, who):
    request = args.finish or args.failed
    row = db.execute("SELECT * FROM imports WHERE request_id=?", (request,)).fetchone()
    if row is None:
        raise ValueError("当前站点、账号和笔记库没有这次投稿记录。")
    if args.failed:
        if row["status"] != "pending":
            raise ValueError("仅可结束已查明确实失败的待核请求。")
        db.execute("UPDATE imports SET status='failed' WHERE request_id=?", (request,))
        return {"state": "failed", "request_id": request}
    check_raw(args.raw_path, who, row["day"])
    if args.commit_hash and not re.fullmatch(r"[a-f0-9]{7,64}", args.commit_hash):
        raise ValueError("提交号格式无效。")
    if any(not re.fullmatch(r"wiki/[\w-]+\.md", name) for name in args.wiki_path):
        raise ValueError("请仅记录回执中的扁平 Wiki 路径。")
    if row["status"] in {"failed", "withdrawn"} or (row["status"] == "saved" and row["raw_path"] != args.raw_path):
        raise ValueError("与现有回执冲突，请核对请求编号。")
    if row["parent"]:
        base = row["parent"][:-3]
        match = re.fullmatch(r"(.*)--v([1-9][0-9]*)", base)
        expected = (match[1] + "--v" + str(int(match[2])+1)) if match else (base + "--v2")
        if args.raw_path not in (row["parent"], expected + ".md"):
            raise ValueError("修订回执没有衔接已确认的上一版。")
    if row["status"] == "pending":
        db.execute("""UPDATE imports SET status='saved',raw_path=?,commit_hash=?,wiki=?
                      WHERE request_id=?""",
                   (args.raw_path,args.commit_hash,json.dumps(args.wiki_path,ensure_ascii=False),request))
    return {"state":"saved", "request_id":request, "raw_path":args.raw_path}


def update_history(args, root, profile):
    if not args.scope or not profile:
        raise ValueError("需要本机笔记映射和当前投稿指南中的 import_scope。")
    base = Path(profile["root_dir"]).resolve()
    path = history_path(base, args.state_dir, args.scope)
    who = args.scope.split(".")[0]
    if args.begin:
        focus = Path(args.begin)
        if (not focus.parts or focus.anchor or ".." in focus.parts or ":" in args.begin
                or any("\\" in part for part in focus.parts)):
            raise ValueError("请用计划中的相对路径。")
        plan = inventory(root, profile, True, focus)["plan"]
        if len(plan) != 1 or plan[0]["path"] != focus.as_posix():
            raise ValueError("未找到可投稿的源文件，请核对相对路径与排除项。")
        if plan[0]["flags"] or plan[0]["sha256"] != args.sha256:
            raise ValueError("源文件有暂缓项或已经变化，请重新预览。")
        if plan[0]["selection"]["suggestion"] == "hold" and not args.include_card:
            raise ValueError("疑似速记卡片，默认跳过。仅在本人点名选择这篇时使用 --include-card。")
        if args.revision_of:
            check_raw(args.revision_of, who, plan[0]["note_date"])
    elif not path.exists():
        raise ValueError("当前账号没有待核对的请求。")
    with closing(open_history(path, True)) as db, db:
        db.execute("BEGIN IMMEDIATE")
        if args.begin:
            source = (root.relative_to(base) / focus).as_posix()
            return begin_import(db, args, plan[0], source)
        if args.withdrawn or args.restored:
            ids = args.withdrawn or args.restored
            if len(ids) > 100:
                raise ValueError("单次最多核对 100 项。")
            state = "withdrawn" if args.withdrawn else "saved"
            for request in ids:
                row = db.execute("SELECT status,raw_path FROM imports WHERE request_id=?", (request,)).fetchone()
                if row is None or row["status"] == "failed" or (args.restored and not row["raw_path"]):
                    raise ValueError("请提供本机记录对应的确切服务端回执。")
                db.execute("UPDATE imports SET status=? WHERE request_id=?", (state,request))
            return {"state": state, "count": len(set(ids))}
        return finish_import(db, args, who)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--state-dir", type=Path, default=Path.home() / ".colib")
    parser.add_argument("--init", action="store_true", help="Create a missing local profile for a simple Markdown root")
    parser.add_argument("--plan", action="store_true", help="List dated candidates and held items in source date order")
    parser.add_argument("--offset", type=int, default=0, help="Skip this many sorted candidates for --plan")
    parser.add_argument("--limit", type=int, default=100, help="Maximum rows printed for --plan (default 100)")
    parser.add_argument("--scope", help="Nonsecret import_scope returned by the upload guide")
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument("--begin", metavar="PATH", help="Prepare a single previewed file, paired with --sha256")
    actions.add_argument("--finish", metavar="REQUEST", help="Record an actual receipt, paired with --raw-path")
    actions.add_argument("--failed", metavar="REQUEST", help="Retire a definitively failed pending request")
    actions.add_argument("--withdrawn", metavar="REQUEST", action="append", help="Mark a verified withdrawn receipt locally, repeatable")
    actions.add_argument("--restored", metavar="REQUEST", action="append", help="Mark a restored receipt only after server verification")
    parser.add_argument("--include-card", action="store_true", help="The author explicitly selected this particular quick card")
    choice = parser.add_mutually_exclusive_group()
    choice.add_argument("--revision-of", help="Verified latest original for a revision")
    choice.add_argument("--as-new", action="store_true", help="Author confirmed this is an independent original")
    parser.add_argument("--sha256", help="Source digest returned by --plan")
    parser.add_argument("--raw-path", help="Original path returned by commit or a recovered receipt")
    parser.add_argument("--wiki-path", action="append", default=[], help="Saved Wiki path, repeatable")
    parser.add_argument("--commit-hash", help="Commit hash returned by the server")
    args = parser.parse_args()
    if args.offset < 0 or args.limit <= 0:
        parser.error("offset must be nonnegative and limit must be positive")
    if not args.root.is_dir() or linked(args.root):
        raise ValueError("请选择真实笔记根目录。")
    root = args.root.resolve()
    profile = profile_for(root, args.state_dir)
    if args.begin or args.finish or args.failed or args.withdrawn or args.restored:
        if args.init or args.plan or (args.begin and not args.sha256) or (args.finish and not args.raw_path):
            parser.error("Separate import actions from init/plan and give the matching preview or receipt")
        print(json.dumps(update_history(args, root, profile)))
        return
    result = inventory(root, profile, args.plan)
    if args.plan and args.scope:
        base = Path(profile.get("root_dir", root)).resolve()
        history = history_path(base, args.state_dir, args.scope)
        result["progress"] = show_progress(history, result["plan"], root.relative_to(base))
    if args.plan:
        end = args.offset + args.limit
        result["next_offset"] = end if end < len(result["plan"]) else None
        result["plan"] = result["plan"][args.offset:end]
    if args.init:
        result["init"] = initialize(root, args.state_dir, profile, result)
    print(json.dumps(result, ensure_ascii=not sys.stdout.isatty(), indent=2))


if __name__ == "__main__":
    try:
        main()
    except sqlite3.Error:
        sys.exit("无法安全读取投稿进度。保留原记录，先核对本机状态和服务器回执。")
    except (ValueError, AttributeError, TypeError, OSError) as error:
        if type(error) is ValueError:
            sys.exit(str(error))
        sys.exit("无法确认测绘范围或排除规则。请检查本地 profile 与目录权限。")
