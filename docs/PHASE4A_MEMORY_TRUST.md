# Phase 4A: Memory Trustworthiness, Explicit Supersession, Evidence Provenance, and Review Usability

Starting commit: `79d9579`. All 31 MCP tools and five profiles (`full: 31`, `core: 9`, `development: 22`, `learning: 8`, `skills: 8`) are unchanged. Live vault, harness configurations, operational state, maintenance timers, permissions, and `dist-rc6/` are untouched.

## 1. Trust Metadata Model

Reuses `MemoryRecord` ([model.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-core/src/model.rs)), `ParsedNote` ([markdown.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-core/src/markdown.rs)), and `LearningCandidate` / `EvidenceItem` ([learning.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-core/src/learning.rs)) without altering SQLite table schemas:

- **Verification & confidence**: `verification_status` (`verified | observed | assumption | unverified`), `confidence` (`high | medium | low`), `provenance` (`User | Agent(name) | Imported | System`), `revision`, `created_at`, `updated_at`, and `last_verified_at: Option<DateTime<Utc>>` (`None` when unrecorded; never invented).
- **Obsidian & YAML compatibility**: Unknown YAML frontmatter keys (`extra_frontmatter`) and Obsidian wikilinks/inline tags are preserved across `parse_note` → `render_note` → `update`.
- **Graph relationships**: Added `RelationType::ConflictsWith` (`conflicts_with`) alongside `Supersedes` (`supersedes`) in [graph.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-core/src/graph.rs).
- **Search hit trust enrichment**: `SearchHit` ([search.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/search.rs)) exposes `superseded_by: Option<String>`, `conflicts_with: Vec<String>`, and `freshness: Option<String>` while preserving `last_verified_at: None` when absent from the SQLite index.

## 2. Explicit Conflict and Supersession Behavior

Implemented in [trust.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/trust.rs) (`audit_vault_trust`) and [search.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/search.rs) (`enrich_hit_trust`):

- **Explicit supersession**: Tracks `supersedes` frontmatter and `supersedes` relationship edges. Historical superseded records remain recallable and searchable, with `superseded_by` pointing to the authorized replacement.
- **Explicit conflicts**: Detects `conflicts_with` relationship edges and incompatible `fact_value` values for the same active `fact_key` in `extra_frontmatter` (never inferred from unrestricted natural-language similarity).
- **Cycles & invalid references**: Detects self-supersession, multi-hop supersession cycles (`A -> B -> A`), and missing target references.
- **Project isolation**: All replacement (`superseded_by`) and conflict (`conflicts_with`) lookups are gated by `visible_in_project`. Cross-project targets are never exposed in search hits or anomaly details (`cross_project_supersession_ref`, `cross_project_conflict_ref`).

## 3. Freshness Policy

`evaluate_note_freshness` in [trust.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/trust.rs) classifies notes into `verified`, `unverified`, `due_for_review`, `superseded`, or `conflicting`:

- Old information is never assumed incorrect or automatically deleted/rewritten.
- `MemoryType::Decision` and `MemoryType::Episodic` remain `verified` regardless of age unless an explicit `review_after_days` frontmatter policy is exceeded.
- Non-decision verified notes default to `DEFAULT_REVIEW_AFTER_DAYS = 180` (overridable per note via `review_after_days`) and emit `due_for_review` as an advisory without altering `verification_status`.

## 4. Evidence Verification Guarantees

`check_note_evidence` in [trust.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/trust.rs) verifies `sources` and `extra_frontmatter.evidence` read-only:

- **Path safety**: File references are validated with `validate_rel_path` (rejecting traversal/absolute paths) and checked against `repo_root` / `vault_root`, reporting `Verified` (matching BLAKE3 `content_hash`), `Present`, `Changed`, or `Missing`.
- **Git commits**: `commit:<sha>` / `git_commit` entries are checked via `git -C <repo_root> cat-file -e <sha>^{commit}`, reporting `Verified` or `UnavailableCommit`.
- **Untrusted caller claims**: `LearningStore::submit_candidate` strips caller-supplied `verified_independently: true` and `evaluate_promotion_eligibility` requires independent verification or `UserConfirmation`.

