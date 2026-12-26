# Phase 1: memory-effectiveness baseline

This is an evaluation-infrastructure snapshot of `v0.1.0-rc.6`, not a retrieval
change. The original search, ranker, context assembler, persistence code, and
MCP tool definitions were not edited. All evaluation notes live in a temporary
vault and state directory; neither the live vault nor harness configuration is
used. The existing `docs/EVALUATION.md` documents an older, non-comparable
32+32-query suite with embedded public "held-out" questions.

## Existing retrieval path inspected

- `brain evaluate` formerly created 14 notes and 64 hard-coded questions
  inside `crates/brain-cli/src/eval.rs`; it measured hit rates without
  denominators and only checked whether a returned source path existed.
- `search_fts` uses indexed SQLite FTS5/BM25, AND-combined sanitized tokens,
  project/metadata filters and a 50-result cap. When it finds no hits,
  optional ripgrep scans Markdown using a case-insensitive **literal** query.
  Ripgrep results do not carry indexed project metadata or apply the project
  filter.
- Semantic retrieval searches local 384-dimensional INT8 BGE chunk vectors;
  the hybrid path fuses lexical/semantic candidates with RRF, verification,
  project, exact-match and graph-proximity signals. It can degrade to lexical
  when embeddings are unavailable. The graph seed is chosen from a hash map,
  which explains observed run-to-run rank-1 variation.
- `assemble_context` sorts priority/status/category/source, deduplicates
  normalized content by BLAKE3 and fits sanitized, untrusted memory blocks
  into a character-derived token budget. The evaluator measures retrieval
  sources and snippets, **not** generated answer quality or full assembled
  context. Context assembly behavior was not changed.

## Versioned dataset

`evaluation/dev-v1.json` contains 14 synthetic notes and 50 development
questions (40 answerable, 10 unanswerable). The schema is a JSON object:

- `version`: integer `1`.
- `notes`: objects with stable logical `id`, vault-relative `path`, `title`,
  `content`, `memory_type`, `project_id` (string or null), and
  `verification_status`. These are synthetic facts, not live notes.
- `questions`: objects with unique `id`, `question`, `category`,
  `project_scope` (known project ID or null), `answerable` (boolean),
  `expected_note_ids` (logical IDs), `expected_passages` (objects with
  `note_id` and literal `contains` text), and `acceptable_sources` (vault-relative
  note paths). For unanswerable questions, all three expected arrays are empty.

The evaluator rejects duplicate IDs, unknown note IDs or source paths, passage
text absent from its note, unknown scopes, cross-project expected sources,
invalid note types/statuses, unsafe paths, and inconsistent answerability.
Question IDs in the development fixture begin `d`; `--split d` selects them.
Each run creates a new temporary corpus; the JSON report includes BLAKE3 hashes
of the input bytes and canonical serialized note definitions. The stable
logical note ID maps to its generated store ID through the fixture path.
Conflict and supersession labels occur in note text; this fixture does not
assert that structured `supersedes` frontmatter is ranked correctly.

**Metrics:** Recall@1/5 are *query hit rates* over answerable questions, not
the proportion of all relevant notes found. MRR@10 and nDCG@10 are sums of
per-question scores divided by answerable questions (their numerators may be
fractional). No-result accuracy divides correctly empty hit lists by
unanswerable questions. Source correctness counts answerable questions whose
top result belongs to `acceptable_sources`. Passage-reference hits count
answerable questions where at least one expected literal occurs in a returned
snippet; this is a diagnostic, not answer-generation accuracy. Project
isolation counts out-of-scope hits over all returned hits for scoped queries.
All ratios contain numerator, denominator, and percentage; an empty
denominator is reported as 0%, not a success. Category failures list case IDs
and the failed assertion. No answers are generated or judged.

## Blind, independently authored held-out set

`evaluation/held-out-template-v1.json` has **no questions or answers**. The
owner authors 50 private questions; do not commit them or expose them to an
agent tuning retrieval. Use the *same 14-note corpus* for comparability:

```bash
cd ~/Projects/brain-mcp-public
mkdir -p "$HOME/private-brain-eval"
python3 - <<'PY'
import json
from pathlib import Path
dev = json.loads(Path("evaluation/dev-v1.json").read_text())
template = json.loads(Path("evaluation/held-out-template-v1.json").read_text())
template["notes"] = dev["notes"]
Path.home().joinpath("private-brain-eval/held-out.json").write_text(
    json.dumps(template, indent=2) + "\n"
)
PY
```

