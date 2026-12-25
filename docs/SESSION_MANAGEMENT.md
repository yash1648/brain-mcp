# Session Management & Checkpoint Engine v2 — `brain-mcp` Phase 4

## Persistent Sessions

Sessions (`ops/sessions/*.json`) track `session_id`, `harness`, `project_id`, `workspace_root`, `is_worktree`, `task_id`, `git_branch`, `git_commit`, `working_tree_fingerprint`, `ownership_generation`, and `state` (`Active`, `Idle`, `Interrupted`, `HandedOff`, `Ended`) without scraping private harness conversation databases.

## Checkpoint Engine v2

`CheckpointV2` (`ops/checkpoints_v2/*.json`) records monotonic `sequence`, `ownership_generation`, `working_tree_fingerprint`, `verified_test_commands` (distinct from `agent_observations`), `remaining_work`, `important_decisions`, and deduplicates identical `content_hash` snapshots.
