# Phase 3A: Data Integrity, Concurrency, and Crash Recovery

Starting commit: `0151531`. All tests run against isolated temporary vaults and state directories; the live vault, harness configurations, operational state, maintenance timers, permissions, and `dist-rc6/` are untouched.

## 1. Storage and Durability Audit

### Authoritative vs. Rebuildable Storage

| Domain | Authoritative Store | Rebuildable / Derived Store | Write Mechanism & Acknowledgment Timing |
|---|---|---|---|
| **Markdown memories** | `<vault_root>/<rel_path>.md` (YAML frontmatter + Markdown body) | `notes`, `note_tags`, `note_links`, `note_aliases`, `notes_fts`, `note_chunks`, `relationships` in `index.sqlite` | `atomic_write` (temp file in same dir → `write_all` → `sync_all` → `persist` rename → dir `sync_all`), followed by SQLite `tx.commit()`. Returns `Ok` only after both succeed. |
| **Tasks & ownership generations** | `<state_dir>/vaults/<vault_key>/ops/tasks/<task_id>.json` | None | `FileLock` (`index.lock`) + `atomic_write`; returns `Ok` after `persist` + dir `sync_all`. |
| **Sessions & checkpoints** | `ops/sessions/<session_id>.json` (stores `binding_token_hash`, never plaintext token); `ops/checkpoints_v2/<checkpoint_id>.json`; legacy `checkpoints/<project_id>__<session_id>.json` | None | `FileLock` + `atomic_write`. `save_checkpoint_v2` writes checkpoint first, then updates `task.latest_checkpoint_id` if `task_id` is set. |
| **Handover packages** | `ops/handovers/<handover_id>.json` (stores `acceptance_token_hash`, `expected_ownership_generation`, `status`) | None | `FileLock` + two-file `atomic_write` coupled with `ops/tasks/<task_id>.json`. |
| **Learning candidates** | `learning/candidates/<candidate_id>.json`, `learning/feedback/<feedback_id>.json`, `learning/audit.jsonl` | None | `FileLock` + `atomic_write` for JSON records; `OpenOptions::append` for `audit.jsonl`. |
| **Learning promotions** | Promoted `.md` note in `<vault_root>/<rel_path>` + `learning/candidates/<id>.json` (`status: Promoted`, `promoted_path`) | `index.sqlite` row for the promoted note | Single `FileLock` held across `remember_unlocked` and candidate JSON `atomic_write`. |
| **Skill approvals** | `skills_state/approvals.json` (mode `0600`) | `skills`, `skills_fts`, `skill_edges` in `index.sqlite` | `FileLock` + `atomic_write`; `skills().discover(...)` reloads `approvals.json` and verifies `approved_content_hash`. |
| **SQLite indexes** | Derived from vault Markdown, `skills_state/approvals.json`, and skill roots | `index.sqlite` (WAL mode, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000ms`) | Rebuilt via `brain index --rebuild` (`sync_index(..., rebuild=true)`). Note: `chunk_embeddings` requires local ONNX re-embedding (`brain index-embeddings`); `skill_usage` is SQLite-only. |
| **Backup manifests** | `<backup_dir>/manifest.json` (mode `0600`) | None | `atomic_write` of all `files/` and `state/` entries first, then `atomic_write` of `manifest.json` with BLAKE3 hashes. |

### Lock Ordering and Transaction Boundaries

- **Single global cross-process advisory lock**: `FileLock::acquire_exclusive` on `<state_dir>/vaults/<vault_key>/index.lock` using `fs4::FileExt::try_lock` with a 5-second timeout (10 ms poll).
- Because all mutating storage paths (`BrainStore`, `OpsStore`, `LearningStore`, `SkillRegistryStore`, `MaintenanceRunner`) serialize on the same `index.lock`, there is no multi-lock deadlock cycle.
- **Process-crash vs. power-loss durability**:
  - **Process crash (`SIGABRT`/`SIGKILL`)**: The OS kernel immediately closes file descriptors and releases `fs4` advisory locks. Because `atomic_write` writes to a `NamedTempFile` in the target directory and replaces via `rename(2)` (`persist`), any process crash before `persist` leaves the previous target file intact; any crash after `persist` leaves the complete new file intact.
  - **Power-loss durability**: `atomic_write` calls `sync_all()` on the temp file before `persist` and `sync_all()` on the parent directory afterward. However, SQLite uses `PRAGMA synchronous = NORMAL` in `WAL` mode, which does not `fsync` the WAL on every transaction commit (commits are durable against process crash, not guaranteed against sudden power loss before WAL checkpoint), and `learning/audit.jsonl` uses buffered `append` without `sync_all()`.

## 2. Interrupted-Write Fault Injection Results

Tests in [phase3a_fault_injection.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/tests/phase3a_fault_injection.rs) spawn real child processes and terminate them with `std::process::abort()` (`SIGABRT`, bypassing Rust `Drop` handlers) via debug-only `maybe_fault` hooks (`#[cfg(debug_assertions)]`, compiled out of release builds):

- **Before temp-file creation (`atomic_write_before_tmp`)**: Target note remains at revision 1; zero orphaned `.tmp*` files.
- **During temp-file write (`atomic_write_during_tmp`)**: Target note remains at revision 1 with zero partial Markdown; orphaned `.tmp*` file is ignored by `recall` and `index`.
- **Before atomic replacement (`atomic_write_before_persist`)**: Target note remains at revision 1; orphaned `.tmp*` file ignored.
- **After Markdown replacement, before SQLite commit (`after_markdown_replace_before_sqlite_commit`)**: Authoritative Markdown on disk has revision 2; `recall` returns revision 2; `update` before re-index safely rejects with `ExternalConflict`; `index(false)` reconciles SQLite; subsequent acknowledged `update` survives process exit.
- **After ops replacement, before acknowledgment (`after_ops_replace_before_ack`)**: `claim_task` persists `ownership_generation = 1`, OS releases `index.lock` on `SIGABRT`, and subsequent `claim_task` by another session is rejected.
- **Multi-record handover (`create_handover_between_records`, `accept_handover_between_records`)**: Crash during `create_handover` leaves task in `Claimed` (not stranded in `HandoffPending`); crash during `accept_handover` after task transfer recovers idempotently on retry without bumping `ownership_generation` a second time.
- **Learning promotion (`promote_between_remember_and_candidate_update`)**: Crash after `remember_unlocked` and before marking candidate `Promoted` recovers idempotently on retry with exactly 1 promoted note in the vault.

## 3. Concurrent-Process Test Results

Tests in [phase3a_concurrency.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/tests/phase3a_concurrency.rs) spawn 4–6 independent OS processes synchronized on a barrier against the same isolated vault and state directory:

- **Concurrent creation of 6 distinct memories**: 6/6 succeed; all 6 notes readable and indexed.
- **Concurrent updates to same revision (6 processes, `expected_revision = 1`)**: Exactly 1/6 succeeds (revision 2); 5/6 fail with `RevisionConflict`; zero silent overwrites.
- **Concurrent updates to 6 distinct memories**: 6/6 succeed (revision 2).
- **Simultaneous task claims (6 processes)**: Exactly 1/6 claims (`ownership_generation = 1`); 5/6 fail; zero double ownership.
- **Concurrent handover acceptance (6 processes)**: Exactly 1/6 accepts (`ownership_generation = 2`, `HandoverStatus::Accepted`); 5/6 fail; zero double acceptance.
- **Stale ownership generations**: `update_task` with stale generation rejected with `RevisionConflict`.
- **Concurrent learning submissions**: 4/4 identical claims deduplicate to 1 active candidate; 4/4 distinct claims preserve all 4; 4 concurrent `promote_candidate` calls produce exactly 1 promoted note.
- **External Markdown edit during update**: Direct on-disk edit triggers `ExternalConflict` on `update` (zero silent overwrite).

## 4. Backup and Disaster Recovery Results

Tests in [phase3a_backup_dr.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/tests/phase3a_backup_dr.rs) and [phase3a_project_scope_e2e.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/tests/phase3a_project_scope_e2e.rs):

- Full backup (`create_full_backup` + `verify_backup`) captures vault Markdown and `ops/`, `checkpoints/`, `learning/`, `skill_sync_manifests/`, `skills_state/`, while excluding `harness-backups/`, `bin-backup/`, and plaintext session/handover tokens.
- Clean-room restore into a fresh vault and state directory preserves Markdown BLAKE3 hashes, task ownership/generation, bound session verification, v1/v2 checkpoints, handover state, learning candidates/audit/feedback, and skill approvals (verified after `skills().discover(...)`), and rebuilds `index.sqlite` cleanly.
- Corrupted backup files fail `verify_backup` and `restore_full_backup` with checksum mismatch errors.
- Interrupted restore (`atomic_write_before_persist` via `SIGABRT`) leaves no partial target files and completes cleanly on retry.

## 5. Project-Scope Saving Defaults

In [mcp.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/mcp.rs) (`brain_remember`) and [main.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/main.rs) (`Command::Remember`):

- When `scope` is omitted and the workspace resolves unambiguously (`ensure_workspace_ready`), new memories default to `Scope::Project` with `project_id` set to the verified workspace project ID (works under `trusted-memory-write` without requiring `administration`).
- Explicit `scope: "global"` still requires `Administration` capability and rejects conflicting `project_id`.
- Invalid `scope` strings and `Scope::Legacy` are rejected.
- Ambiguous workspaces (`/`, `HOME`, ancestors of `HOME`, non-git directories under `HOME`) and cross-project `project_id`/`cwd`/session bindings are rejected.
- In CLI `Administration` mode, explicit `--project` selection is preserved for administrative/evaluation workflows.
- Verified in [phase3a_project_scope_e2e.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/tests/phase3a_project_scope_e2e.rs).

## 6. Confirmed Defects and Minimal Fixes

1. **`LearningStore::promote_candidate` lock gap & crash-recovery failure** ([learning.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/learning.rs), [store.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/store.rs)): Dropped `FileLock` before `store.remember`, allowing concurrent promotions to race, and failed on retry after a crash between `remember` and candidate status update. Fixed by extracting `BrainStore::remember_unlocked`, holding a single `FileLock` across the entire promotion, and adding idempotent candidate-marker detection on retry.
2. **Multi-record handover crash stranding** ([ops.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/ops.rs)): `create_handover` transitioned the task to `HandoffPending` before writing the handover file, and `accept_handover` could not recover if interrupted between writing the task and marking the handover `Accepted`. Fixed by writing the handover before transitioning the task in `create_handover`, and supporting idempotent recovery in `accept_handover`.
3. **CLI `restore` index path bug** ([main.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/main.rs)): `Command::Restore` passed `store.state_paths.base_dir` as `state_dir_override` to `BrainStore::open`, nesting `vaults/<key>/vaults/<key>/index.sqlite` instead of indexing in `<state_dir>/vaults/<key>/index.sqlite`. Fixed to pass `cli.state_dir.as_deref()`.
4. **`brain_remember` / `brain remember` global default** ([mcp.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/mcp.rs), [main.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/main.rs)): Defaulted omitted `scope` to `Scope::Global`. Fixed to default to `Scope::Project` bound to the verified workspace project.

## 7. Remaining Limitations

- **Power-loss durability**: SQLite uses `PRAGMA synchronous = NORMAL` in WAL mode, and `learning/audit.jsonl` appends without `sync_all()`. Sudden OS/power loss may lose the tail of uncheckpointed WAL transactions or `audit.jsonl` lines, though `index.sqlite` remains rebuildable from Markdown.
- **Orphaned temp files on `SIGABRT`/`SIGKILL`**: Interrupted `atomic_write` leaves `.tmp*` files in the target directory (ignored by readers/indexers, not auto-swept).
- **Multi-record operational updates**: `create_handover` and `accept_handover` update two JSON files without a separate write-ahead intent log; `accept_handover` recovers idempotently on retry, while an unretried crash leaves the handover in `Pending` until retried or expired.
- **`cargo-deny`**: Not installed in this environment (`cargo deny check` unavailable).

## 8. Reproducible Validation Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo test --workspace --all-features
BRAIN_BIN="$PWD/target/debug/brain" python3 scripts/gen_docs.py --check
cargo doc --workspace --no-deps
```
