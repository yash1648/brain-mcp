# Architecture Overview

![Brain MCP Architecture](../assets/architecture.svg)

## Workspace Crates

Brain MCP is structured as a three-crate Rust workspace:

1. **`brain-core`** (`crates/brain-core/`): Pure domain models (`MemoryRecord`, `Scope`, `MemoryType`, `VerificationStatus`), YAML frontmatter + Markdown parser/renderer, section-aware chunker, token-budgeted context assembler, security validators (`validate_rel_path`, `contains_secret_pattern`, `sanitize_untrusted_text`, `CapabilityScope`), and skill/workflow parsers.
2. **`brain-storage`** (`crates/brain-storage/`): Persistence and indexing engine — SQLite FTS5 (`bm25()`) + relationship graph (`index.sqlite`), `fs4`-locked atomic operational state (`OpsStore`), evidence-controlled learning store (`LearningStore`), universal skill registry (`SkillRegistryStore`), BLAKE3-manifested backup/restore, deterministic `MaintenanceRunner`, and optional ONNX embeddings (`semantic.rs`).
3. **`brain-cli`** (`crates/brain-cli/`): The `brain` binary — Clap CLI, `rmcp` 3.17 stdio MCP server (`31` tools across `5` profiles), 6 universal harness adapters (`adapters.rs`), `self-bin` installer (`installer.rs`), and reproducible retrieval evaluation (`eval.rs`).

## Storage Separation

- **Canonical Knowledge (`~/Documents/Brain` or `--vault`)**: Plain Markdown notes with YAML frontmatter and `[[wikilinks]]`. Human-owned, Obsidian-optional, never polluted by SQLite WAL/SHM files.
- **Derived & Operational State (`$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/`)**: Keyed by a 16-hex BLAKE3 prefix of the canonical vault path (`0700` permissions on Unix). Contains `index.sqlite` (rebuildable), `ops/` (tasks, sessions, handovers, checkpoints), `learning/` (candidates, feedback), `skills_state/`, `maintenance/`, and `harness-backups/`.
- **Backups (`$XDG_STATE_HOME/brain-mcp/backups/`)**: BLAKE3-manifested snapshots separating ordinary portable backups from sensitive operational state.

## Continuity & Security Architecture

- **Bound Sessions & Fencing**: `brain_session_start` issues a server-bound session token (`sbt_…`, stored only as a BLAKE3 hash). `brain_task_claim` and `brain_handoff_accept` increment a monotonic `ownership_generation` fencing token so stale owners cannot overwrite newer state.
- **Project Pinning**: Mutating MCP tools bind to the server's pinned working directory (`cwd`); caller-supplied project swaps or HOME/root-pinned mutations are rejected.
- **ADRs**: See [docs/adr/](../adr/) (`0001` through `0010`) for full architectural decision records.
