# Brain MCP Documentation

Welcome to the Brain MCP documentation. Brain MCP is a local-first Rust intelligence engine providing persistent Markdown memory, lexical and optional semantic search, task leases, session checkpoints, cross-harness handovers, and universal skills.

## Getting Started

- **[Quickstart](QUICKSTART.md)** — Five-minute setup from zero to first retrieval
- **[Installation & Upgrades](guides/installation.md)** — User-local installer, manual checksum verification, rollback, and uninstall
- **[Core vs. Semantic Editions](guides/core-vs-semantic.md)** — Choosing between Core (recommended) and opt-in Semantic ONNX retrieval

## User Guides

- **[Complete User Guide](guides/user-guide.md)** — Vault setup, memory types, project scoping, search, context budgets, tasks, sessions, checkpoints, handovers, learning, skills, workflows, maintenance, backups, and troubleshooting
- **[Retrieval & Ranking](RETRIEVAL.md)** — FTS5, graph traversal, and hybrid ranking
- **[Embeddings](EMBEDDINGS.md)** — Explicit INT8/FP32 BGE model installation and offline verification
- **[Task Registry](TASK_REGISTRY.md)** · **[Session Management](SESSION_MANAGEMENT.md)** · **[Handover](HANDOVER.md)**
- **[Continuous Learning](CONTINUOUS_LEARNING.md)** · **[Evidence Model](EVIDENCE_MODEL.md)**
- **[Skills Registry](SKILLS_REGISTRY.md)** · **[Maintenance](MAINTENANCE.md)** · **[Backup Policy](BACKUP_POLICY.md)** · **[Disaster Recovery](DISASTER_RECOVERY.md)**

## Harness Integrations

Each guide covers supported versions, automatic/manual registration, config format, skill installation, startup behavior, read-only defaults, verification, and rollback:

- **[AGY](harnesses/agy.md)** (`~/.gemini/settings.json`, `GEMINI.md`)
- **[Claude Code](harnesses/claude.md)** (`~/.claude.json`, native `SessionStart` hook, `CLAUDE.md`)
- **[Codex](harnesses/codex.md)** (`~/.codex/config.toml`, native `SessionStart` hook, `AGENTS.md`)
- **[OpenCode](harnesses/opencode.md)** (`~/.config/opencode/opencode.json`, `AGENTS.md`)
- **[Hermes](harnesses/hermes.md)** (`~/.hermes/config.yaml`, `SOUL.md`)
- **[Pi](harnesses/pi.md)** (`~/.pi/agent/mcp.json`, `AGENTS.md`)

## CLI & MCP Reference

- **[CLI Reference](reference/cli.md)** — All subcommands, flags, defaults, and exit codes (generated from `brain --help`)
- **[MCP Tools & Profiles Reference](reference/mcp.md)** — All 31 MCP tools and 5 profiles (generated from `mcp.rs`)

## Architecture & Engineering

- **[Architecture Overview](architecture/overview.md)** — Crate responsibilities, storage separation, and continuity model
- **[Architecture Decision Records (ADRs)](adr/)** — Design rationale (`0001`–`0010`)
- **[Benchmark Methodology](BENCHMARK_METHODOLOGY.md)** & **[Performance](PERFORMANCE.md)** — Reproducible measurements and hardware details
- **[Phase 1 Evaluation Baseline](PHASE1_BASELINE.md)** — Versioned development fixture, private held-out template, retrieval metrics, isolated benchmarks, and safety coverage
- **[Phase 2A Retrieval Correctness](PHASE2A_RETRIEVAL_CORRECTNESS.md)** — Project-visibility enforcement, deterministic ranking, evaluator validation, and before/after evaluation and benchmarks
- **[Phase 2B Retrieval Effectiveness](PHASE2B_RETRIEVAL_EFFECTIVENESS.md)** — Adaptive lexical retrieval, answerability ablations, evidence-rich responses, objective-aware context, metrics and performance

## Security & Community

- **[Security Policy](../SECURITY.md)** · **[Threat Model](THREAT_MODEL.md)** · **[Privacy](PRIVACY.md)**
- **[Contributing](../CONTRIBUTING.md)** · **[Support](../SUPPORT.md)** · **[Changelog](../CHANGELOG.md)** · **[Release Candidate Notes](RELEASE_CANDIDATE.md)**
