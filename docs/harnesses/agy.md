# AGY Harness Setup Guide

- **Tested / Verified Version**: AGY (`agy` CLI)
- **Prerequisites**: `brain` installed (`~/.local/bin/brain`), vault initialized (`brain init && brain index`).

## Configuration & File Locations

| Artifact | Path | Mechanism |
|---|---|---|
| **MCP Config** | `~/.gemini/settings.json` | Native `mcpServers.brain` JSON entry |
| **Lifecycle Instructions** | `~/.gemini/GEMINI.md` | Managed `<!-- BEGIN BRAIN LIFECYCLE -->` block |
| **Skill Discovery Root** | `~/.gemini/antigravity-cli/skills` (also `~/.gemini/config/skills`, `~/.agents/skills`) | Native `SKILL.md` discovery |
| **SessionStart / PreCompact** | — | Explicit CLI/MCP fallback (`brain_session_start`, `brain_context`) |

## Automatic Registration

```bash
# Preview changes without modifying disk
brain harness plan agy

# Apply read-only MCP registration + GEMINI.md lifecycle block
brain harness install agy --confirm
```

## Manual Registration (`~/.gemini/settings.json`)

```json
{
  "mcpServers": {
    "brain": {
      "command": "~/.local/bin/brain",
      "args": ["serve", "--vault", "~/Documents/Brain", "--read-only", "--profile", "development"]
    }
  }
}
```

*(Use absolute expanded paths in JSON config files.)*

## Skill Installation

```bash
brain skills discover --root ./skills
brain skills sync --target agy --target-root ~/.gemini/antigravity-cli/skills --skill brain-mcp --confirm
```

## Startup Behavior, Capabilities & Read-Only Default

- Registers with `--read-only --profile development` (`22` tools; `full` has `31`).
- AGY does not use a separate `SessionStart` hook file; `GEMINI.md` instructs the agent to call `brain_session_start` / `brain_context` (or `brain context --startup --read-only`) at session start.
- **Authorized write workflow (opt-in)**: `brain harness install agy --write-enabled --confirm` uses `--capability candidate-memory-write` (never `trusted-memory-write`).

## Verification

```bash
brain doctor
brain harness test agy
```

*Note: `brain harness test` validates config syntax, spawns `brain serve`, verifies MCP initialization, and reports health. Model-driven behavior depends on your live AGY session.*

## Troubleshooting & Rollback

```bash
brain harness uninstall agy --confirm
```

Backups of prior `~/.gemini/settings.json` and `~/.gemini/GEMINI.md` are stored under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/harness-backups/agy/`.