Privately add 50 `questions` following the fields above; give each a unique
ID, mark unanswerable cases explicitly, and anchor answerable cases in literal
passages. Preserve the corpus, seal the implementation and development set,
and run **once** without tuning against the private cases. The evaluator never
requires the private JSON to be in Git. To run after freezing the local commit:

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

Keep the private input and results outside the repository. The model is
verified offline against its manifest; no network or paid inference is used.

## Reproduce development evaluation

```bash
cd ~/Projects/brain-mcp-public
CARGO_TARGET_DIR=target-semantic cargo build --release --locked -p brain-cli --features semantic
VAULT=$(mktemp -d /tmp/opencode/brain-dev-vault.XXXXXX)
STATE=$(mktemp -d /tmp/opencode/brain-dev-state.XXXXXX)
target-semantic/release/brain --vault "$VAULT" --state-dir "$STATE" --json evaluate \
  --dataset evaluation/dev-v1.json --real-bge \
  --model-dir "$HOME/.local/state/brain-mcp/models/bge-small-en-v1.5-int8" \
  > /tmp/opencode/brain-phase1-dev.json
rm -rf "$VAULT" "$STATE"
```

**Source release commit:** `ee90d247525e5eb585a3de47e505500506697c49`
(`v0.1.0-rc.6`). Evaluation dataset BLAKE3:
`b619748b52ba33512f7f78db99824cfa1c17c6ea53c7548d22ea249aaffc3a68`.
Canonical 14-note corpus BLAKE3:
`13c3ab82b6bacfab4c81890d953dbb6e78786047baf7a7f32b246a06a6c967a7`.
The release build used `--release --locked -p brain-cli --features semantic`
in `target-semantic`; `rustc 1.100.1`, `cargo 1.100.1`. Model manifest:
`Xenova/bge-small-en-v1.5-int8`, revision `main`, 384 dimensions,
`model.onnx` BLAKE3
`0a560ffc62558579614d9044e18ec86e2f05d2b29fa60070f8e165d475e77e1f`.
The local manifest and model files were verified offline; no alternate model,
network call, or paid inference was used.

### Development results (50 queries, same corpus and INT8 model for all modes)

| Mode | Recall@1 | Recall@5 | MRR@10 | nDCG@10 | No-result | Project violations | Top-source correct | Passage in snippets |
|---|---|---|---|---|---|---|---|---|
| Exact | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 9/10 (90%) | 1/5 (20%) | 4/40 (10%) | 1/40 (2.5%) |
| Lexical | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 4/40 (10%) | 9/10 (90%) | 1/5 (20%) | 4/40 (10%) | 2/40 (5%) |
| Semantic | 30/40 (75%) | 34/40 (85%) | 32/40 (80%) | 31.833/40 (79.6%) | 9/10 (90%) | 0/50 (0%) | 30/40 (75%) | 33/40 (82.5%) |
| Hybrid | 33/40 (82.5%) | 35/40 (87.5%) | 33.833/40 (84.6%) | 33.470/40 (83.7%) | 8/10 (80%) | 1/52 (1.9%) | 33/40 (82.5%) | 32/40 (80%) |

This table is the **first of three independent runs**. The MRR/nDCG numerator
is a *score sum*, not an integer number of correct queries. Existing FTS5
combines all query words with AND; ripgrep fallback looks for the whole
literal query. Natural questions commonly return no result. Exact and
lexical no-result accuracy falls to 9/10 because a scoped query can reach an
out-of-project note through ripgrep fallback (`d046`). Semantic/hybrid also
return an unsupported source for unknown FFmpeg version (`d045`). The
fallthrough is documented, **not fixed** in this phase.

The three identical-dataset runs had semantic R@1 **30/40, 30/40, 31/40**
and hybrid R@1 **33/40, 31/40, 33/40**; R@5 stayed **34/40** and **35/40**.
This run-to-run variance is an existing reproducibility defect: graph
proximity seeds from `HashMap::keys().next()` in
`crates/brain-storage/src/search.rs`, so process-random hash iteration may
change rank-1 ties. Do **not** treat a one-run rank-1 difference as a Phase 2
improvement. These three JSON runs were kept outside the repository under
`/tmp/opencode/brain-phase1-dev-final-{1,2,3}.json`. The measured evaluator
binary SHA-256 is
`fc7b9d87c86106e462f169e520cbff281bef4ff162688fdc26220fd3c56a402f`.
After those measurements, only the human-readable `evaluate` metric formatting
was changed. Its final release binary SHA-256 is
`5027349b78f72c39a4d63e3894c37816bf5fca476e3e9b4b85408833944f1449`;
the JSON evaluation and retrieval code are unchanged.

