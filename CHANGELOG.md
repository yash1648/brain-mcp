# Changelog

## 0.2.0-rc.1 — 2026-12-26
- **Retrieval Correctness & Effectiveness (Phases 1–2B)**: Enforced shared project visibility across FTS5, ripgrep fallback, semantic SQL, hybrid fusion, graph traversal, and context assembly; stabilized hybrid ranking with deterministic graph-seed selection; added adaptive two-tier BM25 lexical retrieval and verbatim evidence fields. On frozen `evaluation/dev-v1.json` (`--real-bge`): hybrid Recall@1 improved from `33/40 (82.5%)` (with 1 project violation) to `34/40 (85.0%)` with `0` project violations.
- **Data Integrity, Concurrency & Crash Recovery (Phase 3A)**: Added process-level `SIGABRT` fault-injection tests, multi-process concurrency tests, clean-room backup/restore tests, idempotent recovery for `LearningStore::promote_candidate` and `OpsStore::accept_handover`, CLI `restore` index-path fix, and project-scoped saving defaults for `brain_remember` / `brain remember`.
- **Automatic Memory Lifecycle (Phase 3B)**: Surfaced active `ops/tasks` in compact startup context (`<= 700` tokens, `<= 2800` chars), hardened `SessionStart` hooks (`BRAIN_HOOK_ACTIVE=1` recursion guard, non-blocking fallback), inferred `harness` from bound sessions on `brain_checkpoint` / `brain_learn`, and deduplicated unchanged `SessionCheckpoint` saves.
- **Memory Trust & Review (Phase 4A)**: Added `conflicts_with` graph edges, `brain_storage::trust` (explicit supersession, cycle/cross-project reference detection, structured `fact_key`/`fact_value` conflicts, conservative freshness policy, repo-relative/commit evidence verification, prioritized `brain_memory_review`), and trust-aware context framing.
- **Evaluation & Release Readiness (Phase 4B)**: Added isolated A/B evaluation framework (`scripts/phase4b_ab_eval.py`, `evaluation/phase4b-ab-v1.json`), frozen manifest, 6-harness preflight verification, and continuity/fencing E2E tests.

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
