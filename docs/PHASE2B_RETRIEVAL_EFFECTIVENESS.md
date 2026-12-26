# Phase 2B: retrieval effectiveness

Baseline: commit `3fa22e2` (`docs/PHASE2A_RETRIEVAL_CORRECTNESS.md`).
This phase changed lexical retrieval, answerability gating, evidence fields in
search/recall responses, and objective-aware context assembly. It did not add
MCP tools, change the five profiles, alter the frozen 14-note / 50-question
`evaluation/dev-v1.json` fixture, touch the live vault, change permissions,
or add an LLM query-expansion dependency.

Frozen fixture hashes (identical to Phase 1/2A):
- Dataset BLAKE3: `b619748b52ba33512f7f78db99824cfa1c17c6ea53c7548d22ea249aaffc3a68`
- Canonical 14-note corpus BLAKE3: `13c3ab82b6bacfab4c81890d953dbb6e78786047baf7a7f32b246a06a6c967a7`

## 1. Failure classification of the 36 lexical misses

Phase 2A exact and lexical R@5 were both 4/40 (10%). All 36 missed answerable
questions were inspected against the fixture's notes and query traces:

| Category | Count | Observed cause |
|---|---:|---|
| Excessively restrictive all-word matching | 26 | FTS5 AND-combined every sanitized token; any single paraphrase or missing word zeroed the result set. |
| Natural-language filler words | 21 | `what`, `which`, `does`, `is`, `the`, `should`, `for` entered the AND expression and diluted BM25/coverage. |
| Tokenization problems | 4 | `libcublas.so.12`, `error[E0599]`, `XYZ_987_DELTA`, `notes.db` were split or mangled by whitespace-only FTS sanitization, losing identifiers. |
| Missing phrase / identifier matching | 6 | Multi-word domain phrases and rare identifiers were not boosted over common-word collisions. |
| Insufficient lexical overlap | 7 | Pure paraphrases (e.g. `d007`, `d023`, `d025`) share almost no surface tokens; sparse matching alone cannot answer them. |
| Incorrect candidate ranking | 9 | With AND relaxed, common-word notes outranked rare-term/phrase evidence without IDF-weighted coverage. |

## 2. Implemented changes

### Adaptive lexical retrieval (`crates/brain-storage/src/search.rs`)
- `meaningful_query_terms` splits on punctuation while preserving internal
  underscores of identifiers, lowercases, deduplicates, drops stopwords and
  meaningless one-character tokens. `stem_token` provides a deterministic
  minimal stem for relaxed matching only.
- **Exact mode unchanged**: quoted phrase semantics, literal expression, and
  pre-limit visibility/metadata filtering are preserved.
- **Tier 1 (high precision)**: AND of meaningful FTS5 terms ordered by SQLite
  BM25 (`bm25(notes_fts, 2.0, 1.0, 1.5, 1.2)`), no universal absolute cutoff.
- **Tier 2 (relaxed, only when Tier 1 is insufficient)**: weighted OR of terms
  and stem variants over the same visible/filtered candidate set. Corpus-relative
  IDF (`term_df` / visible note count) computes rarity-weighted coverage;
  candidates are accepted only when coverage ≥ 0.5 and either a meaningful
  phrase, a rare identifier, or a majority of meaningful terms match. Re-ranked
  by BM25 scaled by coverage and phrase/identifier boost, with deterministic
  path/id tie-breaking. Relaxed hits carry backend `sqlite_fts5_relaxed`.
- No LLM query expansion; visibility and metadata filters apply before limits.
- `extract_passage` + `verbatim_passage` take a ~320-character verbatim window
  from the actual source Markdown body (frontmatter excluded) around the
  earliest query-term hit; `snippet` and `passage` both carry this real source
  text (whitespace collapsed only, never generated summaries).

### Answerability and cross-method agreement
- Hybrid fusion retains relaxed lexical candidates only when the semantic
  backend independently returns the same note (`sqlite_fts5_relaxed` requires
  semantic agreement). This is a general agreement rule, not a question/note
  rule, and keeps Phase 2A pre-limit visibility and deterministic ordering.
