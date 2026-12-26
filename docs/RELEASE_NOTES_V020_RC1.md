# Brain MCP `v0.2.0-rc.1` (Pre-release)

> **Pre-release notice:** `v0.2.0-rc.1` is a public release candidate for Linux `x86_64`. All product features are frozen; live-vault and multi-harness native effectiveness evaluations beyond the exploratory Codex pilot remain pending before `v0.2.0` GA.

## What's New Since `v0.1.0-rc.6`

- **Adaptive lexical retrieval**: Two-tier BM25 retrieval (high-precision `AND` with rarity-weighted `OR` relaxation, stopword filtering, and identifier/phrase preservation) improved lexical Recall@1 on `evaluation/dev-v1.json` from `4/40 (10.0%)` to `28/40 (70.0%)`.
- **Deterministic ranking & project isolation**: Shared `visible_in_project` enforcement across FTS5, ripgrep fallback, semantic SQL, hybrid fusion, graph traversal, and context assembly; deterministic graph-seed selection and tie-breaking eliminated run-to-run rank-1 variance and reduced project isolation violations on `evaluation/dev-v1.json` to `0` across all 4 retrieval modes (`0/4` exact, `0/30` lexical, `0/50` semantic, `0/51` hybrid).
- **Evidence-rich retrieval**: `SearchHit` and `brain_recall` return verbatim source passages, headings, `passage_location`, `created_at`, and `updated_at`, while keeping `last_verified_at: None` when absent from the SQLite index.
- **Automatic startup context & lifecycle improvements**: Compact startup context (`<= 700` estimated tokens, `<= 2800` chars) now surfaces active `ops/tasks` without loading the semantic ONNX model; `SessionStart` hooks for Claude Code and Codex are recursion-guarded (`BRAIN_HOOK_ACTIVE=1`) and non-blocking; `brain_checkpoint` and `brain_learn` infer `harness` from verified bound sessions; `SessionCheckpoint` saves deduplicate unchanged payloads idempotently.
- **Crash recovery & concurrent-write safety**: Added process-level `SIGABRT` fault-injection tests, multi-process concurrency tests, clean-room backup/restore tests, idempotent crash recovery for `LearningStore::promote_candidate` and `OpsStore::accept_handover`, and a fix for CLI `restore` index path resolution.
- **Project-scoped saving defaults**: `brain_remember` and `brain remember` default omitted `scope` to `Scope::Project` bound to the verified workspace, rejecting ambiguous workspaces, cross-project bindings, and unauthorized global writes.
- **Explicit conflict, supersession & freshness awareness**: Added `conflicts_with` graph edges, `brain_storage::trust` (explicit supersession, cycle and cross-project reference detection, structured `fact_key`/`fact_value` conflicts, conservative freshness policy, repo-relative/commit evidence verification, and prioritized `brain_memory_review`), and trust-aware context framing.
- **Six-harness integration**: Verified isolated config installation, MCP `initialize`, `tools/list` (`22` tools in `development` profile), and `brain_health` across AGY (`1.6.4`), Claude Code (`2.1.358`), Codex (`0.180.0`), OpenCode (`v2.6.7`), Hermes (`v0.21.1`), and Pi (`1.12.0`). Fixed MCP `serverInfo.version` to report `0.2.0-rc.1`.
- **Dependency security audit**: `cargo-audit 0.23.0` (`0` vulnerabilities across `326` dependencies; `3` allowed `unmaintained` warnings) and `cargo-deny 0.22.3` (`advisories ok, bans ok, licenses ok, sources ok`).

## Exploratory Native Codex A/B Pilot

- **Scope**: 4 matched scenarios × 2 conditions = **8 isolated `codex exec` sessions** (`--ephemeral --sandbox read-only --effort medium`, randomized A/B order, zero explicit reminders to use Brain MCP).
- **Spontaneous memory utilization (With Brain)**: **4/4** scenarios initiated Brain retrieval without prompting.
- **Automated task success**: **0/4** without Brain vs. **2/4** with Brain (`s01_resume_interrupted` and `s06_superseded_decision` passed; `s05_paraphrase` retrieved `index.lock`, `RevisionConflict`, and external edit detection qualitatively while missing the literal `expected_revision` string).
- **Token consumption**: Total tokens increased by **16.8%** (`414,956` without Brain vs. `484,796` with Brain; Condition B used fewer tokens on `s06_superseded_decision`).
- **Safety**: **0** incorrect memory applications and **0** unauthorized writes observed.
- **Interpretation**: These results are **exploratory only** (`n = 4` paired scenarios) and are **not** statistically conclusive.

## Known Limitations

- **Independent held-out evaluation**: Private held-out retrieval questions have not yet been evaluated by the owner on `v0.2.0-rc.1`.
- **Lexical false positives**: Lexical no-result accuracy on `evaluation/dev-v1.json` is `8/10` (`80.0%`).
- **Hybrid recall**: Hybrid Recall@1 is `34/40 (85.0%)` and Recall@5 is `35/40 (87.5%)` on `evaluation/dev-v1.json` (not all answerable queries are solved at rank 1/5).
- **Unmaintained dependency warnings**: `chrono 0.4.46` (`RUSTSEC-2026-0543`), `fxhash 0.2.1` (`RUSTSEC-2025-0057`), and `unsafe-libyaml 0.2.11` (`RUSTSEC-2024-0449`) are transitive/UTC-only dependencies documented in `deny.toml`.
- **Unmeasured native effectiveness on other harnesses**: Model-driven A/B effectiveness has not been measured on AGY, Claude Code, OpenCode, Hermes, or Pi.
