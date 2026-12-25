# MCP Tools & Profiles Reference

> Auto-generated from `crates/brain-cli/src/mcp.rs` by `scripts/gen_docs.py`. Do not edit manually.

Total registered MCP tools: **0**.

## Profiles

| Profile | Tool Count | Intended Use |
|---|---|---|
| `core` | 9 | Lean search, recall, context, checkpoint/resume, project, health, remember/update |
| `development` | 22 | Daily coding: core read + tasks, sessions, handovers, learning, feedback |
| `learning` | 8 | Learning candidate submission, feedback, conflicts, review |
| `skills` | 8 | Universal skill discovery, inspection, recommendation, workflows |
| `full` | 0 | All 0 tools (default when `--profile` is omitted) |

Start the server over stdio:

```bash
brain serve --read-only --profile core
brain serve --read-only --profile development
brain serve --read-only --profile full
```

## Tool Catalog

| Tool | Profiles | Parameters | Description |
|---|---|---|---|

## Authorization & Error Handling

- `--read-only` (default in harness adapters) sets `CapabilityScope::Read` and rejects all mutating tools.
- Operational mutations (`brain_session_start`, `brain_checkpoint`, `brain_task_claim`, `brain_task_update`, `brain_handoff`, `brain_handoff_accept`) require `operational-write` and valid server-bound session (`sbt_…`) / handover (`hot_…`) tokens.
- Learning mutations (`brain_learn`, `brain_memory_feedback`, `brain_memory_review`) require `candidate-memory-write` and bind to the server's pinned project directory.
- Direct vault note writes (`brain_remember`, `brain_update`) require `trusted-memory-write` and are not granted to ordinary harness registrations.
- Responses are capped at `32,000` characters (`MAX_MCP_RESPONSE_CHARS`), and retrieved text is sanitized.
