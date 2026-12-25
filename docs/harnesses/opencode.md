# OpenCode Harness Setup Guide

- **Tested / Verified Version**: OpenCode (`v2.6.7`)
- **Prerequisites**: `brain` installed (`~/.local/bin/brain`), vault initialized (`brain init && brain index`).

## Configuration & File Locations

| Artifact | Path | Mechanism |
|---|---|---|
| **MCP Config** | `~/.config/opencode/opencode.json` | Native `mcp.brain` (`"type": "local"`) JSON entry |
| **Lifecycle Instructions** | `~/.config/opencode/AGENTS.md` | Managed `<!-- BEGIN BRAIN LIFECYCLE -->` block |
| **Skill Discovery Root** | `~/.config/opencode/skills` | Native `SKILL.md` discovery |
| **SessionStart / PreCompact** | — | Explicit CLI/MCP fallback (`brain_session_start`, `brain_context`) |

## Automatic Registration

```bash
brain harness plan opencode
brain harness install opencode --confirm
```

> If `opencode serve` is running as a background service, restart it when idle so existing sessions pick up the updated config.

## Manual Registration (`~/.config/opencode/opencode.json`)

```json
{
  "mcp": {
    "brain": {
      "type": "local",
      "command": [
        "/path/to/.local/bin/brain",
        "serve",
        "--vault",
        "/path/to/Documents/Brain",
        "--read-only",
        "--profile",
        "development"
      ],
      "enabled": true
    }
  }
}
```

## Skill Installation

```bash
brain skills discover --root ./skills
brain skills sync --target opencode --target-root ~/.config/opencode/skills --skill brain-mcp --confirm
```

## Startup Behavior, Capabilities & Read-Only Default

- Registers with `--read-only --profile development` (`22` tools).
- OpenCode uses `AGENTS.md` instruction discovery and explicit CLI/MCP calls for session start and checkpointing.
- **Authorized write workflow (opt-in)**: `brain harness install opencode --write-enabled --confirm` enables `--capability candidate-memory-write`.

## Verification

```bash
brain doctor
brain harness test opencode
```

## Troubleshooting & Rollback

```bash
brain harness uninstall opencode --confirm
```

Backups of prior `~/.config/opencode/opencode.json` and `~/.config/opencode/AGENTS.md` are stored under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/harness-backups/opencode/`.