- `RankedHit.semantic_score`, `QueryTrace.semantic_score`, and
  `SearchHit.passage`/`heading`/`passage_location`/`created_at`/`updated_at`/
  `last_verified_at` expose the signals used by ablations and evidence output.
  `last_verified_at = null` explicitly distinguishes missing metadata from a
  known date (the SQLite notes table does not store verification dates).

### Evidence-rich search and recall
- `brain_search` hits and `brain_recall`'s new `evidence` block return stable
  note ID, source path, heading/passage location, verbatim passage, project
  scope, scope, verification status, created/updated dates, and
  `last_verified_at` (null when absent). No new MCP tool and no generalized
  contradiction detection.

### Objective-aware context (`crates/brain-cli/src/context_loader.rs`)
- With an objective or query, retrieval combines its meaningful terms, filters
  to project memories / explicitly global notes that overlap those terms, and
  gives multi-term-overlap decisions/verified items higher priority.
- Without an objective or query, the existing compact project-name startup
  lookup and budget are unchanged. No new lifecycle hooks.

## 3. Development evaluation (50 frozen questions)

Command (same as Phase 2A, offline verified local INT8 BGE):

```bash
cd ~/Projects/brain-mcp-public
CARGO_TARGET_DIR=target-semantic cargo build --release --locked -p brain-cli --features semantic
VAULT=$(mktemp -d /tmp/opencode/brain-dev-vault.XXXXXX)
STATE=$(mktemp -d /tmp/opencode/brain-dev-state.XXXXXX)
target-semantic/release/brain --vault "$VAULT" --state-dir "$STATE" --json evaluate \
  --dataset evaluation/dev-v1.json --real-bge \
  --model-dir "$HOME/.local/state/brain-mcp/models/bge-small-en-v1.5-int8" \
  > /tmp/opencode/phase2b-dev.json
rm -rf "$VAULT" "$STATE"
```

Counts are numerator/denominator; percentages in parentheses. MRR/nDCG
numerators are score sums over 40 answerable questions; no-result accuracy uses
10 unanswerable questions (including scoped `d046`); project violations divide
all returned hits for scoped questions; source/passage use 40 answerable.

| Mode | R@1 | R@5 | MRR@10 | nDCG@10 | No-result | Violations | Source | Passage |
|---|---|---|---|---|---|---|---|---|
| Exact before (2A) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 10/10 (100%) | 0/4 (0%) | 4/40 (10%) | 1/40 (2.5%) |
| Exact after | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 10/10 (100%) | 0/4 (0%) | 4/40 (10%) | 3/40 (7.5%) |
| Lexical before (2A) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 10/10 (100%) | 0/4 (0%) | 4/40 (10%) | 2/40 (5%) |
| Lexical after | 28/40 (70%) | 28/40 (70%) | 28/40 (70%) | 27.226/40 (68.1%) | 8/10 (80%) | 0/30 (0%) | 28/40 (70%) | 27/40 (67.5%) |
| Semantic before (2A) | 32/40 (80%) | 34/40 (85%) | 33/40 (82.5%) | 32.428/40 (81.1%) | 9/10 (90%) | 0/50 (0%) | 32/40 (80%) | 33/40 (82.5%) |
| Semantic after | 32/40 (80%) | 34/40 (85%) | 33/40 (82.5%) | 32.428/40 (81.1%) | 9/10 (90%) | 0/50 (0%) | 32/40 (80%) | 33/40 (82.5%) |
| Hybrid before (2A) | 33/40 (82.5%) | 35/40 (87.5%) | 34/40 (85%) | 33.428/40 (83.6%) | 9/10 (90%) | 0/51 (0%) | 33/40 (82.5%) | 32/40 (80%) |
| Hybrid after | 34/40 (85%) | 35/40 (87.5%) | 34.5/40 (86.3%) | 33.654/40 (84.1%) | 9/10 (90%) | 0/51 (0%) | 34/40 (85%) | 34/40 (85%) |

