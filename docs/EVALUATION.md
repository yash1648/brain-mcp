# Retrieval Evaluation — historical 32+32-query suite

For the independent 50-development-question Phase 1 baseline and blank private
held-out template, see [PHASE1_BASELINE.md](PHASE1_BASELINE.md). The figures
below used an older embedded fixture and must not be compared directly.

Reproducible evaluation executed via `./target/release/brain evaluate` over a 14-note fixture with **64 queries** (**32 dev** + **32 held-out** covering exact errors, decisions, project technical queries, user preferences, rare identifiers, natural-language paraphrases, cross-project ambiguity, Obsidian links, contradictory/superseded knowledge, prompt-injection fixtures, and 16 no-result queries).

## Results (After Calibrated Relevance Gating)

| Mode | Recall@1 | Recall@5 | MRR@10 | nDCG@10 | No-Result Acc | Cross-Proj Violations |
|---|---|---|---|---|---|---|
| **exact** | 0.21 | 0.21 | 0.208 | 0.208 | 1.00 | 0 |
| **lexical** | 0.48 | 0.48 | 0.479 | 0.479 | 1.00 | 0 |
| **semantic** | 0.58 | 0.69 | 0.627 | 0.640 | 0.88 | 0 |
| **hybrid** | **0.79** | **0.83** | **0.809** | **0.813** | **0.88** | **0** |

## Methodology & Limitations

- `hybrid` `NoRes` improved from `0.00` to `0.88` after introducing `MIN_SEMANTIC_COSINE = 0.25`, zero-norm query rejection, and empty-seed graph gating.
- Uses offline `eval-bow` vectors in `brain evaluate` so CI/offline runs require no downloaded ONNX weights. Live `BAAI/bge-small-en-v1.5` inference awaits explicit user authorization to download model artifacts.
