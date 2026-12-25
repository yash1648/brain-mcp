# ADR-0007: Durable Operational Store & Fencing Tokens

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Task ownership, sessions, handovers, and CheckpointV2 state are irreplaceable operational state and must survive SQLite index rebuilds and stale-owner races.

## Decision
Persist operational state as `fs4`-locked atomic JSON records under `$XDG_STATE_HOME/brain-mcp/vaults/<key>/ops/` with monotonic `ownership_generation` fencing tokens and `revision` checks, keeping Markdown (`~/Documents/Brain`) as canonical knowledge and SQLite as a rebuildable search index.
