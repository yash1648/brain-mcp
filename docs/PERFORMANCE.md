# Performance Benchmarks — `brain-mcp` Phase 5

Measured on **AMD Ryzen 7 4800H (16 CPUs)**, **15 GiB RAM**, **Omarchy / Arch Linux**, **`rustc 1.100.1`**, release builds.

## Phase 5 Continuous Learning (`~/.local/bin/brain`)

- `learn submit` (`p50 / p95`): **5.12 / 7.69 ms** (target `< 50 ms`)
- `learn list` (20 candidates): **7.28 ms**
- `memory duplicates`: **6.52 ms**
- `memory conflicts`: **4.36 ms**
- `memory consolidate --dry-run`: **7.79 ms**

## Phase 4 Operational Continuity

- `checkpoint` write (`p50 / p95`): **24.48 / 31.66 ms** (target `< 50 ms`)
- `handoff create`: **34.84 ms** (target `< 100 ms`)
- `resume`: **32.07 ms** (target `< 200 ms`)

## Live Vault (`~/Documents/Brain`, 40 `.md` notes, read-only)

- Cold CLI startup (`brain --version`): **3.53 ms** (target `< 10 ms`)
- Lexical search (`p50 / p95 / p99`): **2.47 / 3.15 / 3.89 ms** (target `p95 < 20 ms`)
- Warm Context v2 (`--profile debugging`): **29.27 ms** (target `< 100 ms`)
- Single-process RSS: **14.60 MB** (target `< 30 MB`)
- 6 simultaneous `brain serve --read-only` processes (12 concurrent MCP calls): **34.63 ms**, aggregate PSS **20.24 MB**
