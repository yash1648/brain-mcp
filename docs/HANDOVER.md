# Cross-Harness Handover Engine — `brain-mcp` Phase 4

## Workflow

1. Source harness creates a handover package (`brain handoff create` / `brain_handoff`) capturing `task_id`, `checkpoint_id`, `verified_repo_state`, `decisions`, `blockers`, `next_actions`, `test_status`, and `expected_ownership_generation`.
2. Target harness inspects (`brain handoff inspect`) and atomically accepts (`brain handoff accept` / `brain_handoff_accept`).
3. Acceptance increments `ownership_generation`, transfers `assigned_harness`/`assigned_session`, marks the package `Accepted` (preventing double acceptance), and leaves the old owner's generation fenced out.
