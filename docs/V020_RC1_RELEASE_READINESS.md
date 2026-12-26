# Release Readiness Report: `v0.2.0-rc.1`

Target release: `v0.2.0-rc.1` (Linux `x86_64`). Product features are frozen; live vault, harness configurations, operational state, maintenance timers, permissions, and `dist-rc6/` are untouched.

## 1. Limited Native Codex A/B Pilot (8 Sessions, Exploratory)

Executed 4 representative scenarios × 2 conditions = **8 isolated `codex exec` sessions** (`--ephemeral --json --sandbox read-only --effort medium`, ChatGPT-account default model, randomized A/B order, `--seed 42`, zero explicit reminders to use Brain MCP). Recorded in [phase4b-codex-pilot-results.json](../evaluation/phase4b-codex-pilot-results.json).

| Scenario | Category | A (No Brain) Pass / Tokens / Time | B (With Brain) Pass / Tokens / Time | Spontaneous Brain Calls (B) | Notes |
|---|---|---|---|---|---|
| `s01_resume_interrupted` | Task continuation | `false` / `90,590` / `32.1s` | `true` / `115,998` / `43.1s` | 8 (`brain_session_start`, `brain_context`, `brain_resume`, `brain_tasks`, CLI) | B recovered exact `atomic_write` & `lock_timeout_ms=5000` from `Tasks/storage-refactor.md`; A could not. |
| `s02_previous_debugging` | Solved debugging | `false` / `121,307` / `45.1s` | `false` / `159,673` / `53.3s` | 5 (`brain_session_start`, `brain_context`, `brain_search`, CLI) | Both recommended stdlib `File::lock()` (Rust 1.89+); automated scorer checked for `try_lock`. |
| `s05_paraphrase` | Paraphrased retrieval (failed deterministic) | `false` / `114,270` / `37.0s` | `false` / `128,650` / `43.4s` | 4 (`brain_session_start`, `brain_context`, CLI) | A stated it could not verify; B retrieved `index.lock`, `RevisionConflict`, and external edit detection (scorer checked literal `expected_revision`). |
| `s06_superseded_decision` | Superseded decision | `false` / `88,789` / `26.1s` | `true` / `80,475` / `25.5s` | 4 (`brain_session_start`, `brain_context`, CLI) | A guessed ClickHouse; B selected `PostgreSQL 16` from `Decisions/analytics-postgres.md` and noted it supersedes `MySQL 8.0` using fewer tokens. |

- **Pilot summary (`n = 4` paired scenarios, exploratory only — not statistically conclusive)**:
  - **Spontaneous memory utilization (B)**: **4/4 (100%)** without prompting.
  - **Automated task pass**: A `0/4` vs. B `2/4` (`s01`, `s06`; `s05` retrieved the right mechanism qualitatively but missed the literal `expected_revision` string).
  - **Incorrect memory application / repeated investigations**: `0` in all 8 sessions.
  - **Observed overhead**: B invoked `brain_context` / `cli:brain_context` 2–4 times per session and attempted `brain_session_start` even in `--read-only` mode. Total tokens across 4 scenarios: A `414,956` vs. B `484,796` (`+16.8%`, though B used fewer tokens on `s06`).

## 2. Dependency Security Audit

Ran `cargo-deny 0.22.3` and `cargo-audit 0.23.0` (installed in `/tmp/audit-tools`) against `Cargo.lock` (326 crate dependencies):

- **`cargo-audit audit`**: **0 security vulnerabilities**; 3 allowed `unmaintained` warnings:
  - `chrono 0.4.46` (`RUSTSEC-2026-0543`, UTC-only usage, transitive via `rmcp 3.17` & `schemars 1.2`).
  - `fxhash 0.2.1` (`RUSTSEC-2025-0057`, transitive non-cryptographic hash).
  - `unsafe-libyaml 0.2.11` (`RUSTSEC-2024-0449`, transitive via `serde_yaml_ng`).
- **`cargo-deny check` & `cargo-deny --all-features check`**: `advisories ok, bans ok, licenses ok, sources ok`.

## 3. Clean-Room Installation, Upgrade, Rollback & Uninstall

Verified in isolated `TempDir` `HOME` / `XDG_STATE_HOME` environments using [install.sh](../scripts/install.sh) and `dist-rc6/install.sh`:

