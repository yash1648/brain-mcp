# ADR-0009: Universal Skills Registry and Declarative Workflows

## Status
Accepted (Phase 6)

## Context
All six harnesses store `SKILL.md` collections in separate roots. Copying everything into the Obsidian vault or injecting all skill instructions at startup would bloat context and risk executing unreviewed scripts.

## Decision
1. Index existing skill roots in-place via SQLite v3 (`skills`, `skills_fts`, `skill_edges`, `skill_usage`) with BLAKE3 change detection and `follow_links(false)`.
2. Enforce 3-level progressive disclosure (`<=250` tokens Level 1, `<=500` tokens Level 2, explicit Level 3).
3. Block unverified executable skills from recommendation/sync until explicitly approved (`--confirm`).
4. Keep workflows declarative and advisory (`builtin_workflows()`), and keep `sync`/`approve`/`rollback` CLI-only (`CapabilityScope::Administration`).

## Consequences
- Zero duplication of skill files in `~/Documents/Brain`.
- MCP server expands cleanly from 24 to 30 tools with all 6 new tools read-only.
