# ADR-0001: Local State Directory Outside the Vault

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Generated SQLite databases, WAL/SHM files, and checkpoints must not pollute the Obsidian vault (`~/Documents/Brain`) or appear in tracked knowledge directories.

## Decision
Store derived SQLite indexes, lockfiles, checkpoints, and backups under XDG state (`$XDG_STATE_HOME/brain-mcp/`, defaulting to `~/.local/state/brain-mcp/`), keyed by a BLAKE3 hash of the canonical vault path (or explicit `--state-dir` override for tests/isolated runs).

## Consequences
- `~/Documents/Brain` remains clean Markdown + `.obsidian/`.
- Multiple vaults or temporary test fixtures never collide.
- Existing `obsidian-health.sh` and `obsidian-health.py` scripts are unaffected.
