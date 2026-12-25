# Maintenance & Retention Policy (`docs/MAINTENANCE_POLICY.md`)

## Automatic Safe Operations
- **Daily**: Incremental lexical indexing (`store.index(false)`), expired task lease & interrupted handover reporting (never auto-claiming), pending candidate count, skill source change detection, and full backup creation + verification when due (`backup_max_age_hours: 24`).
- **Weekly**: Daily checks + duplicate & contradiction detection, stale candidate check, and backup retention planning.
- **Monthly**: Weekly checks + offline model manifest verification (`verify_model_dir`), isolated `TempDir` backup recovery drill, and offline dependency policy reminder.

## Operations Requiring Explicit Approval
- Canonical memory deletion, permanent memory promotion, bulk consolidation, skill synchronization, trust changes, dependency upgrades, model downloads, destructive backup pruning (`auto_delete_backups: false` by default), and harness config changes.

## Backup Retention Defaults
- `daily_keep: 7`, `weekly_keep: 4`, `monthly_keep: 6` (configurable in `<state_dir>/maintenance/policy.json`).
- Never deletes backups automatically unless `auto_delete_backups: true`, and never deletes the only known-good verified backup.
