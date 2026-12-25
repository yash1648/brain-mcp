# ADR-0004: Optional Local Semantic Retrieval Behind `semantic` Feature

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Phase 2 adds local semantic retrieval while preserving Phase 1's `<10 ms` CLI startup, `<30 MB` RSS, and zero mandatory network/runtime dependencies.

## Decision
Gate ONNX inference (`fastembed` / `ort`) behind an opt-in Cargo feature (`semantic`) and require explicit `brain models install --confirm` to fetch `BAAI/bge-small-en-v1.5` into `$XDG_STATE_HOME/brain-mcp/models/`. Default builds remain 100% lexical + graph + chunking with zero ONNX overhead.

## Consequences
- Lexical-only deployments have zero ML runtime footprint.
- Semantic-enabled builds execute offline against BLAKE3-verified local ONNX artifacts and degrade gracefully to lexical search when no model is installed.
