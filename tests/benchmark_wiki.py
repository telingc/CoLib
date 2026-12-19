"""Reproducible stdio benchmark. Only synthetic data in new temporary folders.

Run python tests/benchmark_wiki.py [--compare path/to/older/colib] [--verify-all].
Numbers include a persistent local MCP round trip and JSON decoding, not a desktop
client, network or the cost of launching a process per request.
"""
import argparse
from contextlib import contextmanager
from hashlib import sha256
import json
import os
import re
from pathlib import Path
from statistics import median
from subprocess import DEVNULL, PIPE, Popen, run, TimeoutExpired
from tempfile import TemporaryDirectory
from threading import Event, Thread
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release" / ("colib.exe" if os.name == "nt" else "colib")


def seed(folder, n):
    directory = folder / "vault/wiki"
    directory.mkdir(parents=True, exist_ok=True)
    for i in range(n):
        slug = f"unit-{i:04d}"
        links = [f"unit-{i + 1:04d}"] if i + 1 < n else []
        if i + 2 < n:
            links.append(f"unit-{(i + 8) % n:04d}")
        if i in (0, 1):
            links.append(f"missing-{i}")
        title = f"边界条件与积分检验 {i:04d}"
        metadata = {
            "tags": ["合成", "边界条件", f"unique{i:04d}", "vector analysis"],
            "links": links, "sources": [], "citations": [], "updated": "2026-12-15",
        }
        rows = [f"{key}: {json.dumps(value, ensure_ascii=False)}" for key, value in metadata.items()]
        body = ("本条用于检验图谱链接、场的边界条件和积分符号。Synthetic study note.\n\n" * 5 +
                f"marker{i:04d}\n\n" + " ".join(f"[[{target}]]" for target in links))
        (directory / (slug + ".md")).write_text(
            "---\n" + "\n".join(rows) + "\n---\n\n# " + title + "\n\n" + body, encoding="utf-8",
        )


@contextmanager
def launch(folder, exe, profile, *, existing=False):
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("COLIB_", "GIT_"))}
    log = "error,colib::core::service=info" + (",colib::timings=debug" if profile else "")
    env.update(COLIB_GIT_AUTO_PUSH="false", COLIB_GIT_REMOTE="", RUST_LOG=log,
               GIT_CONFIG_GLOBAL=str(folder / "gitconfig"), GIT_CONFIG_NOSYSTEM="1",
               GIT_TERMINAL_PROMPT="0", NO_COLOR="1")
    cli = [exe, "--data-dir", folder]

    def command(*args):
        run(cli + list(args), check=True, stdout=DEVNULL, cwd=folder, env=env, timeout=120)

    rebuild_ms = None
    if not existing:
        command("member", "add", "learner", "--name", "Learner")
        command("reindex")
        start = perf_counter_ns()
        command("reindex")
        rebuild_ms = (perf_counter_ns() - start) / 1e6
    start = perf_counter_ns()
    with Popen(cli + ["mcp-stdio", "--member", "learner"], stdin=PIPE, stdout=PIPE, stderr=PIPE,
               cwd=folder, env=env) as process:
        synced = Event()
        phases = []

        def collect():
            for line in process.stderr:
                if b"background wiki graph sync complete" in line:
                    synced.set()
                if b"colib::timings" in line:
                    clean = re.sub(rb"\x1b\[[0-9;]*m", b"", line)
                    phases.append({k.decode(): int(v) for k, v in re.findall(rb"(\w+_us)=(\d+)", clean)})

        reader = Thread(target=collect, daemon=True)
        reader.start()
        def call(name, args):
            payload = {"jsonrpc": "2.0", "method": "tools/call", "id": 1,
                       "params": {"name": name, "arguments": args}}
            start = perf_counter_ns()
            process.stdin.write((json.dumps(payload) + "\n").encode())
            process.stdin.flush()
            raw = process.stdout.readline()
            res = json.loads(raw)["result"]
            ms = (perf_counter_ns() - start) / 1e6
            if res.get("isError") or "structuredContent" not in res:
                raise RuntimeError(res)
            return res["structuredContent"], ms, len(raw)

        try:
            first, _, _ = call("locate", {"queries": ["unique0001"]})
            cold_ms = (perf_counter_ns() - start) / 1e6
            if not first["hits"] or first["hits"][0]["slug"] != "unit-0001" or not synced.wait(30):
                raise RuntimeError("No usable startup result or completed background index")
            yield call, rebuild_ms, cold_ms, phases
        finally:
            process.stdin.close()
            try:
                process.wait(timeout=10)
            except TimeoutExpired:
                process.terminate()
                process.wait(timeout=5)
            reader.join(timeout=5)


