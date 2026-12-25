# ADR-0008: Capability-Scoped Writes and Continuous Learning Pipeline

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Binary read-only vs full-write MCP modes were too coarse for agents that should submit operational checkpoints or untrusted learning candidates without modifying canonical Markdown.

## Decision
Enforce `CapabilityScope` (`read`, `operational-write`, `candidate-memory-write`, `trusted-memory-write`, `administration`) at both the MCP tool and `BrainStore` storage layers, and store learning candidates in `learning/` separate from canonical Markdown until verified, approved, and explicitly promoted.