Targets: lexical R@5 ≥ 28/40 **met** (28/40); hybrid R@5 ≥ 38/40 **missed by
3** (35/40). No-result accuracy was preserved for exact, semantic and hybrid,
but lexical dropped from 10/10 to 8/10 (`d045`, `d050` false positives).
Project isolation stayed at 0 violations in every mode. Verbatim source passages
raised passage-reference hits from 2/40 to 27/40 (lexical) and 32/40 to 34/40
(hybrid).

### Per-category failures (after; R@5 numerator/count and percentage)

| Category (answerable) | Exact | Lexical | Semantic | Hybrid |
|---|---:|---:|---:|---:|
| Conflict (3) | 0/3 (0%) | 2/3 (66.7%) | 3/3 (100%) | 3/3 (100%) |
| Cross-project (3) | 0/3 (0%) | 3/3 (100%) | 2/3 (66.7%) | 2/3 (66.7%) |
| Decision (5) | 0/5 (0%) | 2/5 (40%) | 4/5 (80%) | 4/5 (80%) |
| Exact ID (2) | 2/2 (100%) | 2/2 (100%) | 1/2 (50%) | 2/2 (100%) |
| Harness (3) | 0/3 (0%) | 3/3 (100%) | 3/3 (100%) | 3/3 (100%) |
| Link (2) | 1/2 (50%) | 2/2 (100%) | 2/2 (100%) | 2/2 (100%) |
| Paraphrase (7) | 0/7 (0%) | 4/7 (57.1%) | 6/7 (85.7%) | 6/7 (85.7%) |
| Plan (1) | 0/1 (0%) | 1/1 (100%) | 1/1 (100%) | 1/1 (100%) |
| Preference (2) | 0/2 (0%) | 1/2 (50%) | 1/2 (50%) | 1/2 (50%) |
| Previous solution (2) | 0/2 (0%) | 2/2 (100%) | 2/2 (100%) | 2/2 (100%) |
| Project fact (2) | 0/2 (0%) | 1/2 (50%) | 2/2 (100%) | 2/2 (100%) |
| Rare ID (2) | 1/2 (50%) | 1/2 (50%) | 2/2 (100%) | 2/2 (100%) |
| Security (2) | 0/2 (0%) | 2/2 (100%) | 2/2 (100%) | 2/2 (100%) |
| Superseded (3) | 0/3 (0%) | 1/3 (33.3%) | 3/3 (100%) | 3/3 (100%) |
| Temporal status (1) | 0/1 (0%) | 1/1 (100%) | 0/1 (0%) | 0/1 (0%) |
| Project isolation (1 negative) | N/A | N/A | N/A | N/A |
| Unanswerable (9 negative, no-result) | 9/9 (100%) | 7/9 (77.8%) | 8/9 (88.9%) | 8/9 (88.9%) |

Full per-question failure strings are in the JSON report's `modes[].categories`.

## 4. Controlled ablations and tradeoffs

All ablations use the same frozen fixture and verified INT8 BGE model.

| Variant | Lexical R@5 / NoRes | Semantic R@5 / NoRes | Hybrid R@5 / NoRes / Passage |
|---|---|---|---|
| Phase 2A baseline (`3fa22e2`) | 4/40 / 10/10 | 34/40 / 9/10 | 35/40 / 9/10 / 32/40 |
| A: relaxed OR, majority meaningful terms, no IDF coverage, no agreement | 38/40 / 3/10 | 34/40 / 9/10 | 38/40 / 3/10 |
| B: A + majority-only strict relaxation + hybrid semantic agreement | 33/40 / 6/10 | 34/40 / 9/10 | 35/40 / 9/10 |
| C: final IDF coverage ≥ 0.5, **no** hybrid agreement | 28/40 / 8/10 | 34/40 / 9/10 | 37/40 / 8/10 / 36/40 |
| **Final**: C + cross-method agreement + verbatim evidence | **28/40 / 8/10** | **34/40 / 9/10** | **35/40 / 9/10 / 34/40** |

Cross-method agreement trades 2 answerable hybrid hits (`d022`, `d027`, both
semantically unsupported but lexically present) for 1 recovered unanswerable
case (`d050`) and preserves 9/10 no-result accuracy.

### `d045` and answerability signals (`BRAIN_BGE_MIN_COSINE` sweep)

