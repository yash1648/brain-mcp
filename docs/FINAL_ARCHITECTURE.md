# Final Architecture (`docs/FINAL_ARCHITECTURE.md`)

- **3-Crate Workspace**: `brain-core` (canonical models, security, chunking, context, skills, workflows), `brain-storage` (SQLite FTS5/v3, `FileLock`, `atomic_write`, `BackupManifest` v2, `OpsStore`, `LearningStore`, `SkillRegistryStore`, `MaintenanceRunner`, optional ONNX `LocalEmbedder`), `brain-cli` (CLI + MCP stdio server with 30 tools & 5 profiles + 6 harness adapters).
- **Storage Separation**:
  - Canonical Markdown: `~/Documents/Brain`
  - Durable Operational State (`0600`/`0700`): `~/.local/state/brain-mcp/vaults/<id>/{ops,checkpoints,learning,skills_state,skill_sync_manifests,maintenance}/`
  - Rebuildable Derived Index: `index.sqlite`
  - Replaceable Artifacts: `~/.local/bin/brain` (`9.7 MB` Core), `~/.local/state/brain-mcp/models/` (`bge-small-en-v1.5` FP32 & `bge-small-en-v1.5-int8`).
