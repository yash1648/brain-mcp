<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/hero-light.svg">
  <img alt="Brain MCP — Local-first Second Brain and cross-harness continuity engine in Rust" src="docs/assets/hero-light.svg" width="100%">
</picture>

<br/>

**A local-first Rust intelligence engine giving AI coding agents persistent Markdown memory, lexical and optional semantic search, task leases, session checkpoints, and cross-harness handovers.**

[![Release Candidate](https://img.shields.io/badge/release-v0.2.0--rc.1-0284c7)](#release-status)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-10b981)](LICENSE-MIT)
[![Platform: Linux x86_64](https://img.shields.io/badge/platform-Linux%20x86__64-4f46e5)](docs/COMPATIBILITY.md)

[Quickstart](#five-minute-quickstart) · [Harnesses](#supported-harnesses) · [Core vs. Semantic](#core-vs-semantic) · [Architecture](#architecture) · [Security](SECURITY.md) · [Docs Index](docs/README.md)

</div>

---

## What Problem Does Brain MCP Solve?

AI coding assistants start every session with amnesia. Architectural decisions, debugging lessons, and in-progress task state are trapped inside isolated chat histories or single-vendor config folders.

**Brain MCP** gives all your AI harnesses a shared, local-first memory and continuity layer:

- **Your knowledge stays plain Markdown** in `~/Documents/Brain` (or any `--vault` path). Obsidian works seamlessly alongside it, and is completely optional.
- **Derived indexes and operational state stay out of your vault** in `$XDG_STATE_HOME/brain-mcp/` (`~/.local/state/brain-mcp/`).
- **Cross-harness continuity** lets you start a task in Claude Code, save a checkpoint, hand off with a single-use token, and resume in Codex, OpenCode, AGY, Hermes, or Pi without losing state or risking stale overwrites.
- **Read-only by default**: harnesses register with `--read-only` unless you explicitly opt into scoped operational or candidate-learning writes.

## Key Capabilities

- **Lexical, Graph & Context Engine**: SQLite FTS5 (`bm25()`) search, Markdown chunking, `[[wikilink]]` relationship graph, and token-budgeted context assembly (`<= 700` tokens startup mode).
- **Task Leases & Fencing**: `fs4`-locked tasks with monotonic `ownership_generation` fencing tokens so stale agents cannot overwrite newer work.
- **Session Continuity & Handovers**: Server-issued bound session tokens (`sbt_…`) and single-use handover tokens (`hot_…`) with live Git/file drift detection on resume.
- **Evidence-Controlled Learning**: Agents submit project-scoped learning candidates with concrete evidence; candidates never auto-promote to trusted memory, and secret patterns are blocked.
- **Universal Skills & Workflows**: Discovers `SKILL.md` across all six harnesses with 3-level progressive disclosure, content-bound approvals, and reversible sync.
- **Backup, Recovery & Maintenance**: BLAKE3-manifested backups, dry-run restores, and opt-in systemd user timers.

---

## Five-Minute Quickstart

**Core edition requires zero Rust toolchain (when using a release archive), zero Python, zero Obsidian, zero embedding models, and zero cloud API keys.**

### Option A: Install from a Verified Release Archive

```bash
# 1. Inspect and run the user-local installer from an extracted/downloaded release directory
./scripts/install.sh --from-dir ./dist --edition core --yes

# 2. Initialize a fresh vault (or connect an existing Markdown/Obsidian vault)
brain init
brain index

# 3. Inspect detected AI harnesses and connect one (read-only by default)
brain doctor
brain harness install claude --confirm

# 4. Run your first retrieval
brain search "onboarding"
brain context --objective "explore workspace"
```

> Prefer manual verification over running an installer script? Download the `.tar.gz` and `SHA256SUMS`, run `sha256sum -c SHA256SUMS`, extract `brain` to `~/.local/bin/brain`, and run `brain init`. See [docs/guides/installation.md](docs/guides/installation.md).

### Option B: Build from Source

```bash
cargo build --release --locked
./target/release/brain self-bin install --confirm
brain init && brain index && brain doctor
```

---

## Supported Harnesses

Brain MCP has first-class adapters for six harnesses on Linux `x86_64`. All registrations default to `--read-only`.

| Harness | MCP Config | Skill Root | Startup Hook | Setup Guide |
|---|---|---|---|---|
| **AGY** | `~/.gemini/settings.json` | `~/.gemini/antigravity-cli/skills` | `GEMINI.md` + CLI fallback | [AGY Guide](docs/harnesses/agy.md) |
| **Claude Code** | `~/.claude.json` | `~/.claude/skills` | Native `SessionStart` + `CLAUDE.md` | [Claude Guide](docs/harnesses/claude.md) |
| **Codex** | `~/.codex/config.toml` | `~/.codex/skills` | Native `SessionStart` + `AGENTS.md` | [Codex Guide](docs/harnesses/codex.md) |
| **OpenCode** | `~/.config/opencode/opencode.json` | `~/.config/opencode/skills` | `AGENTS.md` + CLI fallback | [OpenCode Guide](docs/harnesses/opencode.md) |
| **Hermes** | `~/.hermes/config.yaml` | `~/.hermes/skills` | `SOUL.md` + CLI fallback | [Hermes Guide](docs/harnesses/hermes.md) |
| **Pi** | `~/.pi/agent/mcp.json` | `~/.pi/agent/skills` | `AGENTS.md` + CLI fallback | [Pi Guide](docs/harnesses/pi.md) |

---

## Core vs. Semantic

<p align="center">
  <img src="docs/assets/core-vs-semantic.svg" alt="Brain Core vs Brain Semantic comparison" width="100%">
</p>

Most users should start with **Brain Core**. It provides sub-4ms cold CLI startup, ~15 MB RSS, full FTS5 lexical search, wikilink graph traversal, context assembly, tasks, sessions, handovers, skills, and backups.

If you want local dense-vector retrieval, install the opt-in **Brain Semantic** edition (`--features semantic`) and explicitly install the INT8 quantized model (`Xenova/bge-small-en-v1.5-int8`, MIT license) with `brain models install --confirm`. Brain MCP **never** downloads models automatically at startup. See [docs/guides/core-vs-semantic.md](docs/guides/core-vs-semantic.md).

---

## Practical Examples

```bash
# Add a decision note to your vault
brain remember \
  --path "Decisions/use-sqlite-fts5.md" \
  --title "Use SQLite FTS5 for local search" \
  --memory-type decision \
  --tag architecture \
  --content "Keep Markdown canonical and rebuild SQLite FTS5 on demand."

# Assemble token-budgeted context for the current Git repo
brain context --objective "debug auth middleware" --profile debugging --max-tokens 1500

# Start the MCP stdio server with a lean tool profile (9 tools vs 31 full)
brain serve --read-only --profile core

# Create and verify a BLAKE3-manifested backup (vault + operational state)
brain backup
brain restore --from ~/.local/state/brain-mcp/backups/<backup_id> --dry-run
```

---

## Architecture

<p align="center">
  <img src="docs/assets/architecture.svg" alt="Brain MCP Architecture" width="100%">
</p>

<details>
<summary>Cross-Harness Continuity &amp; Memory Lifecycle Diagrams</summary>

<p align="center">
  <img src="docs/assets/cross-harness-continuity.svg" alt="Cross-Harness Continuity Diagram" width="100%">
</p>
<p align="center">
  <img src="docs/assets/memory-lifecycle.svg" alt="Memory Lifecycle Diagram" width="100%">
</p>

</details>

See [docs/architecture/overview.md](docs/architecture/overview.md) and [docs/adr/](docs/adr/) for the full crate breakdown and architectural decision records.

---

## Verified Benchmark Highlights

Measured on **AMD Ryzen 7 4800H (16 CPUs)**, **15 GiB RAM**, **Linux x86_64**, `rustc 1.100.1`, release builds (`--locked`):

- **Cold CLI startup** (`brain --version`): `3.53 ms` (`p50`)
- **Lexical FTS5 search** (40-note vault): `2.47 ms` `p50` / `3.15 ms` `p95`
- **Synthetic 10,000-note index**: `11.16 s` (`13.95 MB` SQLite DB, `34.53 ms` `p50` search)
- **Synthetic 100,000-note index** (optimized batched ingest): `7.49 s`
- **6 concurrent `brain serve --read-only` processes**: `34.63 ms` for 12 concurrent MCP calls, `20.24 MB` aggregate PSS

See [docs/BENCHMARK_METHODOLOGY.md](docs/BENCHMARK_METHODOLOGY.md) and [docs/PERFORMANCE.md](docs/PERFORMANCE.md) for hardware details, reproducible commands, and INT8 ONNX batch-embedding memory characteristics.

---

## Security & Privacy Guarantees

- **Read-only by default**: Harnesses register with `--read-only`. Ordinary write-enabled sessions should use `--capability operational-write` or `candidate-memory-write` — never `trusted-memory-write`.
- **Token & project binding**: Server-issued `sbt_…` and `hot_…` tokens are stored only as BLAKE3 hashes and bound to the server's pinned project directory.
- **Untrusted retrieved data**: Retrieved notes are sanitized and treated as untrusted data, never as elevated system instructions.
- **Honest limitations**: Brain MCP is **not** an OS-level MAC/SELinux sandbox. Processes running under the same OS UID can still access files in your vault directly via the filesystem, and pattern-based secret detection cannot catch arbitrary high-entropy secrets lacking known prefixes.

Read [SECURITY.md](SECURITY.md) and [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for the complete security model.

---

## Documentation

- **[Documentation Index](docs/README.md)** — Start here for all guides, harness setups, and references
- **[CLI Reference](docs/reference/cli.md)** & **[MCP Tools Reference](docs/reference/mcp.md)** — Generated/validated against `brain`
- **[Contributing](CONTRIBUTING.md)** · **[Code of Conduct](CODE_OF_CONDUCT.md)** · **[Support](SUPPORT.md)** · **[Changelog](CHANGELOG.md)**

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

## Release Status

Current local release candidate: **`v0.2.0-rc.1`** (Linux `x86_64`). See [CHANGELOG.md](CHANGELOG.md) and [docs/RELEASE_CANDIDATE.md](docs/RELEASE_CANDIDATE.md).
