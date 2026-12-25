# ADR-0002: Canonical Markdown with Rebuildable SQLite FTS5 Index

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Users edit `~/Documents/Brain` directly in Obsidian and via external scripts, while AI harnesses need sub-20ms structured search and deterministic context assembly.

## Decision
Markdown files remain the single source of truth. SQLite (WAL mode, FTS5) is a strictly derived, rebuildable index tracking `blake3_hash`, `mtime_ns`, `revision`, and extracted metadata. External edits are detected via BLAKE3 mismatch and reconciled without silent data loss.

## Consequences
- Deleting the SQLite DB is safe; `brain index --rebuild` restores it.
- Legacy notes without frontmatter are indexed without modifying the files on disk.
