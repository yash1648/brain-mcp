# Learning & Capability Policy — `brain-mcp` Phase 5

## Capability-Scoped MCP & CLI Access

| Capability | Permitted Operations |
|---|---|
| `read` | Search, recall, context, graph, status, learning/conflict inspection |
| `operational-write` | `read` + checkpoints, task claim/update, handovers |
| `candidate-memory-write` | `operational-write` + `brain_learn`, `brain_memory_feedback` |
| `trusted-memory-write` | `candidate-memory-write` + `brain_remember`, `brain_update`, `learn promote` |
| `administration` | CLI-only: `learn verify/approve/reject`, `memory consolidate --confirm`, `models install`, `harness install` |
