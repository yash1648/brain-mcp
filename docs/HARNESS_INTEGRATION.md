# Harness Integration Guide — `brain-mcp` Phase 3

## 1. Capability & Verification Matrix

| Harness | Installed Version | Effective Config | MCP Mechanism | Status | Highest Verified Level |
|---|---|---|---|---|---|
| **AGY** | `1.6.4` | `~/.gemini/settings.json` | JSON `mcpServers.brain` | `native` | Level 5 (on temp fixture: config, install, MCP init, tools/list 12, `brain_health`) |
| **Claude Code** | `2.1.358` | `~/.claude.json` | JSON `mcpServers.brain` | `native` | Level 5 (on temp fixture) |
| **Codex** | `0.180.0` | `~/.codex/config.toml` | TOML `[mcp_servers.brain]` | `native` | Level 5 (on temp fixture) |
| **OpenCode** | `v2.6.7` | `~/.config/opencode/opencode.json` | JSON `mcp.brain` (`type: "local"`) | `native` | Level 5 (on temp fixture) |
| **Hermes** | `v0.21.1` | `~/.hermes/config.yaml` | YAML `mcp_servers.brain` | `native` | Level 5 (on temp fixture) |
| **Pi** | `1.12.0` | `~/.pi/agent/mcp.json` | `pi mcp` / extension + CLI fallback | `adapter` + `cli-fallback` | Level 5 (on temp fixture; `system-owned directories` untouched) |

> Live user harness configurations were **not** modified during Phase 3 because explicit live-configuration authorization was not granted. Use `brain harness plan --all` and `brain harness install <name> --confirm` when ready.

## 2. Lifecycle Hook & Instruction Matrix

| Harness | SessionStart Hook | PreCompact / Shutdown Hook | Managed Instruction File |
|---|---|---|---|
| **AGY** | CLI/MCP fallback | CLI/MCP fallback / Unsupported | `~/.gemini/GEMINI.md` |
| **Claude Code** | Native (`~/.claude/settings.json`, non-blocking `BRAIN_HOOK_ACTIVE=1`) | Unverified | `~/.claude/CLAUDE.md` |
| **Codex** | Native (`~/.codex/hooks.json`, non-blocking `BRAIN_HOOK_ACTIVE=1`) | Unsupported | `~/.codex/AGENTS.md` |
| **OpenCode** | CLI/MCP fallback | CLI/MCP fallback / Unsupported | `~/.config/opencode/AGENTS.md` |
| **Hermes** | CLI/MCP fallback | CLI/MCP fallback / Unsupported | `~/.hermes/SOUL.md` |
| **Pi** | CLI/MCP fallback | CLI/MCP fallback / Unsupported | `~/.pi/agent/AGENTS.md` |

## 3. Memory Authority & De-duplication

- **Authoritative shared memory**: `~/Documents/Brain` (Obsidian Markdown vault).
- **Harness-local state**: Session transcripts, OAuth credentials, and harness-specific plugins remain local to each harness (`~/.gemini`, `~/.claude`, `~/.codex`, `~/.config/opencode`, `~/.hermes`, `~/.pi`) and are never scraped or migrated.
- **No circular ingestion**: `brain-mcp` only indexes Markdown inside `~/Documents/Brain` and excludes `.obsidian`, `.second-brain-mcp`, `.brain`, and secret files.
