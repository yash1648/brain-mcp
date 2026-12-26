# Benchmark Methodology (`docs/BENCHMARK_METHODOLOGY.md`)

The isolated four-size, per-path, percentile-based Phase 1 measurements and
reproduction commands are in [PHASE1_BASELINE.md](PHASE1_BASELINE.md). The
older measurements below used a different workload.

- **Cold CLI**: 15 invocations of `~/.local/bin/brain --version` via Python `subprocess.run` (`p50=3.75ms`, `p95=6.49ms`).
- **Live-Vault Lexical & Context**: 20 `search` and 10 `context` invocations against `~/Documents/Brain` (40 notes) using an isolated temp `--state-dir` (`search p95=13.06ms`, `context p95=39.40ms`).
- **Large-Scale Synthetic Lexical**: Temporary vaults of 1k, 10k, and 100k generated Markdown notes (`1k: 0.06s`, `10k: 0.57s`, `100k: 7.49s / 13,350 notes/s`, `max_rss=100.3MB`).
- **INT8 Semantic**: `Xenova/bge-small-en-v1.5-int8` on live vault (334 chunks, `58.78s` initial, `0.55s` incremental with `0` re-embedded, `579.23 MB` indexing RSS) vs 64-query eval (`124.93 MB` RSS, `R@5=0.98`, `NoRes=0.94`).
