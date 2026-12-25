# Implementation Plan — Phase 0 & Phase 1

## Phase 0 (Discovery & Architecture) — Complete
- Vault, health script, and 6-harness audit (`docs/AUDIT.md`).
- Verified pre-Phase-1 backup (`~/.local/state/brain-mcp/backups/pre-phase1-20261225/`).
- Crate evaluation & ADRs (`docs/adr/0001..0003`).
- Compatibility matrix (`docs/COMPATIBILITY.md`) & Security model (`docs/SECURITY.md`).

## Phase 1 (Core Implementation, Testing & Benchmarking)
1. **Workspace & `brain-core`**:
   - Cargo workspace (`brain-core`, `brain-storage`, `brain-cli`).
   - `MemoryRecord`, `VerificationStatus`, `Confidence`, `MemoryType`, `Scope`.
   - YAML frontmatter parser (`serde_yaml_ng`) preserving unknown fields + Markdown/wikilink/tag extractor (`pulldown-cmark`).
   - Path containment & symlink safety (`security.rs`), Git remote credential redaction, project detector (`project.rs`).
   - Token-budgeted context assembler (`context.rs`) and structured session checkpoints (`checkpoint.rs`).
2. **`brain-storage`**:
   - Versioned SQLite FTS5 schema & migrations (`migrations.rs`).
   - BLAKE3 incremental indexer (`indexer.rs`) with legacy Markdown support and external edit detection.
   - `fs4` cross-process locking + atomic file replacement + optimistic revision conflict detection.
   - Ranked FTS5 search + `rg` fallback (`search.rs`).
   - Backup & verified restore engine (`backup.rs`).
3. **`brain-cli` & MCP Server**:
   - All 15 CLI subcommands (`init`, `doctor`, `status`, `index`, `search`, `recall`, `remember`, `update`, `context`, `checkpoint`, `resume`, `backup`, `restore`, `benchmark`, `serve`).
   - `rmcp` 3.17 stdio MCP server exposing all 9 tools with `--read-only` mode.
   - Harness adapter proposal generator (`adapters/`).
4. **Verification & Benchmarks**:
   - Unit, integration, property-based (`proptest`), concurrency, crash-recovery, and security tests.
   - `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`, `cargo build --release --locked`.
   - Release benchmarks against live vault (read-only) and synthetic 1k / 10k / 100k datasets.
