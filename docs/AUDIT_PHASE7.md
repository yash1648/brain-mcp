# Phase 7 Independent Audit (`docs/AUDIT_PHASE7.md`)

**Target**: `<repo-root>` at commit `6d24ed7` (`main`).

## Summary of Findings

| ID | Severity | Component | Summary | Status |
|---|---|---|---|---|
| FIND-001 | High | `brain-storage::backup` | `create_backup` only backs up `vault_root` and omits irreplaceable operational state (`ops/`, `checkpoints/`, `learning/`, `skill_sync_manifests/`, skill approvals) | Fixing in Phase 7 |
| FIND-002 | High | `brain-core::skills`, `brain-storage::skills` | Skill `content_hash` only hashes `SKILL.md`, not bundled `scripts/`/`bin/` files; modifying a script after `approve_skill` leaves `SkillTrust::Verified` intact | Fixing in Phase 7 |
| FIND-003 | High | `brain-storage::learning` | `submit_candidate` trusts caller-supplied `EvidenceItem.verified_independently` instead of forcing `false` until `verify_candidate` runs | Fixing in Phase 7 |
| FIND-004 | Medium | `brain-storage::lock` | `FileLock::acquire_exclusive` blocks indefinitely without timeout; `atomic_write` omits parent directory `sync_all` after rename | Fixing in Phase 7 |
| FIND-005 | Medium | `brain-core::learning` | `contains_secret_pattern` misses credential-bearing URLs (`://user:pass@`), `Bearer ` tokens, `AIza`/`ya29.` tokens, and `token=`/`aws_secret_access_key=` | Fixing in Phase 7 |
| FIND-006 | Medium | `brain-cli::mcp` | Exposes all 30 tool schemas unconditionally with no profile filter (`core|development|learning|skills|full`) | Fixing in Phase 7 |
| FIND-007 | Low | `brain-storage::indexer` | `upsert_note` runs redundant per-note `DELETE`s even when `rebuild == true` already cleared all tables | Fixing in Phase 7 |

## Detailed Findings

### FIND-001 (High) — Incomplete Operational State Backup
- **Component**: `crates/brain-storage/src/backup.rs`
- **Evidence**: `create_backup(vault_root, dest_dir)` walks only `vault_root`. State under `state_paths.base_dir` (`ops/`, `checkpoints/`, `learning/`, `skill_sync_manifests/`) is omitted.
- **Impact**: Complete Brain state loss would lose all task ownership, sessions, checkpoints, handovers, learning candidates, audit logs, and sync manifests.
- **Remediation**: Add `backup_state` / `create_full_backup` covering `vault_root` + irreplaceable operational state (excluding rebuildable `index.db*`, `*.lock`, `models/`), with versioned manifest (`version: 2`), BLAKE3 checksums, and restrictive `0600` permissions.

### FIND-002 (High) — Skill Approval Not Content-Bound to Bundled Scripts
- **Component**: `crates/brain-core/src/skills.rs`, `crates/brain-storage/src/skills.rs`
- **Evidence**: `parse_skill_markdown` hashes only `raw.as_bytes()` (`SKILL.md`). `discover()` skips any skill whose `SKILL.md` hash matches `existing_hashes`, even if `scripts/*` changed.
- **Impact**: An approved executable skill (`SkillTrust::Verified`) remains trusted if a bundled script is altered after review.
- **Remediation**: Compute composite BLAKE3 over `SKILL.md` + sorted `(rel_path, bytes)` of all `script_refs`, store `approved_content_hash`, and reset `trust = Unverified` whenever `content_hash != approved_content_hash`.

### FIND-003 (High) — Self-Reported `verified_independently` Accepted in `submit_candidate`
- **Component**: `crates/brain-storage/src/learning.rs:146-159`
- **Evidence**: `let has_indep = evidence.iter().any(|e| e.verified_independently);` trusts caller-supplied flag.
- **Impact**: Caller could skip `Captured` -> `PendingVerification` directly via API.
- **Remediation**: Force `e.verified_independently = false` for all caller-supplied items in `submit_candidate` and default `confidence = Confidence::Low`.

### FIND-004 (Medium) — Unbounded Lock Wait & Parent Dir Sync
- **Component**: `crates/brain-storage/src/lock.rs:24,49`
- **Remediation**: Bounded `try_lock` polling with 5s timeout + best-effort parent directory `sync_all()` after `persist`.

### FIND-005 (Medium) — Secret Pattern Gaps
- **Component**: `crates/brain-core/src/learning.rs:300-317`
- **Remediation**: Add detection for `bearer `, `aiza`, `ya29.`, `token=`, `aws_secret_access_key`, and `https://user:pass@` patterns.

### FIND-006 (Medium) — Unfiltered 30-Tool MCP Schema Overhead
- **Component**: `crates/brain-cli/src/mcp.rs`
- **Remediation**: Support `--profile full|core|development|learning|skills` on `brain serve` (default `full`) while preserving all 30 tools by default.

### FIND-007 (Low) — Redundant Per-Note Deletes on Full Rebuild
- **Component**: `crates/brain-storage/src/indexer.rs:139-155`
- **Remediation**: Skip per-note `DELETE` statements inside `upsert_note_inner(..., skip_deletes: bool)` when `rebuild == true`.
