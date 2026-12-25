# Configuration Safety & Recovery — `brain-mcp`

## Safety Invariants

1. **Syntax Validation**: Existing JSON, TOML, and YAML configs are parsed and validated before and after every edit.
2. **Concurrent Edit Detection**: `plan_harness` records the BLAKE3 hash of the target config and `install_harness` aborts if the on-disk hash changed before write.
3. **Protected Backups**: Original configs are atomically backed up to `$XDG_STATE_HOME/brain-mcp/vaults/<key>/harness-backups/<harness>/config.bak` before any mutation.
4. **Conflict Detection**: If an existing `brain` registration differs from the proposed command/args, `install` aborts rather than silently overwriting; use `brain harness repair <name> --confirm` to reconcile.
5. **System Read-Only Paths**: `system-owned directories` is never modified.

## Recovery

```bash
brain harness uninstall <name> --confirm   # remove only the managed brain entry
brain harness rollback <name> --confirm    # restore exact pre-install backup bytes
brain self-bin rollback --confirm          # restore previous ~/.local/bin/brain
```
