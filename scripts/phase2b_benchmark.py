#!/usr/bin/env python3
"""Isolated, reproducible end-to-end benchmarks for the Brain CLI and MCP server."""

import argparse
import hashlib
import json
import os
import platform
import selectors
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SIZES = (100, 1_000, 10_000, 100_000)
INDEXED = "indexedbenchmarkterm"
FALLBACK = "fallbackbenchmarkterm"
MISSING = "absentbenchmarkterm"
RELAXED_RARE = "rarebenchtoken"
RELAXED = "rarebenchtoken indexedbenchmarkterm zzzabsentbenchmarkterm"


def percentile(samples, percentage):
    values = sorted(samples)
    position = (len(values) - 1) * percentage / 100
    lower = int(position)
    fraction = position - lower
    return round(
        values[lower]
        + (values[min(lower + 1, len(values) - 1)] - values[lower]) * fraction,
        3,
    )


def summary(samples):
    return {
        "samples": len(samples),
        "unit": "ms",
        "p50": percentile(samples, 50),
        "p95": percentile(samples, 95),
        "p99": percentile(samples, 99),
    }


def linux_hardware():
    details = {}
    for source, field, output in (
        ("/proc/cpuinfo", "model name", "cpu_model"),
        ("/proc/meminfo", "MemTotal", "memory_total_kib"),
    ):
        try:
            for line in Path(source).read_text().splitlines():
                key, separator, value = line.partition(":")
                if separator and key.strip() == field:
                    details[output] = (
                        int(value.split()[0]) if field == "MemTotal" else value.strip()
                    )
                    break
        except OSError:
            pass
    return details


