# Continuity, Tasks & Handovers

## Bound Session Workflow

1. Call `brain_session_start` (`harness`, optional `project_id`, `ttl_seconds`) to obtain a server-bound `session_id` and `session_token` (`sbt_...`).
2. Call `brain_tasks` to list open tasks for the pinned project, or `brain_task_claim` (`task_id`, `session_id`, `session_token`, `harness`, `lease_seconds`) to acquire a cooperative lease and monotonic `ownership_generation`.
3. Call `brain_task_update` (`task_id`, `expected_generation`, `expected_revision`, `session_id`, `session_token`, `status`, `summary`) to record progress. Stale generations are rejected.
4. Call `brain_checkpoint` (`session_id`, `session_token`, `harness`, `objective`, `next_actions`, `blockers`, `modified_files`) before compaction or ending work.
5. Call `brain_resume` (`session_id`) in a new turn or after restart to inspect live Git/file drift against the checkpoint.

## Cross-Harness Handover

1. Source harness calls `brain_handoff` (`from_harness`, `to_harness`, `session_id`, `session_token`, `objective`, optional `task_id`, `next_actions`, `blockers`).
2. Target harness starts its own bound session with `brain_session_start`.
3. Target harness calls `brain_handoff_accept` (`handover_id`, `acceptance_token`, `session_id`, `session_token`, `harness`). Handover tokens are single-use.
