# ADR-0010: Phase 7 Operational Backup, Content-Bound Skill Approvals, and MCP Profiles

## Status
Accepted (Phase 7)

## Decision
1. Extend `BackupManifest` (`schema_version = 2`) to include irreplaceable operational state (`ops/`, `checkpoints/`, `learning/`, `skill_sync_manifests/`, `harness_backups/`) with `0600` permissions while excluding rebuildable SQLite indexes and model weights.
2. Bind executable skill approvals to a composite BLAKE3 over `SKILL.md` + sorted bundled scripts (`approved_content_hash`).
3. Add bounded 5s lock acquisition in `FileLock::acquire_exclusive` and best-effort parent directory sync in `atomic_write`.
4. Add `McpProfile` (`full`, `core`, `development`, `learning`, `skills`) via `--profile` on `brain serve` (`#[tool_handler(router = self.tool_router)]`).
