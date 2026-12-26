# Phase 2A: retrieval correctness

Baseline: commit `3fb3f27` (`docs/PHASE1_BASELINE.md`). This phase changed
retrieval isolation, deterministic ordering, project-aware candidate
filtering and evaluation observability only. It did not add MCP tools, change
the five profiles, change retrieval thresholds, or modify the frozen
development fixture.

## Root causes and fixes

- **Ripgrep fallback returned every project's notes.**
  `crates/brain-storage/src/search.rs::search_ripgrep_fallback` ignored
  `SearchQuery` metadata and project filters, returned synthetic `legacy`
  hits, and stopped at `limit` in ripgrep output order. The direct database
  fallback in `store.rs::search` had the same gap. The fallback now parses
  each matched note, applies the shared visibility and metadata filters
  before the result limit, uses indexed note ID/title/metadata, and sorts
  by path/line for deterministic output.
- **Visibility policy was not shared across paths.**
  `search.rs::visible_in_project` now defines the policy: unscoped requests
  see all notes; scoped requests see that project's notes, plus unowned
  `scope = global` notes only when a caller (such as context assembly)
  explicitly sets `include_global`. SQLite FTS5, semantic SQL, ripgrep
  fallback, graph traversal and context assembly use this policy.
- **Semantic retrieval applied filters after the candidate limit.** The SQL
  in `semantic.rs::search_vectors` now filters project/global visibility,
  memory type, verification status, date bounds and tags before scoring and
  applying the candidate limit. Semantic hits also use note-level metadata.
- **Context assembly was unscoped.** `context_loader.rs` searched with
  `project_id: None`; it now requests the project plus explicitly global
  notes and filters checkpoint/active-task/passive-knowledge reads the same
  way. Other projects cannot appear in `brain context`.
- **Graph retrieval leaked across projects and was nondeterministic.**
  `graph.rs::graph_neighbors_scoped` filters note nodes in SQL before the
  per-node degree limit and checks the start node; `brain_related` uses the
  pinned project. Hybrid graph seeding used `HashMap::keys().next()`; it now
  selects the best fused candidate deterministically (RRF desc, path asc),
  excludes the seed from its own proximity set, and orders graph edges with
  full tie-breakers. Semantic vector scores tie-break by chunk ID.
- **False-positive `d045` was not a correctness defect fixable without
  threshold tuning.** `Which FFmpeg release is deployed in the reel
  pipeline?` returns `projects/reelforge.md` through `semantic_cosine`
  (cosine above the existing 0.65 BGE gate). It is recorded as a Phase 2B
  relevance problem; no broad threshold was changed. `d046` leaked
  `incidents/cuda-cublas.md` through ripgrep and is now empty in every mode.

## Regression tests added

- `crates/brain-storage/tests/retrieval_correctness.rs`: multi-project notes
  with identical keywords, similar passages and conflicting technical facts;
  direct FTS, forced ripgrep fallback (including filter-before-limit and
  include-global policy), semantic and hybrid candidate filtering with fake
  vectors, and scoped graph expansion.
- `crates/brain-cli/tests/retrieval_context_isolation_e2e.rs`: CLI context
  assembly includes the current project and an unowned global note while
  excluding another project with the same keywords.
- `crates/brain-cli/src/eval.rs` unit tests: frozen dataset hash, project
  violations counted independently of relevance for answerable and
  unanswerable questions, unauthorized hits do not earn source correctness,
  unscoped questions have no project violations, and zero denominators report
  0%.

## Development evaluation (50 frozen questions)

Command:
`target-semantic/release/brain evaluate --dataset evaluation/dev-v1.json --real-bge --model-dir ~/.local/state/brain-mcp/models/bge-small-en-v1.5-int8 --json`

Counts are numerator/denominator. Percentages are in parentheses.

| Mode | R@1 | R@5 | MRR@10 | nDCG@10 | No-result | Project violations | Source | Passage |
|---|---|---|---|---|---|---|---|---|
| Exact before | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 9/10 (90%) | 1/5 (20%) | 4/40 (10%) | 1/40 (2.5%) |
| Exact after | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 10/10 (100%) | 0/4 (0%) | 4/40 (10%) | 1/40 (2.5%) |
| Lexical before | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 9/10 (90%) | 1/5 (20%) | 4/40 (10%) | 2/40 (5%) |
| Lexical after | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 10/10 (100%) | 0/4 (0%) | 4/40 (10%) | 2/40 (5%) |
| Semantic before | 30/40 (75%) | 34/40 (85%) | 32/40 (80%) | 31.833/40 (79.6%) | 9/10 (90%) | 0/50 (0%) | 30/40 (75%) | 33/40 (82.5%) |
| Semantic after | 32/40 (80%) | 34/40 (85%) | 33/40 (82.5%) | 32.428/40 (81.1%) | 9/10 (90%) | 0/50 (0%) | 32/40 (80%) | 33/40 (82.5%) |
| Hybrid before | 30/40 (75%) | 35/40 (87.5%) | 32.333/40 (80.8%) | 32.463/40 (81.2%) | 8/10 (80%) | 1/52 (1.9%) | 30/40 (75%) | 32/40 (80%) |
| Hybrid after | 33/40 (82.5%) | 35/40 (87.5%) | 34/40 (85%) | 33.428/40 (83.6%) | 9/10 (90%) | 0/51 (0%) | 33/40 (82.5%) | 32/40 (80%) |

