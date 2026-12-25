# Persistent Task Registry — `brain-mcp` Phase 4

## Storage & Durability

Operational task records live as atomic JSON files under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/ops/tasks/` (protected by `fs4` exclusive locking and temp-file + `sync_all` + rename), independent of the rebuildable SQLite FTS5 search index and without duplicating `Active-Tasks.md`.

## State Machine

`Pending` -> `Ready` -> `Claimed` -> `InProgress` -> `Completed` (terminal) / `Cancelled` (terminal), with transitions to `Blocked`, `Interrupted`, and `HandoffPending`. Completing a task requires non-empty `completion_evidence`.

## Cooperative Leases & Fencing Tokens

Every `claim_task` and `accept_handover` increments `ownership_generation` (monotonic `u64` fencing token). `update_task` and `save_checkpoint_v2` validate both `expected_generation` and `expected_revision` so stale owners can never overwrite newer state.