## 5. Review Workflow

`build_compact_review` in [trust.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/src/trust.rs) powers `brain_memory_review` and `brain_memory_conflicts` in [mcp.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/mcp.rs) without adding MCP tools:

- Prioritizes: (1) pending learning candidates (`Approved` → `Verified` → `Conflict` → `PendingVerification`/`Captured`), (2) explicit note/structured-fact conflicts and trust anomalies, (3) missing/changed evidence on decisions/verified notes, (4) superseded decisions, and (5) notes due for review.
- Returns concise summaries, `source_refs`, and exact `recommended_action` CLI commands; never auto-approves or auto-promotes candidates.

## 6. Context Behavior

In [context_loader.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-cli/src/context_loader.rs):

- Superseded hits are deprioritized (priority 6 vs. 4 for current verified decisions) and prefixed `[SUPERSEDED by <path>]`, while remaining available when explicitly requested.
- Conflicting hits are prefixed `[CONFLICT with <paths>]`; due-for-review hits are prefixed `[DUE FOR REVIEW]`.
- Measured context sizes on isolated fixtures:
  - Minimal startup (`context --startup`): **72 estimated tokens, 287 chars** (budget: `<= 700` tokens, `<= 2800` chars).
  - Populated startup (12 decisions): **578 estimated tokens, 2309 chars** (`included=12`, `dropped=0`).
  - Populated objective (`--objective "architectural constraint"`): **608 estimated tokens, 2429 chars** (`included=13`).

## 7. Regression & Evaluation Results

- **Phase 4A trust tests** ([phase4a_memory_trust.rs](file:///home/grim/Projects/brain-mcp-public/crates/brain-storage/tests/phase4a_memory_trust.rs)): verified supersession, explicit + structured conflicts, cycles, missing refs, cross-project isolation, missing verification dates, 400-day-old valid decisions, changed/missing evidence, review ordering, untrusted candidate stripping, and Markdown round-trip compatibility.
- **Full workspace tests**: `cargo test --workspace` (**79 passed, 23 suites**) and `cargo test --workspace --all-features` (**79 passed, 23 suites**), including all Phase 3A crash/concurrency/backup/scope and Phase 3B 6-harness lifecycle tests.
- **Frozen `evaluation/dev-v1.json` (`--real-bge`, `bge-small-en-v1.5-int8`)**:
  - `exact`: `R@1=4/40 (10.0%)`, `R@5=4/40 (10.0%)`, `NoRes=10/10`, `Src=4/40`, `Pass=3/40`, `Viol=0/4`
  - `lexical`: `R@1=28/40 (70.0%)`, `R@5=28/40 (70.0%)`, `NoRes=8/10`, `Src=28/40`, `Pass=27/40`, `Viol=0/30`
  - `semantic`: `R@1=32/40 (80.0%)`, `R@5=34/40 (85.0%)`, `NoRes=9/10`, `Src=32/40`, `Pass=33/40`, `Viol=0/50`
  - `hybrid`: `R@1=34/40 (85.0%)`, `R@5=35/40 (87.5%)`, `NoRes=9/10`, `Src=34/40`, `Pass=34/40`, `Viol=0/51`
- **MCP surface**: `full: 31, core: 9, development: 22, learning: 8, skills: 8`.

## 8. Security Limitations

- Natural-language contradictions without explicit `conflicts_with` or `fact_key`/`fact_value` metadata are intentionally not inferred.
- `audit_vault_trust` reads Markdown files on disk; `brain_search` enrichment relies on `index.sqlite` `relationships` being up to date (`brain index`).
- `cargo-deny` is not installed in this environment.

## 9. Reproduction Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo test --workspace --all-features
BRAIN_BIN="$PWD/target/debug/brain" python3 scripts/gen_docs.py --check
cargo doc --workspace --no-deps
```
