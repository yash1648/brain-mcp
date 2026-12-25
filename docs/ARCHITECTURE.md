# Architecture — `brain-mcp`

## 1. Design Principles

1. **Markdown is canonical**: All durable knowledge, decisions, tasks, and memories live as human-readable Markdown files in the Obsidian vault (`~/Documents/Brain` by default). Existing notes without frontmatter or with custom Obsidian syntax are indexed as-is without forced rewrites.
2. **SQLite is a rebuildable derived index**: All FTS5 search indexes, metadata caches, and hash tables live in an XDG local state directory (`$XDG_STATE_HOME/brain-mcp/` or `~/.local/state/brain-mcp/`), completely outside the tracked vault. Deleting the database never loses knowledge; `brain index --rebuild` reconstructs it from Markdown.
3. **Zero mandatory external dependencies**: Single static-ish Rust binary (`brain`) with bundled SQLite (`rusqlite` `bundled` + `fts5`), zero Python/Node/Docker/daemon/cloud requirements.
4. **Clean stdout / stderr separation**: `stdout` is strictly reserved for JSON-RPC (MCP stdio) or `--json` CLI output. All logs and diagnostics go to `stderr`.

## 2. Workspace Structure

```text
brain-mcp/
├── Cargo.toml                  # Workspace manifest
├── crates/
│   ├── brain-core/             # Domain model, frontmatter/Markdown parser, security, project detection, context assembler, checkpoints
│   ├── brain-storage/          # SQLite FTS5 store, migrations, BLAKE3 incremental indexer, fs4 locking, atomic writes, backup/restore
│   └── brain-cli/              # Binary `brain`: clap CLI + rmcp stdio MCP server + harness adapter proposals
├── adapters/                   # Harness adapter templates & capability specs
├── tests/                      # Workspace integration & security tests
├── benches/                    # Criterion performance benchmarks
└── docs/                       # AUDIT, ARCHITECTURE, COMPATIBILITY, SECURITY, IMPLEMENTATION_PLAN, adr/
```

## 3. Canonical Memory Model (`brain-core`)

`MemoryRecord` supports six types: `Working`, `Semantic`, `Episodic`, `Procedural`, `Project`, `Decision`.
Metadata fields:
- `id` (UUID v7/v4 stable identifier)
- `memory_type`, `scope` (`Global` | `Project` | `Session` | `Legacy`), `project_id`
- `title`, `content`, `tags`
- `provenance` (`User`, `Agent(name)`, `Imported`, `System`)
- `sources` (file paths / URLs / note links)
- `created_at`, `updated_at`, `last_verified_at`
- `verification_status` (`Verified`, `Observed`, `Assumption`, `Unverified`)
- `confidence` (`High`, `Medium`, `Low`)
- `revision` (monotonic `u64` for optimistic concurrency)
- `relationships`, `supersedes`, `archived`
- `extra_frontmatter` (`BTreeMap<String, serde_json::Value>`) — preserves all unknown YAML frontmatter fields verbatim on update.

## 4. Storage & Concurrency (`brain-storage`)

- **WAL + `busy_timeout(5000)` + `fs4` advisory file lock** for cross-process write serialization.
- **Atomic file replacement**: write to temp file in same directory, `sync_all()`, `persist()` / rename.
- **BLAKE3 content hashing**: incremental indexing skips unchanged files; detects external Obsidian edits by comparing on-disk BLAKE3 hash against `last_indexed_hash`.
- **Optimistic revision checking**: `brain_update` / `brain update` requires matching `revision` (or detects external hash drift) and refuses silent overwrite on conflict.
- **Crash recovery**: Markdown is written atomically first; if SQLite update fails mid-transaction, the next `brain index` reconciles the mismatch via BLAKE3 hash comparison.

## 5. Search, Context & Checkpoints

- **Search**: SQLite FTS5 (`bm25()`) with query sanitization (safe quoting of malformed FTS operators), exact phrase support, filters (`project`, `memory_type`, `tag`, `after`/`before`, `verification_status`), wikilink/alias extraction, and `rg` fallback when available.
- **Context Assembly**: Deterministic priority packer within configurable token/char budget (default 2,000 estimated tokens, `chars / 4` clearly labeled as estimated):
  1. Current objective & project identity
  2. Latest valid checkpoint
  3. Active blockers & tasks
  4. Applicable decisions
  5. Verified knowledge
  6. Optional historical context
  Wraps retrieved memory in explicit untrusted-data delimiters separate from system instructions.
- **Checkpoints**: Per-session atomic JSON/Markdown checkpoints keyed by `(project_id, session_id)` with live Git state (`branch`, `commit`, `dirty`). `resume` compares live Git state against checkpoint and reports drift without mutating the repo.

## 6. MCP Server (`brain-cli::mcp`)

Built on `rmcp` 3.17 (`transport-io` `stdio_pipes`, `#[tool_router]`, `#[tool_handler]`).
Exposes 9 tools: `brain_search`, `brain_recall`, `brain_context`, `brain_remember`, `brain_update`, `brain_checkpoint`, `brain_resume`, `brain_project`, `brain_health`.
Supports `--read-only` flag (blocks `brain_remember`, `brain_update`, `brain_checkpoint` with actionable error).
