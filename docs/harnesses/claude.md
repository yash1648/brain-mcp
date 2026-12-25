# Claude Code Harness Setup Guide

- **Tested / Verified Version**: Claude Code (`claude` `2.x`)
- **Prerequisites**: `brain` installed (`~/.local/bin/brain`), vault initialized (`brain init && brain index`).

## Configuration & File Locations

| Artifact | Path | Mechanism |
|---|---|---|
| **MCP Config** | `~/.claude.json` | Native `mcpServers.brain` JSON entry |
| **SessionStart Hook** | `~/.claude/settings.json` | Native `hooks.SessionStart` running `brain --read-only context --startup` |
| **Lifecycle Instructions** | `~/.claude/CLAUDE.md` | Managed `<!-- BEGIN BRAIN LIFECYCLE -->` block |
| **Skill Discovery Root** | `~/.claude/skills` | Native `SKILL.md` discovery |

## Automatic Registration

```bash
brain harness plan claude
brain harness install claude --confirm
```

## Manual Registration (`~/.claude.json`)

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
brain skills sync --target claude-code --target-root ~/.claude/skills --skill brain-mcp --confirm
```

## Startup Behavior, Capabilities & Read-Only Default

- Registers with `--read-only --profile development` (`22` tools).
- **Verified native `SessionStart` hook**: `~/.claude/settings.json` injects compact startup context (`<= 700` tokens, `<= 3000` chars) in read-only mode at session start. Pre-compact and shutdown hooks remain unverified/manual.
- **Authorized write workflow (opt-in)**: `brain harness install claude --write-enabled --confirm` enables `--capability candidate-memory-write`.

## Verification

```bash
brain doctor
brain harness test claude
```

## Troubleshooting & Rollback

```bash
brain harness uninstall claude --confirm
```

Existing unrelated MCP servers, hooks, and `CLAUDE.md` content are preserved; backups live under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/harness-backups/claude/`.
