# Privacy Audit (`docs/PRIVACY.md`)

- **Tracked Files**: `git ls-files` contains zero `.sqlite`, `.db`, `.onnx`, `approvals.json`, or backup state files.
- **Gitignore**: `/target/`, `/target-semantic/`, `/dist/`, `*.db`, `*.db-wal`, `*.db-shm`, `.brain/` are excluded.
- **Personal Paths**: Zero personal vault notes or credentials appear in source code or release archives. Documentation references to local verification paths (`docs/AUDIT_PHASE7.md`, `docs/BACKUP_POLICY.md`, etc.) are non-secret environment records.
- **Backup Separation**: Ordinary portable backups (`create_full_backup`) exclude `harness_backups/` so harness configs are never accidentally exported in portable backups.