def run(binary, env, args):
    start = time.perf_counter_ns()
    completed = subprocess.run(
        [str(binary), *args],
        env=env,
        cwd=env["HOME"],
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    elapsed = (time.perf_counter_ns() - start) / 1_000_000
    if completed.returncode:
        raise RuntimeError(
            f"brain {args[-2:]} failed ({completed.returncode}): {completed.stderr[:500]}"
        )
    return elapsed, completed.stdout


def fixture(vault, size):
    """Hash ordered relative paths and exact UTF-8 bytes while writing the fixture."""
    digest = hashlib.sha256()
    (vault / "rare.md").write_bytes(
        f"---\ntitle: Rare Benchmark\n---\n\n# Rare Benchmark\n\n{RELAXED_RARE} {INDEXED} distinctive marker.\n".encode()
    )
    digest.update(b"rare.md\0" + (vault / "rare.md").read_bytes() + b"\0")
    notes = vault / "notes"
    notes.mkdir()
    for i in range(size):
        name = f"notes/note-{i:06}.md"
        content = (
            f"---\ntitle: Synthetic Note {i}\ntags: [bench, topic-{i % 20}]\n---\n\n"
            f"# Synthetic Note {i}\n\n{INDEXED} payload item {i} about SQLite FTS5 indexing.\n"
        ).encode()
        (vault / name).write_bytes(content)
        digest.update(name.encode() + b"\0" + content + b"\0")
    return digest.hexdigest()


class Mcp:
    def __init__(self, binary, env, common):
        self.proc = subprocess.Popen(
            [str(binary), *common, "--read-only", "serve"],
            cwd=env["HOME"],
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            bufsize=0,
        )
        self.selector = selectors.DefaultSelector()
        self.selector.register(self.proc.stdout, selectors.EVENT_READ)
        self.pending = b""
        self.next_id = 0
        self.request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "phase1-benchmark", "version": "1"},
            },
        )
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, message):
        self.proc.stdin.write(
            json.dumps(message, separators=(",", ":")).encode() + b"\n"
        )
        self.proc.stdin.flush()

    def receive(self):
        deadline = time.monotonic() + 120
        while b"\n" not in self.pending:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not self.selector.select(remaining):
                raise TimeoutError("MCP response timed out")
            chunk = os.read(self.proc.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError(
                    f"MCP server closed stdout (exit={self.proc.poll()})"
                )
            self.pending += chunk
        line, self.pending = self.pending.split(b"\n", 1)
        return json.loads(line)

    def request(self, method, params):
        self.next_id += 1
        request_id = self.next_id
        start = time.perf_counter_ns()
        self.send(
            {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
        )
        answer = self.receive()
        elapsed = (time.perf_counter_ns() - start) / 1_000_000
        if (
            answer.get("id") != request_id
            or "error" in answer
            or answer.get("result", {}).get("isError")
        ):
            raise RuntimeError(f"MCP {method} failed: {str(answer)[:500]}")
        return elapsed, answer["result"]

    def search(self, query, **options):
        elapsed, result = self.request(
            "tools/call",
            {
                "name": "brain_search",
                "arguments": {"query": query, **options},
            },
        )
        content = result["content"][0]["text"]
        return elapsed, json.loads(content)

    def close(self):
        self.selector.close()
        self.proc.stdin.close()
        self.proc.terminate()
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
        self.proc.stdout.close()


def check_hits(hits, backend, present):
    if bool(hits) != present or (present and hits[0]["source_backend"] != backend):
        raise RuntimeError(
            f"Expected {backend if present else 'no'} hits, got {str(hits[:1])[:300]}"
        )


def bench_size(binary, size, samples, base, model_dir=None):
    with tempfile.TemporaryDirectory(
        prefix=f"brain-bench-{size}-", dir=base
    ) as directory:
        root = Path(directory)
        vault = root / "vault"
        state = root / "state"
        home = root / "home"
        vault.mkdir()
        state.mkdir()
        home.mkdir()
        env = {
            "HOME": str(home),
            "XDG_CONFIG_HOME": str(root / "config"),
            "XDG_CACHE_HOME": str(root / "cache"),
            "XDG_DATA_HOME": str(root / "data"),
            "XDG_STATE_HOME": str(root / "xdg-state"),
            "TMPDIR": str(root),
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        }
        corpus_hash = fixture(vault, size)
        common = ["--vault", str(vault), "--state-dir", str(state), "--json"]
        index_ms, index_output = run(binary, env, [*common, "index"])
        index_stats = json.loads(index_output)
        if index_stats["indexed"] != size + 1:
            raise RuntimeError(
                f"Index counted {index_stats['indexed']} notes, expected {size + 1}"
            )
        if model_dir:
            model_copy = state / "models" / "bge-small-en-v1.5-int8"
            model_copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(model_dir, model_copy)
            _, verified = run(binary, env, [*common, "models", "verify"])
            _, indexed = run(binary, env, [*common, "embeddings", "index"])

        # Add this only after indexing: FTS cannot see it, but ripgrep can.
        (vault / "fallback.md").write_text(f"# Unindexed\n\n{FALLBACK}\n")
        timings = {
            name: []
            for name in (
                "cli_indexed_fts5",
                "cli_ripgrep_fallback",
                "cli_no_match",
                "cli_relaxed_lexical",
                "cli_cold_version",
                "mcp_indexed_fts5",
                "mcp_ripgrep_fallback",
                "mcp_no_match",
                "mcp_relaxed_lexical",
            )
        }
        if model_dir:
            timings["mcp_semantic"] = []
        queries = (
            ("indexed_fts5", INDEXED, "sqlite_fts5", True),
            ("ripgrep_fallback", FALLBACK, "ripgrep_fallback", True),
            ("no_match", MISSING, None, False),
            ("relaxed_lexical", RELAXED, "sqlite_fts5_relaxed", True),
        )
        semantic = {
            "status": "unavailable",
            "reason": "No verified local model provided for this size; no model download.",
        }
        if model_dir:
            semantic = {
                "status": "measured",
                "model": json.loads(verified),
                "index": json.loads(indexed),
            }
        with_mcp = Mcp(binary, env, common)
        try:
            _, warmup = with_mcp.search(INDEXED)
            check_hits(warmup["hits"], "sqlite_fts5", True)
            for _ in range(samples):
                # Interleave paths to reduce drift from changing system load.
                for label, query, backend, present in queries:
                    ms, output = run(binary, env, [*common, "search", query])
                    check_hits(json.loads(output), backend, present)
                    timings[f"cli_{label}"].append(ms)
                    ms, response = with_mcp.search(query)
                    check_hits(response["hits"], backend, present)
                    timings[f"mcp_{label}"].append(ms)
                ms, version = run(binary, env, ["--version"])
                timings["cli_cold_version"].append(ms)
                if model_dir:
                    ms, response = with_mcp.search(
                        "SQLite FTS5 indexing", mode="semantic"
                    )
                    if not response["semantic_used"] or not response["hits"]:
                        raise RuntimeError(
                            "semantic search did not return indexed notes"
                        )
                    timings["mcp_semantic"].append(ms)
        finally:
            with_mcp.close()
        if model_dir:
            semantic["mcp_semantic"] = summary(timings.pop("mcp_semantic"))
        return {
            "notes": size,
            "corpus_sha256": corpus_hash,
            "binary_version": version.strip(),
            "index": {
                "elapsed_ms": round(index_ms, 3),
                "indexed": index_stats["indexed"],
            },
            "measurements": {name: summary(values) for name, values in timings.items()},
            "semantic_retrieval": semantic,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--brain",
        type=Path,
        help="Brain binary (default: target/release/brain, else target/debug/brain)",
    )
    parser.add_argument(
        "--sizes", type=int, nargs="+", choices=SIZES, default=SIZES[:-1]
    )
    parser.add_argument(
        "--allow-100k",
        action="store_true",
        help="Explicitly permit the 100,000-note fixture",
    )
    parser.add_argument(
        "--samples",
        type=int,
        default=20,
        help="Samples per latency path and size (default: 20)",
    )
    parser.add_argument(
        "--model-dir",
        type=Path,
        help="Existing verified INT8 model directory (copied into isolated state)",
    )
    parser.add_argument(
        "--semantic-sizes",
        type=int,
        nargs="+",
        choices=SIZES,
        default=[100],
        help="Sizes to embed and time with --model-dir (default: 100)",
    )
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    if 100_000 in args.sizes and not args.allow_100k:
        parser.error(
            "100,000 notes require --allow-100k; choose --sizes 100 1000 10000 for smaller runs"
        )
    if args.model_dir and not args.model_dir.is_dir():
        parser.error("--model-dir must point to an existing local model directory")
    if args.model_dir and not set(args.semantic_sizes).issubset(args.sizes):
        parser.error("--semantic-sizes must be included in --sizes")
    binary = (
        args.brain
        or next(
            (
                path
                for path in (ROOT / "target/release/brain", ROOT / "target/debug/brain")
                if path.is_file()
            ),
            ROOT / "target/debug/brain",
        )
    ).resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error(f"build the brain binary first: {binary}")
    base = (
        Path("/tmp/opencode")
        if Path("/tmp/opencode").is_dir()
        else Path(tempfile.gettempdir())
    )
    binary_hash = hashlib.sha256()
    with binary.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            binary_hash.update(block)
    result = {
        "method": "End-to-end wall-clock fresh-process CLI and warmed persistent stdio MCP; perf_counter_ns; linear-interpolated percentiles. OS caches are not cleared.",
        "fixture": "Deterministic Markdown notes (one title, tags, and indexed token each); one unindexed fallback note added after indexing and excluded from corpus hash.",
        "configuration": {
            "binary": str(binary),
            "binary_sha256": binary_hash.hexdigest(),
            "binary_bytes": binary.stat().st_size,
            "features": "not inferable from binary",
            "semantic_model_dir": str(args.model_dir) if args.model_dir else None,
            "python": platform.python_version(),
            "platform": platform.platform(),
            "machine": platform.machine(),
            "processor": platform.processor(),
            "logical_cpus": os.cpu_count(),
            **linux_hardware(),
            "samples_per_path": args.samples,
            "temp_root": str(base),
            "rg_on_path": bool(
                shutil.which("rg", path=os.environ.get("PATH", "/usr/bin:/bin"))
            ),
        },
        "results": [],
    }
    if not result["configuration"]["rg_on_path"]:
        parser.error("ripgrep (rg) must be on PATH for the fallback measurements")
    for size in args.sizes:
        print(f"Benchmarking {size} notes...", file=sys.stderr, flush=True)
        result["results"].append(
            bench_size(
                binary,
                size,
                args.samples,
                base,
                args.model_dir
                if args.model_dir and size in args.semantic_sizes
                else None,
            )
        )
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