`d045` ("Which FFmpeg release is deployed in the reel pipeline?") is supported
semantically by `projects/reelforge.md` with cosine ≈ 0.712, while legitimate
paraphrases score as low as 0.659–0.676 (`d016`, `d020`, `d029`). Lexical
coverage for `d045` is 0.6 (3/5 meaningful terms), above the relaxed gate.
A broad absolute threshold cannot separate it without destroying recall:

| BGE cosine gate | Semantic R@5 / NoRes | Hybrid R@5 / NoRes |
|---|---|---|
| 0.65 (default) | 34/40 / 9/10 | 38/40 / 3/10 (ablation A) |
| 0.70 | 26/40 / 9/10 | 38/40 / 3/10 |
| 0.72 | 16/40 / 10/10 | 38/40 / 3/10 |
| 0.75 | 12/40 / 10/10 | 37/40 / 3/10 |
| 0.78 | 7/40 / 10/10 | 38/40 / 3/10 |
| 0.80 | 5/40 / 10/10 | 36/40 / 3/10 |

At 0.72, semantic no-result accuracy reaches 10/10 but recall collapses to
16/40 (60% of answerable questions lost). No broad cutoff was adopted;
`d045` remains the single semantic/hybrid false positive and one of two lexical
false positives (`d050`), reported honestly rather than tuned away with a
fixture-specific rule. The remaining unsupported semantic result is the
`d045` hit itself (Phase 2A had no other unsupported semantic result).

### Remaining failure categories
- **Lexical**: 12 answerable misses (pure paraphrases such as `d007`, `d016`,
  `d023`, `d025` and low-coverage conflict/superseded questions) plus 2
  unanswerable false positives (`d045`, `d050`).
- **Semantic/hybrid**: 6/5 answerable misses (`d001` exact error token,
  `d007`, `d022`, `d023`, `d025`, `d027` in semantic; all but `d001` in
  hybrid) and `d045` false positive. These require answer-type/negation
  understanding beyond lexical+vector agreement and are not resolved by
  question-specific rules in this phase.

## 5. Performance and determinism

Benchmarks: `scripts/phase2b_benchmark.py`, 20 samples per path, 100/1,000/
10,000 notes, p50/p95/p99 in ms. Corpus = deterministic generated Markdown
notes plus one rare-token note for the relaxed-lexical path; fresh-process CLI
and warmed persistent stdio MCP; OS caches not dropped. Full data in
`/tmp/opencode/phase2b-benchmark.json` during development.

| Notes | Path | Samples | p50 / p95 / p99 |
|---:|---|---:|---|
| 100 | CLI indexed FTS5 | 20 | 11.587 / 12.476 / 12.671 |
| 100 | CLI relaxed lexical | 20 | 6.559 / 8.057 / 8.067 |
| 100 | CLI no match | 20 | 12.058 / 17.437 / 18.815 |
| 100 | CLI ripgrep fallback | 20 | 15.343 / 19.249 / 19.432 |
| 100 | MCP indexed FTS5 | 20 | 15.034 / 18.368 / 18.482 |
| 100 | MCP relaxed lexical | 20 | 12.611 / 17.115 / 17.176 |
| 100 | MCP no match | 20 | 17.567 / 21.440 / 22.178 |
| 100 | MCP ripgrep fallback | 20 | 19.325 / 22.894 / 23.175 |
| 100 | MCP semantic | 20 | 307.038 / 330.248 / 331.842 |
| 1,000 | CLI indexed FTS5 | 20 | 9.917 / 17.855 / 18.221 |
| 1,000 | CLI relaxed lexical | 20 | 12.047 / 13.097 / 13.256 |
| 1,000 | CLI no match | 20 | 15.499 / 17.910 / 19.070 |
| 1,000 | CLI ripgrep fallback | 20 | 16.008 / 19.960 / 21.648 |
| 1,000 | MCP indexed FTS5 | 20 | 16.322 / 24.791 / 25.284 |
| 1,000 | MCP relaxed lexical | 20 | 18.119 / 20.848 / 20.985 |
| 1,000 | MCP no match | 20 | 20.131 / 22.858 / 23.515 |
| 1,000 | MCP ripgrep fallback | 20 | 21.608 / 24.198 / 25.602 |
| 1,000 | MCP semantic | 20 | 308.658 / 343.402 / 352.746 |
| 10,000 | CLI indexed FTS5 | 20 | 53.560 / 64.042 / 65.230 |
| 10,000 | CLI relaxed lexical | 20 | 69.711 / 81.852 / 85.416 |
| 10,000 | CLI no match | 20 | 31.410 / 36.267 / 36.592 |
| 10,000 | CLI ripgrep fallback | 20 | 37.416 / 41.926 / 41.996 |
| 10,000 | MCP indexed FTS5 | 20 | 76.252 / 82.720 / 83.699 |
| 10,000 | MCP relaxed lexical | 20 | 104.783 / 112.181 / 115.046 |
| 10,000 | MCP no match | 20 | 35.876 / 40.374 / 42.220 |
| 10,000 | MCP ripgrep fallback | 20 | 40.195 / 44.777 / 45.698 |

