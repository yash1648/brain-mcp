# Contributing to Brain MCP

Thank you for your interest in contributing to Brain MCP!

## Development Setup

Requirements:

- Rust toolchain (`edition = "2024"`, tested with `rustc 1.100.1`) with `rustfmt` and `clippy`
- Python 3 (for `scripts/gen_docs.py` reference validation)
- Optional: `cargo-audit` and `cargo-deny` for dependency/license checks

```bash
git clone <repo-url>
cd brain-mcp
cargo test --workspace
```

## Coding Standards & Checks

Before opening a pull request, run all local gates:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
python3 scripts/gen_docs.py --check
```

If you modify CLI flags (`crates/brain-cli/src/main.rs`) or MCP tools (`crates/brain-cli/src/mcp.rs`), regenerate the reference docs:

```bash
cargo build --bin brain
python3 scripts/gen_docs.py
```

If you add or update dependencies, verify `cargo audit` and `cargo deny check advisories licenses` pass against `deny.toml`.

## Pull Request Guidelines

- Keep diffs focused and preserve existing unrelated comments/docstrings.
- Never commit personal vault paths, usernames, tokens, or local databases.
- Add or update tests for any bug fix or behavior change.
- Update `CHANGELOG.md` under `[Unreleased]` for user-visible changes.

## Release Process

See [docs/RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md) for local release artifact generation, checksums, and provenance verification.
