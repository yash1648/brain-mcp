# Hermes Harness Setup Guide

- **Tested / Verified Version**: Hermes (`hermes` CLI)
- **Prerequisites**: `brain` installed (`~/.local/bin/brain`), vault initialized (`brain init && brain index`).

## Configuration & File Locations

| Artifact | Path | Mechanism |
|---|---|---|
| **MCP Config** | `~/.hermes/config.yaml` | Native `mcp_servers.brain` YAML entry |
| **Lifecycle Instructions** | `~/.hermes/SOUL.md` | Managed `<!-- BEGIN BRAIN LIFECYCLE -->` block |
| **Skill Discovery Root** | `~/.hermes/skills` | Native `SKILL.md` discovery |
| **SessionStart / PreCompact** | — | Explicit CLI/MCP fallback (`brain_session_start`, `brain_context`) |

## Automatic Registration

```bash
brain harness plan hermes
brain harness install hermes --confirm
```

## Manual Registration (`~/.hermes/config.yaml`)

```yaml
mcp_servers:
  brain:
    command: "/path/to/.local/bin/brain"
    args:
      - "serve"
      - "--vault"
      - "/path/to/Documents/Brain"
      - "--read-only"
      - "--profile"
      - "development"
```

## Skill Installation

```bash
brain skills discover --root ./skills
brain skills sync --target hermes --target-root ~/.hermes/skills --skill brain-mcp --confirm
```

## Startup Behavior, Capabilities & Read-Only Default

- Registers with `--read-only --profile development` (`22` tools).
- Hermes uses `SOUL.md` instruction discovery and explicit CLI/MCP calls for session start and checkpointing.
- **Authorized write workflow (opt-in)**: `brain harness install hermes --write-enabled --confirm` enables `--capability candidate-memory-write`.

## Verification

```bash
brain doctor
brain harness test hermes
```

## Troubleshooting & Rollback

```bash
brain harness uninstall hermes --confirm
```

Backups of prior `~/.hermes/config.yaml` and `~/.hermes/SOUL.md` are stored under `$XDG_STATE_HOME/brain-mcp/vaults/<vault_key>/harness-backups/hermes/`.
