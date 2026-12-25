# Disaster Recovery (`docs/DISASTER_RECOVERY.md`)

## Verified Recovery Scenarios (`phase7_security_dr_e2e`)
- Complete loss of canonical Markdown vault (`~/Documents/Brain`), SQLite derived index, task ownership, checkpoints, and learning candidates.
- `create_full_backup` -> `verify_backup` -> `restore_full_backup(..., dry_run=false, confirm=true)` -> `BrainStore::index(true)`:
  - Canonical Markdown notes restored and re-indexed (`indexed == 1`).
  - Task records (`ops/tasks`) and fencing generations restored.
  - Session checkpoints (`checkpoints/`) restored.
  - Learning candidates (`learning/`) restored.

## Operator Recovery Commands
```bash
brain backup --verify <backup_dir>
brain restore --from <backup_dir> --dry-run
brain restore --from <backup_dir> --confirm
brain doctor
brain health
```