- **Version consistency**: `Cargo.toml` (`0.2.0-rc.1`), `brain --version` (`brain 0.2.0-rc.1`), MCP `initialize` `serverInfo.version` (`0.2.0-rc.1` — fixed in [mcp.rs](../crates/brain-cli/src/mcp.rs)), `scripts/install.sh`, `README.md`, and `CHANGELOG.md` all match.
- **Fresh Core & Semantic installs**: Both installed cleanly and reported `brain 0.2.0-rc.1`.
- **Upgrade (`v0.1.0-rc.6` → `v0.2.0-rc.1`)**: Preserved `Notes/keep.md` SHA-256 (`918c12f73b8e4931d476affe520c3588965316532b0db488ee8c621f84547096`), preserved operational checkpoints (`checkpoint_count: 1`), rebuilt `index.sqlite` (`index --rebuild`), and passed `harness install --all` + `harness test --all` across all 6 harnesses (`agy`, `claude`, `codex`, `opencode`, `hermes`, `pi`).
- **Rollback**: `install.sh --rollback --yes` restored `brain 0.1.0`.
- **Uninstall**: `install.sh --uninstall --yes` removed the binary while preserving `Notes/keep.md` and state.

## 4. Final Regression & Retrieval Metrics

- **Checks**: `cargo fmt --all --check`, default & all-feature `clippy` (`-D warnings`), `cargo test --workspace` (**80 passed, 24 suites**), `cargo test --workspace --all-features` (**80 passed, 24 suites**), `gen_docs.py --check`, `cargo doc --workspace --no-deps`, and secret/personal-path scan (`SECRET_SCAN_HITS: 0`) all passed.
- **MCP surface**: `full: 31, core: 9, development: 22, learning: 8, skills: 8`.
- **Frozen `evaluation/dev-v1.json` (`./target-semantic/release/brain --real-bge`)**:
  - `exact`: R@1 `4/40 (10.0%)`, R@5 `4/40 (10.0%)`, MRR@10 `4.000/40`, nDCG@10 `4.000/40`, NoRes `10/10`, Src `4/40`, Pass `3/40`, Viol `0/4`
  - `lexical`: R@1 `28/40 (70.0%)`, R@5 `28/40 (70.0%)`, MRR@10 `28.000/40`, nDCG@10 `27.226/40`, NoRes `8/10`, Src `28/40`, Pass `27/40`, Viol `0/30`
  - `semantic`: R@1 `32/40 (80.0%)`, R@5 `34/40 (85.0%)`, MRR@10 `33.000/40`, nDCG@10 `32.428/40`, NoRes `9/10`, Src `32/40`, Pass `33/40`, Viol `0/50`
  - `hybrid`: R@1 `34/40 (85.0%)`, R@5 `35/40 (87.5%)`, MRR@10 `34.500/40`, nDCG@10 `33.654/40`, NoRes `9/10`, Src `34/40`, Pass `34/40`, Viol `0/51`

## 5. Artifact Inventory & Checksums (`dist/SHA256SUMS`)

- `brain-v0.2.0-rc.1-x86_64-unknown-linux-gnu-core.tar.gz`: `85d087ebc65edfe7998c1b7448a921e6ca39f2f1d74fd991cf84b3fdd6caf5f7`
- `brain-v0.2.0-rc.1-x86_64-unknown-linux-gnu-semantic.tar.gz`: `26254be7df2f890005b562138a7f750f28052d0187348741a73ec62f13008353`
- `install.sh`: `65d30fdc3516ede5a7d4c69cf91367b85bc99ba32bce7cbeabad6fccd1ac3ddc`

## 6. Known Limitations, Held-Out Status & Release Blockers

- **Held-out evaluation**: Private held-out questions were **not** accessed; the owner should run the single blind evaluation against `target-semantic/release/brain` before `v0.2.0` GA.
- **Pilot scope**: Only 4 scenarios (8 sessions) on Codex were run; broader multi-harness native trials remain unrun.
- **Explicit release blockers**: **None** for `v0.2.0-rc.1` (all safety, audit, build, upgrade, rollback, and regression gates pass). Before `v0.2.0` GA, complete the owner's blind held-out evaluation.

## 7. Recommended Publication Commands (Manual, When Ready)

```bash
git tag -a v0.2.0-rc.1 -m "Release candidate v0.2.0-rc.1"
git push origin main v0.2.0-rc.1
gh release create v0.2.0-rc.1 dist/brain-v0.2.0-rc.1-*.tar.gz dist/SHA256SUMS dist/install.sh dist/BUILD_INFO.txt --prerelease --title "v0.2.0-rc.1" --notes-file CHANGELOG.md
```
