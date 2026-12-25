# Harness Adapters

Generated proposals are inspected and emitted by `brain doctor --json` without modifying existing harness configurations or read-only system directories (such as `system-owned directories`).

- **AGY**: `~/.gemini/settings.json` (`mcpServers.brain`)
- **Claude Code**: `~/.claude.json` (`mcpServers.brain`)
- **Codex**: `~/.codex/config.toml` (`[mcp_servers.brain]`)
- **OpenCode**: `~/.config/opencode/opencode.json` (`mcp.brain`)
- **Hermes**: `~/.hermes/config.yaml` (`mcp_servers.brain`)
- **Pi**: `pi mcp add brain -- <brain> serve --vault <vault>` + CLI fallback
