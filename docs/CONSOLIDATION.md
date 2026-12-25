# Deduplication, Conflict Detection & Consolidation — `brain-mcp` Phase 5

## Layered Deduplication

- Exact normalized-claim BLAKE3 hash (`content_hash`) within the same `(project_id, scope)`.
- Token Jaccard similarity (`>= 0.72`) for near-duplicate surfacing.

## Contradiction Detection

- Flags candidates sharing the same `(project_id, category, title)` with differing `content_hash` values for human review without silently overwriting existing facts.

## Consolidation

- `brain memory consolidate --dry-run` previews stale-candidate archival, exact duplicates, and conflicts.
- `brain memory consolidate --confirm` (CLI-only `Administration` capability) archives stale non-promoted candidates without modifying canonical vault Markdown.
