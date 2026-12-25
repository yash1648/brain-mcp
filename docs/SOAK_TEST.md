# Bounded 30-Minute Soak Test (`docs/SOAK_TEST.md`)

- **Duration**: **1,800.97 seconds** (30m 1s)
- **Workload**: 6 simultaneous `brain serve` MCP processes + 1 concurrent CLI mutator over an isolated 40-note vault (`index`, `task claim/release`, `checkpoint`, `brain_search`, `brain_context`, `brain_project`, `brain_health`, `brain_tasks`, `brain_skills`, `brain_workflows`), with graceful worker restarts every 100 calls.
- **Measured Results**:
  - Total calls: **41,829** (`40,936` MCP + `893` CLI mutator ops)
  - Graceful worker restarts: **408**
  - Unexpected errors: **0**
  - Expected contention conflicts: **297**
  - Latency: **p50 = 3.33 ms**, **p95 = 38.81 ms**, **p99 = 100.03 ms**
  - Memory (per worker): **RSS 9.33–13.84 MB**, **PSS max 5.86 MB** (zero leak)
  - File descriptors: **max 11** (zero leak)
  - Final SQLite DB size: **0.23 MB**
  - Orphaned processes: **0**
