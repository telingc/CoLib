"""Read-only size report and cold backups of a standard CoLib data directory.

Stop writers before backup. The backup is private, unencrypted, and includes
the local Git history. Verify trusted snapshots only. No existing target is
overwritten and no data is deleted.
"""
import argparse
from collections import Counter
from contextlib import closing
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import sys

DB = "state.db"
SKIP = {"tmp", DB, DB + "-wal", DB + "-shm", DB + "-journal"}
FORMAT = "colib-data-v1"


def check_entry(file):
    info = file.lstat()
    if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
        raise ValueError("数据中有链接，请先核实实际存储位置并单独备份。")
    if not (stat.S_ISREG(info.st_mode) or stat.S_ISDIR(info.st_mode)):
        raise ValueError("存在特殊文件，需单独处理。")
    return info


def walk(root, omit=None):
    for path in sorted(root.iterdir(), key=lambda item: item.name):
        if omit and path.name in omit:
            continue
        info = check_entry(path)
        yield path, info
        if stat.S_ISDIR(info.st_mode):
            yield from walk(path)


def standard(data):
    for path in (data, data / DB, data / "vault"):
        check_entry(path)
    if not (data / DB).is_file() or not (data / "vault").is_dir():
        raise ValueError("请指定包含 state.db 和 vault 的标准数据目录。")


def size(data):
    standard(data)
    totals = Counter()
    for path, info in walk(data):
        if not stat.S_ISREG(info.st_mode):
            continue
        name = path.relative_to(data).as_posix()
        group = next((label for prefix,label in (
            ("vault/.git/", "git_history"), ("vault/raw/", "originals"),
            ("vault/bounties/", "bounties"), ("vault/wiki/", "wiki"),
            ("library/pdfs/", "pdf_originals"), ("tmp/pdf-cache/", "pdf_cache"),
            ("tmp/", "temporary"), ("state.db", "database"),
            ("client-release/", "clients"), ("mac-release/", "clients"),
        ) if name.startswith(prefix)), "other")
        totals[group] += info.st_size
    return {"bytes": dict(totals), "total_bytes": sum(totals.values())}


def destination(source, target):
    if not target:
        raise ValueError("请指定新的目标目录。")
    base = target.parent.resolve(strict=True)
    output = base / target.name
    if (not target.name or target.name in (".", "..") or source == output
            or source in output.parents or output.exists() or output.is_symlink()):
        raise ValueError("目标必须在源目录之外，且不能已经存在。")
    return output


def inventory(data):
    return {p.relative_to(data):(s.st_mode,s.st_size,s.st_mtime_ns)
            for p,s in walk(data,SKIP)}


def copy_tree(source, target, entries):
    for relative in entries:
        path = source / relative
        info = check_entry(path)
        if stat.S_ISDIR(info.st_mode):
            (target / relative).mkdir(mode=0o700)
        else:
            shutil.copy2(path,target / relative,follow_symlinks=False)


def digest(data):
    """Hash directory names, relative paths, lengths and file contents."""
    total = hashlib.sha256()
    count = 0
    for path, info in walk(data):
        folder = stat.S_ISDIR(info.st_mode)
        relative = path.relative_to(data).as_posix()
        record = [relative, "dir" if folder else info.st_size]
        total.update((json.dumps(record,ensure_ascii=True)+"\n").encode("ascii"))
        if not folder:
            count += 1
            with path.open("rb") as stream:
                for block in iter(lambda:stream.read(1 << 20),b""):
                    total.update(block)
    return {"files":count, "sha256":total.hexdigest()}


def validate(data):
    standard(data)
    # Only for completed, self-contained snapshots whose WAL has been merged.
    uri = (data / DB).as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as conn:
        if (conn.execute("PRAGMA integrity_check").fetchall() != [("ok",)]
                or conn.execute("PRAGMA foreign_key_check").fetchone()):
            raise ValueError("备份中的数据库未通过一致性检查。")
        for table in ("members","wiki_nodes","member_devices"):
            conn.execute(f"SELECT 1 FROM {table} LIMIT 1")


def backup(source, output):
    standard(source)
    if not (source / "vault/.git").is_dir():
        raise ValueError("未找到完整的资料仓库，请检查独立 Git 目录和自定义路径。")
    output.mkdir(mode=0o700)
    data = output / "data"
    data.mkdir(mode=0o700)
    with closing(sqlite3.connect((source / DB).as_uri() + "?mode=ro", uri=True)) as db:
        before = db.execute("PRAGMA data_version").fetchone()
        files = inventory(source)
        copy_tree(source,data,files)
        with closing(sqlite3.connect(data / DB)) as dest:
            db.backup(dest)
            dest.execute("PRAGMA journal_mode=DELETE")
        if files != inventory(source) or before != db.execute("PRAGMA data_version").fetchone():
            raise ValueError("备份期间发现写入。请停止服务，改用新的目标目录重试。")
    validate(data)
    record = {"format":FORMAT, "utc":datetime.now(timezone.utc).isoformat(), **digest(data)}
    with (output / "manifest.json").open("x",encoding="utf8") as manifest:
        json.dump(record,manifest,indent=2)
    return record


def verified(source):
    manifest = source / "manifest.json"
    if check_entry(manifest).st_size > 4096:
        raise ValueError("清单无效。")
    record = json.loads(manifest.read_text("utf8"))
    data = source / "data"
    standard(data)
    if (not isinstance(record,dict) or record.get("format") != FORMAT or
            any(record.get(k) != v for k,v in digest(data).items())):
        raise ValueError("文件清单或内容校验失败，停止恢复。")
    validate(data)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action",required=True)
    for name in ("size","backup","verify","restore"):
        command = sub.add_parser(name)
        command.add_argument("source", type=Path)
        if name in ("backup","restore"):
            command.add_argument("output",type=Path,help="A new directory outside the source")
    args = parser.parse_args()
    check_entry(args.source)
    source = args.source.resolve(strict=True)
    if args.action == "size":
        return size(source)
    if args.action == "backup":
        return backup(source,destination(source,args.output))
    info = verified(source)
    if args.action == "restore":
        output = destination(source,args.output)
        data = source / "data"
        output.mkdir(mode=0o700)
        copy_tree(data,output,(p.relative_to(data) for p,_ in walk(data)))
        validate(output)
        if digest(output)["sha256"] != info["sha256"]:
            raise ValueError("恢复后校验失败。请保留原备份，勿启用目标目录。")
    return info


if __name__ == "__main__":
    try:
        if os.name != "nt":
            os.umask(0o077)
        print(json.dumps(main(),indent=2))
    except (ValueError, OSError, sqlite3.Error) as error:
        if type(error) is ValueError:
            sys.exit(str(error))
        sys.exit("操作失败，请核对数据目录结构、权限、剩余空间和备份清单。")
