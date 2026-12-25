# Skill Synchronization

`brain skills sync --target <harness> --target-root <dir>` supports dry-run planning by default and requires `--confirm` (`CapabilityScope::Administration`) to apply:

- Only `Native` or `Portable` skills are eligible.
- Files containing secret-like patterns are rejected.
- Existing user-modified files at the destination are flagged as `conflict` and never overwritten.
- Applied syncs write atomically and record a rollback manifest under `<state_dir>/skill_sync_manifests/<sync_id>.json`.
- `brain skills rollback <sync_id> --confirm` removes only files created by that sync manifest.