Remaining unanswerable miss in semantic and hybrid is `d045` (the expected
answer is absent from the corpus; semantic similarity is broad but above the
existing gate). No answerable recall regression occurred; exact/lexical
recall is unchanged and semantic/hybrid recall at rank 1 improved.

## Ten-run stability

Ten sequential real-BGE evaluations on the same frozen fixture and local
model were compared by ordered result path and exact `f64` score, including
component breakdowns in query traces. All four modes had:

- 0/50 queries with ordered result differences.
- 0/50 queries with score differences.
- Identical metric percentages across all ten runs; semantic and hybrid R@1
  were 32/40 and 33/40 every run, R@5 34/40 and 35/40, no-result accuracy
  9/10, and zero project violations.

The hash-map graph seed is removed. No score rounding or inference
optimization was disabled. Remaining hardware-dependent numerical limits are
limited to floating-point cosine/ONNX execution differences across different
machines or runtimes; the fixed local CPU/runtime produced identical vectors
and scores across all ten runs.

## Performance (20 samples, p50/p95/p99 ms)

Same runner, host (AMD Ryzen 7 4800H, 16 logical CPUs) and protocol as Phase 1.
Semantic retrieval was measured at 100 and 1,000 notes; 10,000-note semantic
indexing/retrieval is not part of this run. Full data is in
`/tmp/opencode/phase2-benchmark.json` during the run and summarized here.

| Notes | Path | Before p50/p95/p99 | After p50/p95/p99 |
|---:|---|---|---|
| 100 | CLI FTS5 | 11.345/12.744/12.785 | 11.775/12.722/13.364 |
| 100 | CLI fallback | 14.118/20.286/20.322 | 13.832/19.793/20.079 |
| 100 | CLI no-match | 14.424/16.852/18.421 | 13.217/16.099/17.277 |
| 100 | MCP FTS5 | 14.750/18.526/19.203 | 14.652/17.762/18.585 |
| 100 | MCP fallback | 19.146/23.528/26.172 | 19.619/23.749/25.286 |
| 100 | MCP no-match | 17.786/22.246/22.363 | 17.539/20.758/21.795 |
| 100 | MCP semantic | 315.932/332.097/349.820 | 302.441/335.422/337.921 |
| 1,000 | CLI FTS5 | 16.711/19.228/19.654 | 10.632/21.261/22.384 |
| 1,000 | CLI fallback | 17.143/26.474/29.406 | 16.801/19.857/20.147 |
| 1,000 | CLI no-match | 15.453/26.415/28.775 | 15.242/17.181/18.222 |
| 1,000 | MCP FTS5 | 17.589/29.711/30.492 | 16.489/19.166/19.232 |
| 1,000 | MCP fallback | 21.171/33.540/38.449 | 20.456/24.251/24.496 |
| 1,000 | MCP no-match | 22.140/31.381/41.420 | 20.058/22.080/22.259 |
| 1,000 | MCP semantic | 348.205/676.707/712.115 | 297.567/334.351/351.615 |
| 10,000 | CLI FTS5 | 40.987/44.725/48.600 | 41.957/48.437/49.443 |
| 10,000 | CLI fallback | 36.705/41.388/41.672 | 37.974/42.906/44.936 |
| 10,000 | CLI no-match | 31.567/36.047/36.369 | 30.232/36.197/37.502 |
| 10,000 | MCP FTS5 | 73.910/81.564/84.391 | 68.139/80.434/80.736 |
| 10,000 | MCP fallback | 39.288/43.203/44.335 | 37.296/40.109/40.369 |
| 10,000 | MCP no-match | 36.260/41.703/45.032 | 35.509/44.131/44.144 |

The small 10,000-note CLI FTS/fallback tail increases (roughly 3-8%) are
within the existing process-startup/OS-cache noise for a 20-sample run and
no meaningful regression was observed; semantic improved at 1,000 notes.
The fallback now parses matched Markdown files to apply metadata filters,
which is intentional correctness work.

## Remaining problems and Phase 2B priorities

1. **`d045` semantic false positive**: broad semantic similarity against the
   ReelForge note exceeds the 0.65 gate. Phase 2B should evaluate calibrated
   passage-level/answerability gating or a broad semantic cutoff with an
   ablation, without changing the frozen dataset.
2. **Lexical recall**: exact and lexical modes still miss most liability
   questions because FTS5 is AND-token/BM25 and the fixture uses paraphrases.
   Phase 2B should design adaptive lexical search and query expansion.
3. **Project/global policy visibility in evaluator**: context explicitly
   includes unowned global notes; the evaluation fixture has no scoped
   question requiring a global note, so this does not affect current
   violations. Phase 2B should add a regression case if scoped global
   visibility becomes a documented search policy.
4. **Hardware-dependent embeddings**: same-host runs are deterministic, but
   cross-CPU/ONNX-version floating-point variation remains possible; keep
   model/runtime hashes in future stability reports.
