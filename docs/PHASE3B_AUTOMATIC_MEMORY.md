# Phase 3B: Automatic Memory Lifecycle & Harness Integration

Starting commit: `dde66c9`. All tests and evaluations ran against isolated temporary vaults, `HOME`, and `XDG_STATE_HOME` directories; live vault, harness configurations, operational state, maintenance timers, permissions, and `dist-rc6/` are untouched.

## 1. Six-Harness Lifecycle Capability Matrix

| Harness | Installed Version | MCP Registration | SessionStart | PreCompact / Shutdown | Managed Instruction File |
|---|---|---|---|---|---|
| **AGY** | `1.6.4` | Native (`~/.gemini/settings.json`) | CLI / MCP fallback | CLI fallback / Unsupported | `~/.gemini/GEMINI.md` |
| **Claude Code** | `2.1.358` | Native (`~/.claude.json`) | **Native** (`~/.claude/settings.json`) | Unverified | `~/.claude/CLAUDE.md` |
| **Codex** | `0.180.0` | Native (`~/.codex/config.toml`) | **Native** (`~/.codex/hooks.json`) | Unsupported | `~/.codex/AGENTS.md` |
| **OpenCode** | `v2.6.7` | Native (`~/.config/opencode/opencode.json`) | CLI / MCP fallback | CLI fallback / Unsupported | `~/.config/opencode/AGENTS.md` |
| **Hermes** | `v0.21.1` | Native (`~/.hermes/config.yaml`) | CLI / MCP fallback | CLI fallback / Unsupported | `~/.hermes/SOUL.md` |
| **Pi** | `1.12.0` | Adapter (`~/.pi/agent/mcp.json` / extension) | CLI / MCP fallback | CLI fallback / Unsupported | `~/.pi/agent/AGENTS.md` |

## 2. Automatic vs. Skill-Driven vs. Manual Behavior

- **Automatic (hook-driven)**: On Claude Code and Codex, `SessionStart` executes a non-blocking, recursion-guarded (`BRAIN_HOOK_ACTIVE=1`) read-only command:
  `if [ -z "${BRAIN_HOOK_ACTIVE:-}" ] && [ -x '<brain>' ] && [ -d '<vault>' ]; then BRAIN_HOOK_ACTIVE=1 '<brain>' --vault '<vault>' --read-only context --startup 2>/dev/null || true; fi`
  This injects compact startup context (project overview, active `ops/tasks`, latest checkpoint, key decisions/constraints, and level-1 skill summary) without loading the semantic ONNX model, and exits `0` if the binary or vault is missing.