def measure(call, name, args, expected, times):
    latency = []
    for i in range(times + 3):
        result, elapsed, size = call(name, args(i))
        if not expected(i, result):
            raise AssertionError(f"Unexpected result for {name} at request {i}")
        if i >= 3:
            latency.append(elapsed)
    return {"median_ms": round(median(latency), 3), "p95_ms": round(sorted(latency)[int(0.95*(len(latency)-1))], 3),
            "calls_per_s": round(1000 * times / sum(latency), 1), "bytes_last": size}


def measure_writes(call):
    # First commit includes the seeded files. Subsequent calls change one Wiki
    # and add one unique raw note, without increasing the graph size.
    slug = "unit-0001"
    def edit(i):
        saved, _, _ = call("read", {"targets": [slug], "pin_to_panel": False})
        page = saved["items"][0]
        body = page["markdown"].split("\n\n编辑编号")[0] + f"\n\n编辑编号 {i}"
        return {"raw": {"title": f"note-{i}", "content": f"synthetic note {i}"},
                "wiki_updates": [{"slug": slug, "markdown_body": body, "base_sha": page["base_sha"],
                                  "tags": page["tags"], "links": page["links"],
                                  "sources": [s["path"] for s in page["sources"]]}]}
    return measure(call, "commit", edit,
                   lambda _, r: r.get("raw_path") and r["wiki_pages"][0]["slug"] == slug, 7)


def benchmark(exe, n, verify, profile=False):
    with TemporaryDirectory(prefix="colib-synthetic-") as temp:
        folder = Path(temp)
        seed(folder, n)
        with launch(folder, exe, profile) as (call, rebuild_ms, cold_ms, phases):
            # Warm FTS and SQLite on both versions before timing requests.
            for _ in range(3):
                call("locate", {"queries": ["unique0001"]})
            snapshot, _, size = call("dashboard", {})
            graph = snapshot["graph"]
            if len(graph["nodes"]) != n + 2 or len(graph["edges"]) != 2*n-1:
                raise RuntimeError(f"Unexpected graph {len(graph['nodes'])} / {len(graph['edges'])}")
            result = {"wiki": n, "nodes": len(graph["nodes"]), "edges": len(graph["edges"]),
                      "reindex_ms": round(rebuild_ms, 1), "dashboard_bytes": size,
                      "startup_to_first_hit_ms": round(cold_ms, 2)}
            number = lambda i: (i * 73 + 19) % n
            def matches(i, response):
                return response["hits"] and response["hits"][0]["slug"] == f"unit-{number(i):04d}"
            count = n if verify else 60
            result["verified_per_operation"] = count
            result["tag"] = measure(call, "locate", lambda i: {"queries": [f"unique{number(i):04d}"]}, matches, count)
            result["body"] = measure(call, "locate", lambda i: {"queries": [f"marker{number(i):04d}"]}, matches, count)
            result["read"] = measure(call, "read",
                                      lambda i: {"targets": [f"unit-{number(i):04d}"], "pin_to_panel": False},
                                      lambda i, r: f"marker{number(i):04d}" in r["items"][0]["markdown"], count)
            if snapshot.get("revision"):
                revision = snapshot["revision"]
                changes, _, _ = call("app_sync", {"since": revision})
                since = {"since": changes["revision"], "inbox_cursor": changes["inbox"]["cursor"]}
                result["unchanged"] = measure(call, "app_sync", lambda _: since,
                    lambda _, r: "patch" not in r and "items" not in r["inbox"], 80)
            if profile:
                result["write"] = measure_writes(call)
        if phases:
            keys = sorted({k for row in phases for k in row})
            result["phase_medians_us"] = {k: median([row[k] for row in phases if k in row][3:]) for k in keys}
        return result


