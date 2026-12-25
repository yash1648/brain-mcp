# ADR-0003: Rust Crate Selection

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
We need a minimal-footprint, actively maintained, permissive-licensed Rust stack with no mandatory Python/Node/Docker/system-lib runtime dependencies.

## Decision
- **MCP**: `rmcp = "3.17"` (`server`, `macros`, `transport-io`) + `schemars = "1.2"` — official Rust MCP SDK with `stdio_pipes()` and `#[tool_router]`.
- **SQLite**: `rusqlite = "0.44"` (`bundled`, `fts5`) — embeds SQLite 3 with FTS5 compiled in, zero system library drift.
- **YAML Frontmatter**: `serde_yaml_ng = "0.10"` (replacing deprecated `serde_yml`) with custom delimiter splitter so unknown frontmatter fields are preserved in `BTreeMap<String, serde_json::Value>` and files without frontmatter are handled cleanly.
- **Markdown**: `pulldown-cmark = "0.13"` for CommonMark text/heading/link extraction.
- **Hashing & Locking**: `blake3 = "1.8"`, `fs4 = "1.1"` (pure-Rust `rustix` file locks, no `libc`).
- **CLI & Async**: `clap = "4.6"` (`derive`), `tokio = "1.55"` (`rt-multi-thread`, `macros`, `io-std`, `signal`).
- **Testing & Bench**: `tempfile = "3.27"`, `proptest = "1.12"`, `criterion = "0.8"`.