10,000-note semantic indexing/inference was not measured (same practical
limitation as Phase 2A). Relaxed lexical costs extra IDF queries and source
passage reads, visible as ~16–28 ms above indexed FTS5 at 10,000 notes.

### Ten repeated deterministic evaluations
Ten sequential real-BGE evaluations of the frozen fixture produced **0/50
ordered-result or exact-score differences** in every mode against run 1, with
identical metrics. Same host/CPU/runtime; cross-CPU ONNX floating-point
variation remains possible.

## 6. Regression tests added

- `crates/brain-storage/tests/retrieval_correctness.rs`:
  `adaptive_lexical_handles_filler_tokenization_phrases_and_ranking`
  (all-word relaxation, filler words, punctuation/identifier tokenization,
  phrase/rarity ranking, verbatim evidence and missing date metadata,
  low-overlap rejection) and
  `exact_mode_preserves_phrase_semantics_and_visibility_filters_before_limit`.
  Existing Phase 2A visibility/fallback/semantic/graph tests updated for the
  improved tokenizer and still pass.
- `crates/brain-cli/tests/phase2b_effectiveness_e2e.rs`:
  `objective_aware_context_prioritizes_distinct_memories_in_same_project`,
  `explicit_global_note_inclusion_and_exclusion_are_enforced_in_search`,
  `search_hits_include_verbatim_source_evidence_and_missing_metadata`.

## 7. Final validation

Passed:
- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo test --workspace` and `cargo test --workspace --all-features`
- `BRAIN_BIN="$PWD/target/debug/brain" python3 scripts/gen_docs.py --check`
  (CLI and MCP references match implementation)
- `cargo metadata --locked --format-version 1`
- Isolated MCP `tools/list` counts unchanged: full 31, core 9, development 22,
  learning 8, skills 8 (five profiles).

Unavailable on this host (explicitly not run):
- `cargo-audit` — not installed.
- `cargo-deny` — not installed.

## 8. Independent held-out evaluation commands

The implementation is frozen after development evaluation. The owner authors
50 private questions in `$HOME/private-brain-eval/held-out.json` using the
same 14-note corpus from `evaluation/dev-v1.json` (see
`docs/PHASE1_BASELINE.md` for template setup). Run **once**, without tuning:

```bash
cd ~/Projects/brain-mcp-public
CARGO_TARGET_DIR=target-semantic cargo build --release --locked -p brain-cli --features semantic
VAULT=$(mktemp -d /tmp/opencode/brain-held-out-vault.XXXXXX)
STATE=$(mktemp -d /tmp/opencode/brain-held-out-state.XXXXXX)
target-semantic/release/brain --vault "$VAULT" --state-dir "$STATE" --json evaluate \
  --dataset "$HOME/private-brain-eval/held-out.json" --real-bge \
  --model-dir "$HOME/.local/state/brain-mcp/models/bge-small-en-v1.5-int8" \
  > "$HOME/private-brain-eval/held-out-results.json"
rm -rf "$VAULT" "$STATE"
```

Keep private inputs and results outside the repository. No remote publishing,
live-vault changes, harness configuration changes, maintenance-timer changes,
permission weakening, or automatic persistence were made in this phase.
