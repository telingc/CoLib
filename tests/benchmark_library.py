"""Time real local MCP catalogue calls against temporary synthetic books.

Build the release binary first, or set COLIB_TEST_BINARY. No network or PDF
files are needed. These timings include the stdio round trip and JSON decoding.
"""
import json
import os
from pathlib import Path
from statistics import median
from subprocess import DEVNULL, PIPE, Popen, run, TimeoutExpired
from tempfile import TemporaryDirectory
from time import perf_counter_ns

ROOT = Path(__file__).resolve().parents[1]
DEFAULT = ROOT / "target/release" / ("colib.exe" if os.name == "nt" else "colib")
BOOK_COUNT = 500
TARGET = "notes-0497"


def seed(folder):
    for i in range(BOOK_COUNT):
        dest = folder / "vault/library/books" / f"notes-{i:04}"
        dest.mkdir(parents=True)
        title = f"电磁学讲义第{i:04}册"
        (dest / "CATALOG.md").write_text(
            f'---\ntitle: "{title}"\ntype: book_catalog\nuploader: "xavier"\n'
            f'pages: 220\nkind: lecture\nupdated: "2026-12-15"\n---\n\n# {title}\n',
            encoding="utf-8",
        )


def measure(server, name, args):
    times = []
    for index in range(14):
        start = perf_counter_ns()
        request = {
            "jsonrpc": "2.0", "method": "tools/call", "id": index,
            "params": {"name": name, "arguments": args},
        }
        server.stdin.write((json.dumps(request) + "\n").encode())
        server.stdin.flush()
        raw = server.stdout.readline()
        response = json.loads(raw)
        result = response["result"]
        value = result["structuredContent"]
        times.append((perf_counter_ns() - start) / 1_000_000)

        if response["id"] != index or result.get("isError"):
            raise RuntimeError("Unexpected MCP response")
        if name == "dashboard":
            valid = (value["book_slug"], value["page"], value["total_pages"]) == (TARGET, 32, 220)
        elif "queries" in args:
            valid = [b["id"] for b in value["books"]] == [TARGET]
        else:
            valid = len(value["books"]) == BOOK_COUNT
        if not valid:
            raise RuntimeError(f"Unexpected result for {name}({args})")
    return {"median_ms": round(median(times[3:]), 3), "response_bytes": len(raw)}


def benchmark(folder):
    binary = Path(os.environ.get("COLIB_TEST_BINARY", DEFAULT)).resolve(strict=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith("COLIB_")}
    env.update(COLIB_GIT_AUTO_PUSH="false", COLIB_GIT_REMOTE="", RUST_LOG="error")
    seed(folder)
    cli = [binary, "--data-dir", folder]
    for args in (["member", "add", "xavier", "--name", "Xavier"], ["reindex"]):
        run(cli + args, check=True, stdout=DEVNULL, cwd=folder, env=env, timeout=120)
    with Popen(cli + ["mcp-stdio", "--member", "xavier"], stdin=PIPE, stdout=PIPE,
               cwd=folder, env=env) as server:
        try:
            return {
                "volumes": BOOK_COUNT,
                "by_slug": measure(server, "dashboard", {"view": "pdf", "book_slug": TARGET, "page": 32}),
                "listing": measure(server, "locate", {"view": "books"}),
                "filtered": measure(server, "locate", {"view": "books", "queries": [TARGET]}),
            }
        finally:
            server.stdin.close()
            try:
                server.wait(timeout=10)
            except TimeoutExpired:
                server.terminate()


if __name__ == "__main__":
    with TemporaryDirectory() as temp:
        print(json.dumps(benchmark(Path(temp)), indent=2))