- **Skill-driven**: [SKILL.md](file:///home/grim/Projects/brain-mcp-public/skills/brain-mcp/SKILL.md) and the managed `BEGIN BRAIN LIFECYCLE` block in [adapters.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/adapters.rs) guide assistants to:
  - Call `brain_context` (with `objective`/`profile`) or `brain_search` before substantial implementation, debugging, architecture decisions, or task continuation, and apply retrieved knowledge directly.
  - Skip retrieval on trivial messages or when adequate context is already present.
  - Prepare checkpoints via `brain_checkpoint` before compaction or at progress boundaries when `operational-write` is available.
  - Submit evidence-backed project-scoped candidates via `brain_learn` after meaningful discoveries.
  - Skill instructions guide model behavior and do not guarantee model compliance; deterministic guarantees are enforced by storage, hooks, and capability tiers.
- **Manual fallback**: In `--read-only` mode or harnesses without native `SessionStart` hooks, `brain context --startup --read-only` and `brain checkpoint ...` provide explicit CLI fallbacks.

## 3. Read-Only vs. Authorized-Write Behavior

- **`--read-only` (default harness registration)**: `brain_context`, `brain_search`, `brain_recall`, `brain_resume`, `brain_project`, `brain_health`, `brain_tasks`, `brain_session_status`, and `brain_learning_status` work; `brain_session_start`, `brain_checkpoint`, `brain_task_claim`, `brain_task_update`, `brain_handoff`, and `brain_learn` are rejected with `ReadOnlyViolation`.
- **Authorized write (`operational-write` / `candidate-memory-write`)**:
  - `brain_session_start` issues a server-bound `session_id` and `session_token` (`sbt_...`, stored only as BLAKE3 `binding_token_hash`).
  - `brain_checkpoint` and `brain_learn` accept optional `harness` and automatically populate it from the verified bound session (`sess.harness`), rejecting any mismatched `harness`, forged `session_token`, or cross-project `cwd`/`project_id`.
  - `BrainStore::save_checkpoint` in [store.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/store.rs) deduplicates unchanged checkpoint payloads idempotently without bumping `revision`.

## 4. Startup Context Sizes and Overhead

- Bare `brain_context` (omitted `objective`, `query`, `profile`, `budget`, `max_tokens`) now defaults to compact startup (`<= 700` estimated tokens, `<= 2800` chars) in [mcp.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/mcp.rs).
- Measured on an initialized isolated vault (`./target/debug/brain --read-only --json context --startup`): **72 estimated tokens, 287 chars, 61.54 ms** (no semantic model loaded).
- `build_context_for_project` in [context_loader.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/context_loader.rs) now includes active `ops/tasks` (`Claimed | InProgress | HandoffPending | Ready`) at priority 2, and `build_context_for_project_v2` avoids polluting objective-driven FTS5 `AND` queries with `project.name` when `objective` is already provided.
- `is_writable` in [adapters.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/adapters.rs) now walks up to the deepest existing ancestor so fresh `$HOME/.config/opencode/` paths are handled cleanly.

## 5. Verification Results (Native vs. Fixture)

- **Native version checks (read-only)**: Confirmed installed binaries `agy 1.6.4`, `claude 2.1.358`, `codex-cli 0.180.0`, `opencode v2.6.7`, `hermes v0.21.1`, `pi 1.12.0`. Paid inference and live harness sessions were not invoked.
- **Isolated fixture & E2E verification** ([phase3b_lifecycle_e2e.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/tests/phase3b_lifecycle_e2e.rs)):
  - Independent `brain harness install` + `brain harness test` passed for all 6 harnesses (`config_valid`, `registration_present`, `mcp_initialized`, `brain_health_ok`).
  - Preserved pre-existing user instructions (`CLAUDE.md`, `AGENTS.md`) and pre-existing `SessionStart` hooks without duplicating managed blocks across repeated installs.
  - Verified `SessionStart` hook execution, `BRAIN_HOOK_ACTIVE=1` recursion guard, and non-blocking exit `0` when binary/vault is missing.
  - Verified project isolation (no cross-project leaks), objective-specific retrieval (`Postgres database migration` vs. `session binding token security`), active ops task inclusion, read-only write rejection, bound-session `harness` defaulting, checkpoint deduplication, stale generation/token rejection, and untrusted `Captured` learning candidate deduplication.
- **Phase 3A & retrieval regression**:
  - `cargo test --workspace`: **77 passed across 22 suites** (includes all Phase 3A fault-injection, concurrency, backup/DR, and project-scope tests).
  - `cargo test --workspace --all-features`: **77 passed across 22 suites**.
  - `evaluation/dev-v1.json` (no `--real-bge`, lexical/exact unchanged): exact R@1 4/40 (10%), lexical R@1 28/40 (70%), no-result exact 10/10 (100%), lexical 8/10 (80%).
  - MCP `tools/list` across all 5 profiles: `full: 31, core: 9, development: 22, learning: 8, skills: 8`.

## 6. Remaining Limitations

- Model compliance with skill-driven recall, checkpointing, and learning suggestions is probabilistic; deterministic enforcement applies to storage, hooks, and capability boundaries.
- Claude Code `PreCompact` / `Shutdown` hooks remain `Unverified` and Codex/OpenCode/Hermes/Pi/AGY lack verified native `PreCompact`/`Shutdown` hooks in this release.
- `cargo-deny` is not installed in this environment.

## 7. Exact Reproduction Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo test --workspace --all-features
BRAIN_BIN="$PWD/target/debug/brain" python3 scripts/gen_docs.py --check
cargo doc --workspace --no-deps
```
