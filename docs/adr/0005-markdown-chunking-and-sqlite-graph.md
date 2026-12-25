# ADR-0005: Markdown-Aware Chunking and SQLite Relationship Graph

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Whole-note retrieval dilutes precision on long notes, and Obsidian wikilinks / explicit frontmatter relationships provide structural signal without needing Neo4j.

## Decision
Split notes into deterministic structure-aware chunks (`note_chunks`, preserving heading hierarchy, fenced code blocks, and source line ranges) and store typed relationships (`relationships`, distinguishing `explicit` vs `inferred` origin) in SQLite alongside `notes_fts`, rebuilt atomically from canonical Markdown.

## Consequences
- Zero external graph database required.
- Bounded BFS traversal (`max_depth <= 4`, `max_degree_per_node = 25`) prevents hub-node flooding.
