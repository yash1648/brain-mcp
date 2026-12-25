# Pi Harness Setup Guide

- **Tested / Verified Version**: Pi (`1.11.0`)
- **Prerequisites**: `brain` installed (`~/.local/bin/brain`), vault initialized (`brain init && brain index`).

## Configuration & File Locations

| Artifact | Path | Mechanism |
|---|---|---|
| **MCP Config** | `~/.pi/agent/mcp.json` | Native `mcpServers.brain` JSON entry (or `pi mcp add`) |
| **Lifecycle Instructions** | `~/.pi/agent/AGENTS.md` | Managed `<!-- BEGIN BRAIN LIFECYCLE -->` block |
| **Skill Discovery Root** | `~/.pi/agent/skills` | Native `SKILL.md` discovery |
| **SessionStart / PreCompact** | — | Explicit CLI/MCP fallback (`brain_session_start`, `brain_context`) |

## Automatic Registration

```bash
brain harness plan pi
brain harness install pi --confirm
```

*(System-owned Pi extensions outside `~/.pi/agent/` are never modified.)*

## Manual Registration (`~/.pi/agent/mcp.json` or `pi mcp`)

```bash
pi mcp add brain -- ~/.local/bin/brain serve --vault ~/Documents/Brain --read-only --profile development
```

Or in `~/.pi/agent/mcp.json`:

```json
{
  "mcpServers": {
    "brain": {
      "command": "/path/to/.local/bin/brain",
      "args": ["serve", "--vault", "/path/to/Documents/Brain", "--read-only", "--profile", "development"]
    }
  }
}
```

## Skill Installation

```bash
brain skills discover --root ./skills
brain skills sync --target pi --target-root ~/.pi/agent/skills --skill brain-mcp --confirm
```

## Startup Behavior, Capabilities & Read-Only Default

- Registers with `--read-only --profile development` (`22` tools).
- Pi uses `AGENTS.md` instruction discovery and explicit CLI/MCP calls for session start and checkpointing.
- **Authorized write workflow (opt-in)**: `brain harness install pi --write-enabled --confirm` enables `--capability candidate-memory-write`.

## Verification

```bash
brain doctor
brain harness test pi
```

## Troubleshooting & Rollback

```bash
brain harness uninstall pi --confirm
```

Backups of prior `~/.pi/agent/mcp.json` and `~/.pi/agent/AGENTS.md` are stored under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/harness-backups/pi/`.
