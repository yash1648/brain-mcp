# Harness Compatibility Matrix — `brain-mcp`

Verified on 2026-12-25 against installed versions on Omarchy / Arch Linux.

| Harness | Version | Effective Config | MCP Status | Native Verification Achieved |
|---|---|---|---|---|
| **AGY** | `1.6.4` | `~/.gemini/settings.json` | Native | Level 2 installed + Level 5 fixture MCP verified (no non-paid CLI `mcp list` command) |
| **Claude Code** | `2.1.358` | `~/.claude.json` | Native | Level 2 verified via `claude mcp list` + Level 5 fixture MCP |
| **Codex** | `0.180.0` | `~/.codex/config.toml` | Native | Level 2 verified via `codex mcp list` (`enabled`) + Level 5 fixture MCP |
| **OpenCode** | `v2.6.7` | `~/.config/opencode/opencode.json` | Native | Level 2 config written (`opencode mcp list` reported none in current dir) + Level 5 fixture MCP |
| **Hermes** | `v0.21.1` | `~/.hermes/config.yaml` | Native | Level 2 verified via `hermes mcp list` (`✓ enabled`) + Level 5 fixture MCP |
| **Pi** | `1.11.0` | `~/.pi/agent/mcp.json` | Native (`pi mcp`) | **Level 4 verified via `pi mcp list` (`connected, 19 tools`)** |