def verify_upgrade(previous, current):
    """Seed a real previous-version database, then open it twice without a CLI reindex."""
    with TemporaryDirectory(prefix="colib-upgrade-") as temp:
        folder = Path(temp)
        vault = folder / "vault"
        seed(folder, 100)
        for i in range(1, 22):
            path = vault / f"wiki/unit-{i:04d}.md"
            original = path.read_text(encoding="utf-8")
            ref = json.dumps([f"《Griffiths》第 4 版 习题 2.{i}"], ensure_ascii=False)
            path.write_text(original.replace("citations: []", "citations: " + ref), encoding="utf-8")

        with launch(folder, previous, False) as (call, *_):
            raw = {"title": "sample", "content": "Original text\n\n" + "A = B.\n" * 30}
            saved, _, _ = call("commit", {"raw": raw, "wiki_updates": [{
                "slug": "preserved", "tags": ["Gauss's law", "电荷", "电通量", "高斯定律"],
                "markdown_body": "# 高斯定律\n\n{{colib:raw-citation}}\n\n[[unit-0001]]",
            }]})
            opened, _, _ = call("commit", {"bounty": {"action": "open", "title": "合成历史记录"}})
            call("commit", {"bounty": {"action": "solve", "bounty_id": opened["bounty_id"],
                                      "resolution": "旧版已解决", "solution_slug": "preserved"}})
        with (vault / "SCHEMA.md").open("a", encoding="utf-8") as schema:
            schema.write("\n## 自定义约定\n仅用于迁移测试。\n")

        def inventory():
            files = [vault / "SCHEMA.md", *vault.glob("wiki/**/*.md"), *vault.glob("raw/**/*.md")]
            return {p.relative_to(vault): sha256(p.read_bytes()).hexdigest() for p in files}

        before = inventory()
        for _ in range(2):
            with launch(folder, current, False, existing=True) as (call, *_):
                meta, _, _ = call("read", {"path": "SCHEMA.md"})
                assert "compatibility_note" in meta and "自定义约定" in meta["items"][0]["markdown"]
                board, _, _ = call("dashboard", {})
                assert board["bounties"][0]["status"] == "solved"
                assert board["bounties"][0]["resolution"] == "旧版已解决"
                for i in range(1, 22):
                    for prefix in ["习题", "Griffiths"]:
                        hits = call("locate", {"queries": [f"{prefix} 2.{i}"]})[0]["hits"]
                        assert [h["slug"] for h in hits] == [f"unit-{i:04d}"]
                        assert hits[0]["matched_citations"]
                for query in ["习题 2.111", "Griffiths 99.999"]:
                    assert not call("locate", {"queries": [query]})[0]["hits"]
                assert call("locate", {"queries": ["Gauss’s law"]})[0]["hits"][0]["slug"] == "preserved"
                reused = call("notes", {"action": "prepare", "request": {"raw": raw,
                                "wiki_updates": [{"slug":"reuse-check","tags":["复用","原稿","推导","轨道"],
                                "markdown_body":"# 复用核对\n\n{{colib:raw-citation}}"}]}})[0]["impact"]
                assert reused["raw_reused"] and reused["raw_path"] == saved["raw_path"]
            assert before == inventory()
        print(json.dumps({"restarts": 2, "unchanged_files": len(before), "known": 42, "absent": 2}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=EXE)
    parser.add_argument("--compare", type=Path)
    parser.add_argument("--upgrade-from", type=Path, help="instead test migration from a v0.4 binary")
    parser.add_argument("--verify-all", action="store_true")
    parser.add_argument("--profile", action="store_true", help="add 10 local commits and opt-in phase logging")
    args = parser.parse_args()
    if args.upgrade_from:
        verify_upgrade(args.upgrade_from.resolve(strict=True), args.binary.resolve(strict=True))
        raise SystemExit(0)
    for binary in [p for p in (args.compare, args.binary) if p]:
        binary = binary.resolve(strict=True)
        info = run([binary, "--version"], capture_output=True, check=True, timeout=10).stdout.decode().strip()
        for size in (100, 500, 1038):
            print(json.dumps({"version": info, **benchmark(binary, size, args.verify_all, args.profile)}), flush=True)
