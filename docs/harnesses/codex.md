# Codex Harness Setup Guide

- **Tested / Verified Version**: Codex (`codex` `0.x`)
- **Prerequisites**: `brain` installed (`~/.local/bin/brain`), vault initialized (`brain init && brain index`).

## Configuration & File Locations

| Artifact | Path | Mechanism |
|---|---|---|
| **MCP Config** | `~/.codex/config.toml` | Native `[mcp_servers.brain]` TOML table |
| **SessionStart Hook** | `~/.codex/hooks.json` | Native `hooks.SessionStart` running `brain --read-only context --startup` |
| **Lifecycle Instructions** | `~/.codex/AGENTS.md` | Managed `<!-- BEGIN BRAIN LIFECYCLE -->` block |
| **Skill Discovery Root** | `~/.codex/skills` | Native `SKILL.md` discovery |

## Automatic Registration

```bash
brain harness plan codex
brain harness install codex --confirm
```

## Manual Registration (`~/.codex/config.toml`)

```toml
[mcp_servers.brain]
command = "/path/to/.local/bin/brain"
args = ["serve", "--vault", "/path/to/Documents/Brain", "--read-only", "--profile", "development"]
```

## Skill Installation

```bash
brain skills discover --root ./skills
brain skills sync --target codex --target-root ~/.codex/skills --skill brain-mcp --confirm
```

## Startup Behavior, Capabilities & Read-Only Default

- Registers with `--read-only --profile development` (`22` tools).
- **Verified native `SessionStart` hook**: `~/.codex/hooks.json` runs `brain --read-only context --startup` on session start. Pre-compact/shutdown hooks are unsupported; use explicit `brain_checkpoint` before ending or handing off.
- **Authorized write workflow (opt-in)**: `brain harness install codex --write-enabled --confirm` enables `--capability candidate-memory-write`.

## Verification

```bash
brain doctor
brain harness test codex
```

## Troubleshooting & Rollback

```bash
brain harness uninstall codex --confirm
```

Backups of prior `~/.codex/config.toml`, `~/.codex/hooks.json`, and `~/.codex/AGENTS.md` are stored under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/harness-backups/codex/`.
