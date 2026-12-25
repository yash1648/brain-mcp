# Retrieval & Context Architecture — `brain-mcp`

## 1. Hybrid Retrieval Modes

`brain search` and `brain_search` support five retrieval modes:

- `auto` (default): Deterministically classifies queries via `brain_core::ranking::classify_query`:
  - Quoted phrases (`"..."`) -> `exact`
  - File paths / symbols (`foo/bar.rs`, `a::b`, `snake_case_id`) -> `exact`
  - Error signatures (`error[E0599]`, `Error:`, `panic`, `exit code`) -> `lexical`
  - Natural-language questions / >=4 words -> `hybrid` if semantic backend is active, otherwise `lexical`
  - Short keywords -> `lexical`
- `exact`: Exact phrase FTS5 + `rg` fallback.
- `lexical`: Parameterized SQLite FTS5 (`bm25` + `snippet`) + `rg` fallback.
- `semantic`: Exact cosine similarity over local chunk embeddings. Returns `SemanticUnavailable` if no verified local model/index is active.
- `hybrid`: Fuses lexical FTS5 + semantic cosine similarity using Reciprocal Rank Fusion (`k = 60.0`) plus bounded 1-hop knowledge graph proximity. Degrades gracefully to `lexical` when semantic is unavailable.

## 2. Intelligent Multi-Signal Ranking

`brain_core::ranking::compute_ranking_score` combines:
- RRF score (`sum(1 / (60 + rank))`)
- Exact title/path match bonus (`+0.035`)
- Project match bonus (`+0.020`)
- 1-hop graph proximity bonus (`+0.015`)
- Verification multiplier (`verified=1.25`, `observed=1.05`, `assumption=0.90`, `unverified=0.80`)
- Memory-type-aware freshness: `Decision` and `Procedural` records do not decay with age; `Working`/`Episodic` decay faster than `Semantic`/`Project`
- Supersession penalty (`0.35x`)

Use `--explain` (CLI) or `brain_explain` (MCP) to inspect the exact `ScoreBreakdown`.

## 3. Knowledge Relationship Graph

Derived in SQLite (`relationships` table) and rebuilt from canonical Markdown:
- **Explicit** (`origin = "explicit"`): frontmatter `relationships`, `supersedes`, `project_id`.
- **Inferred** (`origin = "inferred"`): Obsidian `[[wikilinks]]`, local `[markdown](links.md)`.
- Bounded BFS (`max_depth <= 4`, `max_results <= 50`, `max_degree_per_node = 25`) with cycle and edge deduplication.

## 4. Context Engine v2

Supports task profiles (`coding`, `debugging`, `planning`, `review`, `security`, `release`, `research`, `resume`) and configurable `--budget` (default `2,000` estimated tokens), preserving `<trusted_system_frame>` vs `<untrusted_memory>` separation.