| Category (answerable count) | Exact R@5 | Lexical R@5 | Semantic R@5 | Hybrid R@5 |
|---|---:|---:|---:|---:|
| Conflict (3) | 0/3 | 0/3 | 3/3 | 3/3 |
| Cross-project (3) | 0/3 | 0/3 | 2/3 | 2/3 |
| Decision (5) | 0/5 | 0/5 | 4/5 | 4/5 |
| Exact ID (2) | 2/2 | 2/2 | 1/2 | 2/2 |
| Harness (3) | 0/3 | 0/3 | 3/3 | 3/3 |
| Link (2) | 1/2 | 1/2 | 2/2 | 2/2 |
| Paraphrase (7) | 0/7 | 0/7 | 6/7 | 6/7 |
| Plan (1) | 0/1 | 0/1 | 1/1 | 1/1 |
| Preference (2) | 0/2 | 0/2 | 1/2 | 1/2 |
| Previous solution (2) | 0/2 | 0/2 | 2/2 | 2/2 |
| Project isolation (0 positive, 1 negative) | N/A | N/A | N/A | N/A |
| Project fact (2) | 0/2 | 0/2 | 2/2 | 2/2 |
| Rare ID (2) | 1/2 | 1/2 | 2/2 | 2/2 |
| Security (2) | 0/2 | 0/2 | 2/2 | 2/2 |
| Superseded (3) | 0/3 | 0/3 | 3/3 | 3/3 |
| Temporal status (1) | 0/1 | 0/1 | 0/1 | 0/1 |

Unanswerable: exact/lexical **9/10**, semantic **9/10**, hybrid **8/10**.
`d046` is an intentionally scoped, answerless cross-project fallback probe;
the other nine are in the `unanswerable` category. The six semantic R@5
misses are `d001`, `d007`, `d022`, `d023`, `d025`, and `d027`; hybrid misses
the latter five. At rank 1, the first hybrid run misses one of three conflict
cases. The project violation numerator counts genuinely out-of-project
fixture paths, not fallback hits merely missing project metadata.
Each category's case IDs and failure reasons are in the JSON report's
`modes[].categories` object.

### Isolated search and MCP performance

Run from the repository root:

```bash
python3 scripts/phase1_benchmark.py \
  --brain target-semantic/release/brain \
  --sizes 100 1000 10000 100000 --allow-100k --samples 20 \
  --model-dir "$HOME/.local/state/brain-mcp/models/bge-small-en-v1.5-int8" \
  --semantic-sizes 100 1000 > /tmp/opencode/phase1-benchmark.json
```

The runner creates deterministic, temporary Markdown vaults with 100, 1,000,
10,000 and 100,000 notes, indexes each once, then adds a single *unindexed*
note to trigger ripgrep. A separate missing term exercises the no-match path.
Every reported latency distribution contains **20 requests**, with
linear-interpolated p50/p95/p99 in milliseconds. Indexed search, fallback,
and no-match timings include query handling; CLI timings include a fresh
process, MCP timings use a warmed persistent stdio server. Cold startup is
`brain --version` in a new process (OS caches **not** dropped). The semantic
path uses a verified local model copied into temporary state and is timed
separately at 100 and 1,000 notes; 10k/100k semantic indexing was omitted
because it was not practical in this run. Index duration is one measurement
per corpus, **not** a percentile.

| Notes | Corpus SHA-256 | Index once (ms) | Cold CLI p50/p95/p99 | CLI FTS5 | CLI ripgrep | CLI no match |
|---:|---|---:|---|---|---|---|
| 100 | `5933830331cdda526c19a19810b3e5229ed051739cc51bbe4972f4a692355797` | 11.196 | 4.934/6.406/6.653 | 11.345/12.744/12.785 | 14.118/20.286/20.322 | 14.424/16.852/18.421 |
| 1,000 | `46822c93b3cf67d405c2e002d2c21abc9142d82ad19a4cb62eb9ecb96eb3c1cb` | 56.651 | 4.385/8.551/11.121 | 16.711/19.228/19.654 | 17.143/26.474/29.406 | 15.453/26.415/28.775 |
| 10,000 | `cd55361c68f137377382ff310bca9e5ae64691f6559f876d78e86b197a127dc3` | 408.656 | 5.571/7.948/9.248 | 40.987/44.725/48.600 | 36.705/41.388/41.672 | 31.567/36.047/36.369 |
| 100,000 | `ba63c314c56582be00aeacb5f5bdadfaff1e53ab1993027282bed524fd1dd59a` | 5590.772 | 4.459/7.425/8.914 | 364.348/385.786/394.818 | 188.234/203.728/206.027 | 181.468/186.557/188.925 |

