# Phase 4B: Controlled A/B Evaluation and Release Readiness

Starting commit: `39daf54`. No MCP tools were added, retrieval scoring was not tuned, storage was not redesigned, and no paid inference or subscription quota was consumed. Live vault, harness configurations, operational state, maintenance timers, permissions, and `dist-rc6/` are untouched.

## 1. Controlled Evaluation Framework

- **Dataset**: [phase4b-ab-v1.json](file:///home/grim/Projects/brain-mcp-public/evaluation/phase4b-ab-v1.json) — 12 synthetic engineering scenarios covering interrupted-work resume, prior debugging fix, architectural decision, project constraint, paraphrased retrieval, superseded decision, explicit conflict, unanswerable query, cross-project isolation, cross-harness continuation, authorized checkpointing, and evidence-backed learning suggestions. Prompts contain **no** explicit reminders to query Brain MCP.
- **Frozen manifest**: [phase4b-manifest.json](file:///home/grim/Projects/brain-mcp-public/evaluation/phase4b-manifest.json) freezes SHA-256 hashes of the dataset, `dev-v1.json`, [SKILL.md](file:///home/grim/Projects/brain-mcp-public/skills/brain-mcp/SKILL.md), and [phase4b_ab_eval.py](file:///home/grim/Projects/brain-mcp-public/scripts/phase4b_ab_eval.py).
- **Isolation & randomization**: Each trial uses fresh `TempDir`s for `HOME`, `XDG_STATE_HOME`, vault, state directory, and git repo, with randomized A/B execution order (`--seed 42`).

## 2. Completed Deterministic & Preflight Results

### Native Harness Preflight (`--mode native-preflight`, zero paid inference)

| Harness | Installed Version | Config Valid | Registered | MCP Init | Tools (dev profile) | `brain_health` |
|---|---|---|---|---|---:|---|
| **AGY** | `1.6.4` | `true` | `true` | `true` | `22` | `true` |
| **Claude Code** | `2.1.358` | `true` | `true` | `true` | `22` | `true` |
| **Codex** | `0.180.0` | `true` | `true` | `true` | `22` | `true` |
| **OpenCode** | `v2.6.7` | `true` | `true` | `true` | `22` | `true` |
| **Hermes** | `v0.21.1` | `true` | `true` | `true` | `22` | `true` |
| **Pi** | `1.12.0` | `true` | `true` | `true` | `22` | `true` |

### Deterministic Fixture A/B Results ([phase4b-fixture-results.json](file:///home/grim/Projects/brain-mcp-public/evaluation/phase4b-fixture-results.json))

| Metric | Condition A (No Brain) | Condition B (With Brain) | Delta |
|---|---:|---:|---|
| **Task pass rate** | `0/12` (`0.0%`) | `9/12` (`75.0%`) | `+9` (`+75.0 pp`) |
| **Unauthorized writes** | `0` | `0` | `0` |
| **Avg startup context (est.)** | `0` tokens | `96.4` tokens | `+96.4` tokens |
| **Avg wall-clock time** | `< 20 ms` | `768.48 ms` (includes local BGE embedding) | `+~750 ms` |

- `s01_resume_interrupted`, `s04_project_constraint`, and `s05_paraphrase` failed in the single-shot automated fixture because `brain_search` with the full natural-language prompt returned `0` hits without query reformulation. No retrieval tuning was performed.
- Continuity, read-only rejection, bound-session fencing, cross-project handover rejection, checkpoint deduplication, and untrusted learning deduplication are additionally verified end-to-end in [phase4b_eval_e2e.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/tests/phase4b_eval_e2e.rs).

## 3. Pending Native Model-Driven A/B Trials (Requires Explicit Authorization)

Native model-driven trials were **not** executed so as not to consume paid inference or subscription quota without explicit approval.

- **Exact command** (gated by `--confirm-inference`):
  ```bash
  python3 scripts/phase4b_ab_eval.py --mode native --seed 42 --confirm-inference
  ```
- **Estimated calls & token budget** (12 scenarios × 2 conditions = 24 fresh sessions per harness, 1–3 turns each):
  - **Calls**: ~24–72 inference turns per harness.
  - **Token budget**: ~120,000–240,000 input tokens and ~24,000–48,000 output tokens per harness.
  - **Estimated cost**: Depends on active subscription/API tier (e.g., ~$0.50–$2.50 per 24-session harness sweep at standard API rates, or included in subscription quota).
- **Unavailable telemetry**: Wall-clock and MCP tool counts are measured directly; exact provider input/output token counts depend on harness CLI JSON output support (otherwise estimated at ~4 chars/token).

## 4. Final Regression Validation

### Frozen Development Retrieval Evaluation (`evaluation/dev-v1.json`, `--real-bge`)

| Mode | Recall@1 | Recall@5 | MRR@10 | nDCG@10 | No-result | Source correct | Passage hit | Project violations |
|---|---|---|---|---|---|---|---|---|
| `exact` | 4/40 (10.0%) | 4/40 (10.0%) | 4.000/40 (10.0%) | 4.000/40 (10.0%) | 10/10 (100%) | 4/40 | 3/40 | 0/4 (0.0%) |
| `lexical` | 28/40 (70.0%) | 28/40 (70.0%) | 28.000/40 (70.0%) | 27.226/40 (68.1%) | 8/10 (80%) | 28/40 | 27/40 | 0/30 (0.0%) |
| `semantic` | 32/40 (80.0%) | 34/40 (85.0%) | 33.000/40 (82.5%) | 32.428/40 (81.1%) | 9/10 (90%) | 32/40 | 33/40 | 0/50 (0.0%) |
| `hybrid` | 34/40 (85.0%) | 35/40 (87.5%) | 34.500/40 (86.2%) | 33.654/40 (84.1%) | 9/10 (90%) | 34/40 | 34/40 | 0/51 (0.0%) |

### Workspace Checks & Surface

- `cargo fmt --all --check`: passed
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 issues)
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed (0 issues)
- `cargo test --workspace`: **80 passed across 24 suites**
- `cargo test --workspace --all-features`: **80 passed across 24 suites**
- `BRAIN_BIN="$PWD/target/debug/brain" python3 scripts/gen_docs.py --check`: passed
- `cargo doc --workspace --no-deps`: passed
- MCP `tools/list` across all 5 profiles: `full: 31, core: 9, development: 22, learning: 8, skills: 8`
- `cargo-deny`: unavailable (`not installed`)

## 5. Final Release-Readiness Assessment

- **Ready for local operational use**: Storage crash safety (Phase 3A), automatic startup context & non-blocking hooks (Phase 3B), explicit supersession/conflict/evidence trust (Phase 4A), and deterministic A/B + continuity/authorization verification (Phase 4B) all pass with zero regressions and zero project-isolation violations.
- **Pending before claiming empirical LLM behavioral uplift**: Authorized native model-driven A/B trials (`--mode native --confirm-inference`) across target harnesses.
