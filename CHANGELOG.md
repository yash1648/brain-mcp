# Changelog

## Unreleased
- Added a versioned 50-question synthetic development dataset, a blank private held-out template, external `evaluate --dataset` input validation, explicit metric denominators, and per-category failures.
- Documented isolated four-size retrieval benchmarks and existing data-safety test gaps without changing retrieval, storage, permissions, or MCP tools.
- Enforced shared project visibility across FTS5, ripgrep fallback, semantic SQL, hybrid fusion, graph traversal, MCP graph neighbors, and context assembly; fixed fallback metadata filtering and semantic pre-limit filtering.
- Stabilized hybrid ranking with deterministic graph-seed selection, chunk/graph tie-breakers, and stable result identifiers; added evaluator authorization traces and `docs/PHASE2A_RETRIEVAL_CORRECTNESS.md`.
- Added adaptive two-tier BM25 lexical retrieval (high-precision AND, relaxed IDF-coverage OR with stopword filtering and identifier/phrase preservation), cross-method answerability agreement in hybrid ranking, verbatim evidence fields in search/recall, and objective-aware context assembly; documented results in `docs/PHASE2B_RETRIEVAL_EFFECTIVENESS.md`.

## 0.1.0-rc.6 (CI Clippy 1.101 Compatibility Fix) — 2026-12-26
- Moved `search::tests` module to end of `crates/brain-storage/src/search.rs` to satisfy `clippy::items_after_test_module` on Rust 1.101.0.

## 0.1.0-rc.5 (First Public Open-Source Release Candidate) — 2026-12-26
- Prepared clean public repository snapshot with initial public commit and GitHub release installer defaults (`yash1648/brain-mcp`).

## 0.1.0-rc.4 (Open-Source Packaging, Onboarding & Docs) — 2026-12-26
- Fixed `brain init` and `brain self-bin` so first-time users can initialize a fresh vault (`Welcome.md` starter note) and install `~/.local/bin/brain` before `~/Documents/Brain` exists.
- Added user-local installer [`scripts/install.sh`](scripts/install.sh) with SHA-256 verification, archive traversal/symlink rejection, unrelated-binary protection, upgrade/rollback, and knowledge-preserving uninstall.
- Added canonical universal skill [`skills/brain-mcp/SKILL.md`](skills/brain-mcp/SKILL.md) with reference docs and 6-harness integration guides ([`docs/harnesses/`](docs/harnesses/)).
- Rewrote [`README.md`](README.md) with original dark/light SVG visual assets ([`docs/assets/`](docs/assets/)), organized [`docs/README.md`](docs/README.md), and added [`scripts/gen_docs.py`](scripts/gen_docs.py) to validate CLI/MCP references against implementation.
- Added `LICENSE-MIT`, `LICENSE-APACHE`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SUPPORT.md`, and GitHub issue/PR templates.
- Sanitized personal paths and machine-specific identifiers from all tracked files.

## 0.1.0-rc.3 (Authorization & Semantic INT8 Defaults) — 2026-12-25
- Hardened mutating MCP tools with pinned project binding, server-bound session tokens (`sbt_…`), single-use handover tokens (`hot_…`), and storage-level capability enforcement.
- Defaulted semantic embeddings to `Xenova/bge-small-en-v1.5-int8` and fixed harness test spawn profile arguments.

## 0.1.0-rc.1+phase9 (Phase 9 — Autonomous Maintenance & Rollout) — 2026-12-25
- Added deterministic `brain-storage::maintenance::MaintenanceRunner` (daily/weekly/monthly cadences, dry-run planning, bounded `history.jsonl`, backup retention planning, monthly temp-dir recovery drills).
- Added `brain maintenance status|plan|run|report|schedule|disable` CLI with opt-in systemd user timers (`Persistent=false`, `WakeSystem=false`).
- Added cross-workspace isolation & startup budget e2e tests (`phase9_maintenance_and_rollout_e2e`) and Phase 9 operational documentation.

## 0.1.0-rc.1 (Phase 8 — Production Optimization, Packaging & RC) — 2026-12-25
- Persisted durable skill approvals (`skills_state/approvals.json`), separated ordinary vs sensitive backups, optimized 100k indexing (`7.49s`), built Core & Semantic release archives + `SHA256SUMS`, and completed 30m soak test (`41,829` calls, `0` unexpected errors).
