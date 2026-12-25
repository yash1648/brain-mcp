# ADR-0006: Universal Harness Adapter & Read-Only Default

- **Status**: Accepted
- **Date**: 2026-12-25

## Context
Six AI harnesses (AGY, Claude Code, Codex, OpenCode, Hermes, Pi) use different config formats (JSON, TOML, YAML, CLI/extension) and varying hook capabilities.

## Decision
Implement a typed capability model (`CapabilityStatus`) and 11-operation adapter interface in `brain-cli::adapters` with:
- Read-only MCP registration (`brain serve --read-only`) as the default; `--write-enabled` is opt-in.
- Protected backups, BLAKE3 concurrent-edit checks, and explicit `--confirm` required for any live config mutation.
- Canonical bootstrap guidance ([BOOTSTRAP_INSTRUCTIONS.md](../BOOTSTRAP_INSTRUCTIONS.md)) separating system rules from untrusted retrieved memory.