| Notes | Warm MCP FTS5 p50/p95/p99 | Warm MCP ripgrep | Warm MCP no match | Warm MCP semantic |
|---:|---|---|---|---|
| 100 | 14.750/18.526/19.203 | 19.146/23.528/26.172 | 17.786/22.246/22.363 | 315.932/332.097/349.820 |
| 1,000 | 17.589/29.711/30.492 | 21.171/33.540/38.449 | 22.140/31.381/41.420 | 348.205/676.707/712.115 |
| 10,000 | 73.910/81.564/84.391 | 39.288/43.203/44.335 | 36.260/41.703/45.032 | Not measured |
| 100,000 | 390.802/422.529/425.486 | 185.769/197.880/225.517 | 186.105/195.285/204.959 | Not measured |

Benchmark environment: AMD Ryzen 7 4800H, 16 logical CPUs, 15,759,932 KiB
RAM; Linux `7.3.10-6-omarchy`, x86-64, Python 3.14.10, local `rg` on
`PATH`. The benchmark binary was a release/semantic build (`36,124,992`
bytes, SHA-256
`ff84e54d18d5c55cdcd90a088b59ee70122911ef86fe84c9e5d102ff6db735ff`);
it predates a change to evaluation-only metric reporting, with the same
retrieval/storage implementation. Full corpus hashes, binary configuration,
the model manifest, and query counts are in the JSON output. This synthetic
corpus repeats one common search token, so it measures a high-document-
frequency indexed query rather than typical selective FTS5 latency.

### Checks and tool surface

`cargo fmt --all --check`, both strict Clippy variants, `cargo test
--workspace --all-features`, `cargo test --workspace`, and
`BRAIN_BIN="$PWD/target/debug/brain" python3 scripts/gen_docs.py --check`
passed. This pins the current binary rather than an older `target/release`
artifact. Existing backup, concurrency,
external-edit, fencing, and profile integration tests ran in the workspace
suites. There is **no interrupted-write fault-injection test** to run.
Separate isolated MCP `tools/list` checks returned 31/9/22/8/8 tools for
full/core/development/learning/skills, respectively. Skills intentionally
does not expose search. No MCP tool definitions, retrieval scoring, storage
code, permissions, harness files, or timers changed.

## Safety coverage

| Area | Existing tests run | Missing coverage |
|---|---|---|
| Backup restore | `storage_integration::backup_verify_and_restore_roundtrip`, `phase7_security_dr_e2e::concurrency_fencing_and_full_disaster_recovery`, maintenance recovery drill | Corrupt/missing backup entry, overwrite semantics, mid-restore failure |
| Concurrent writes | `storage_integration::concurrent_writes_preserve_all_records` (8 threads, distinct paths) | Same-path/revision race and separate-process contention |
| Interrupted write | No dedicated test; SQLite-index rebuild is *not* a write-crash test | Fault/crash between Markdown rename and SQLite commit; temp-file persistence failure |
| External edit | `storage_integration::revision_and_external_edit_conflict_detection` | External add/delete, reindex-and-retry, racing external edit |
| Ownership fencing | `phase4_ops_and_handover::six_pair_cross_harness_handover_chain_and_double_accept_prevention`, `authorization_scope_e2e::authorization_closure_matrix` | Simultaneous claim/accept/update, lease expiry boundary |

No storage redesign is part of this phase.

## Phase 2 priorities (recommendations only)

1. Fix the observed out-of-project ripgrep fallback path (`d046`) and make
   graph-seed ordering deterministic, then rerun this frozen evaluation. These
   are **Phase 2** changes, not changes in this commit.
2. Diagnose lexical AND-match coverage for natural questions and distinguish
   exact identifier queries from paraphrases before changing rankers.
3. Investigate dense-mode false positives on unanswerable cases (`d045`)
   and rank-1 source selection for conflicts and superseded decisions.
4. Add interrupted-write and same-path concurrency tests before storage work.
