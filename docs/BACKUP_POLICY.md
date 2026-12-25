# Backup Policy (`docs/BACKUP_POLICY.md`)

## State Classification

| Class | Contents | Backed Up by `brain backup` | Permissions |
|---|---|---|---|
| **A. Canonical Knowledge** | `~/Documents/Brain` Markdown & attachments (excl. `.git/`, `.second-brain-mcp/`) | Yes (`files/`) | Standard |
| **B. Irreplaceable Operational State** | `ops/{tasks,sessions,checkpoints_v2,handovers}`, `checkpoints/`, `learning/`, `skill_sync_manifests/`, `harness_backups/` | Yes (`state/`, schema v2) | `0600` |
| **C. Rebuildable Derived Indexes** | `index.sqlite*`, FTS5, chunks, graph edges, embedding caches | Excluded (rebuilt on restore) | `0700` dir |
| **D. Replaceable Artifacts** | `~/.local/bin/brain`, ONNX models in `models/` | Excluded | — |
| **E. Sensitive Config Backups** | Harness configuration backups | Protected under `harness_backups/` (`0600`) | `0600` |

## Manifest & Retention
- `manifest.json` (`0600`, `schema_version: 2`) stores BLAKE3 checksums and byte sizes for both `files/` and `state/`.
- Existing backups are never automatically deleted.
- `brain restore --dry-run` previews vault + state changes; `brain restore --confirm` verifies checksums, restores atomically, and rebuilds the derived SQLite index.
