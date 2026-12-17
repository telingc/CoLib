"""Inspect local notes without running project code or using the network.

By default this is read-only. --init may create one new local profile only.
"""
import argparse
from collections import Counter, defaultdict
from datetime import date, datetime, timezone
from fnmatch import fnmatchcase
from hashlib import sha256
import json
import os
from pathlib import Path
import re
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


def note_day(rel, text, today):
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

# Signals are hints for the local preview. Never resolve an attachment path
# or copy a matched value into the inventory returned to the Agent.
PREFLIGHT = {
    "attachment": re.compile(r"!\[\[|!\[[^\]\r\n]*\]\s*[\[(]|<img\b|\\includegraphics\b", re.I),
    "local-path": re.compile(r"file://|(?<![a-z0-9])(?:[a-z]:[\\/]|/(?:Users|home)/|~/)", re.I),
    "unfinished": re.compile(r"(?im)^[ \t]*(?:[#>*-]+[ \t]*)?(?:TODO\b|TBD\b|待续|待补(?:证|全|充)?|未完|仅题号)"),
}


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


def inventory(root, profile, include_plan=False):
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
            with os.scandir(here) as entries:
                for entry in entries:
                    scanned += 1
                    if scanned >= MAX_PATHS:
                        limited = True
                        break
                    path = Path(entry.path)
                    lower = path.name.casefold()
                    if excluded(path) or linked(path):
                        continue
                    rel = path.relative_to(root).as_posix()
                    if matches(path.relative_to(base).as_posix().casefold(), generated):
                        add("generated_candidate", path=rel, signal="profile")
                        continue
                    if entry.is_dir(follow_symlinks=False):
                        if lower in OUTPUT:
                            add("generated_candidate", path=rel, signal="folder-name")
                        elif len(path.relative_to(root).parts) < 12:
                            queue.append(path)
                        else:
                            limited = True
                    elif entry.is_file(follow_symlinks=False):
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
            hints = [] if suffix == ".ipynb" else [k for k, exp in HINTS.items() if re.search(exp, text[:16384], re.M)]
            flags = [key for key, regex in PREFLIGHT.items() if regex.search(text)]
            preflight.update(flags)
            origin = path.relative_to(base).as_posix().casefold()
            if suffix not in MARKDOWN:
                flags.append("non_markdown")
            if matches(origin, metadata) or (sources and not matches(origin, sources)):
                flags.append("unmapped")
            day = note_day(origin, text, today)
            if "date_issue" in day:
                flags.append(day["date_issue"])
            add("source_candidate", path=rel, format=suffix, syntax=hints, flags=flags, **day)
            plan.append({"path": rel, "sha256": sha256(raw).hexdigest(), "flags": flags, **day})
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--state-dir", type=Path, default=Path.home() / ".colib")
    parser.add_argument("--init", action="store_true", help="Create a missing local profile for a simple Markdown root")
    parser.add_argument("--plan", action="store_true", help="List dated candidates and held items in source date order")
    parser.add_argument("--offset", type=int, default=0, help="Skip this many sorted candidates for --plan")
    parser.add_argument("--limit", type=int, default=100, help="Maximum rows printed for --plan (default 100)")
    args = parser.parse_args()
    if args.offset < 0 or args.limit <= 0:
        parser.error("offset must be nonnegative and limit must be positive")
    if not args.root.is_dir() or linked(args.root):
        raise ValueError("请选择真实笔记根目录。")
    root = args.root.resolve()
    profile = profile_for(root, args.state_dir)
    result = inventory(root, profile, args.plan)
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
    except (ValueError, AttributeError, TypeError, OSError) as error:
        if type(error) is ValueError:
            sys.exit(str(error))
        sys.exit("无法确认测绘范围或排除规则。请检查本地 profile 与目录权限。")
