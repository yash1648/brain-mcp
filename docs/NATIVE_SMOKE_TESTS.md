# Manual Native Smoke Tests (`docs/NATIVE_SMOKE_TESTS.md`)

To verify live tool invocation in any harness without spending unauthorized model quota during automated runs, run this single prompt in an interactive session:

1. **Read-Only Health & Context Smoke Test**:
   > Call `brain_health`, `brain_project`, and `brain_search` with query `"brain-mcp"`. Return a 3-line summary.

2. **Optional Operational Continuity Smoke Test** (in a temporary directory, when `--capability candidate-memory-write` is enabled):
   > Call `brain_checkpoint` with `objective: "smoke test"` and `brain_learn` with a temporary observation, then verify `brain_resume` returns the checkpoint.
