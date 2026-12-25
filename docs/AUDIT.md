# Phase 0 Audit — Second Brain & Harness Environment

Date: 2026-12-25  
Host: Omarchy / Arch Linux (`x86_64`), Rust `1.100.1`, Cargo `1.100.1`

## 1. Vault Audit (`~/Documents/Brain`)

- **Total size**: 25 MB (774 non-`.git` files; 188 `.md` files).
- **Git status**: Not a Git repository; no remote sync configured.
- **Structure**:
  - `Brain/Inbox/Instructions.md` — single source of truth for agent usage (3,846 B, 61 lines).
  - `Brain/Memory/Active-Tasks.md` — active/recent task table (12,480 B, 34 lines).
  - `Brain/Memory/Passive-Knowledge.md` — compact durable facts (1,963 B, 21 lines).
  - `Brain/Memory/Archive-Tasks-2026.md`, `Code-Patterns.md`, `Infrastructure-Reference.md`, `Project-Maps.md`.
  - Agent deep-work folders: `Brain/{Agy,Claude,Codex,Hermes,OpenCode}/`.
  - `Brain/Log.md` (agent activity), `Brain/Health.md` (automation output), `Brain/raw/` (captures).
  - Domain folders at vault root: `SIH-2026/`, `SSDCVE/`, `job-pilot/`, `verfication-engine/`, `nikita-resume.md`, `Brain.md`, `Test.md`.
  - `.obsidian/` — Obsidian config, 5 community plugins (`auto-keyword-linker`, `dataview`, `obsidian-linter`, `tag-wrangler`, `templater`), 5 templates (`Capture.md`, `Decision.md`, `Deep Work Note.md`, `Note Template.md`, `Project Note.md`).
  - Legacy SQLite index: `.second-brain-mcp/notes.db` and `Brain/.second-brain-mcp/notes.db` (`notes`, `note_tags`, `note_frontmatter` tables).
- **Markdown conventions**:
  - 10 notes have YAML frontmatter (`---\n...\n---`); 178 notes are plain Markdown without frontmatter.
  - 45 `[[wikilinks]]` and 110 inline `#tags` (including hierarchical tags like `#project/reelforge`, `#decision`).
- **Startup context size**:
  - `Active-Tasks.md` + `Passive-Knowledge.md` + `Instructions.md` = 18,289 bytes (~4,572 estimated tokens at 4 chars/token).
- **Search latency baseline**:
  - `rg -n -i "career-scout" ~/Documents/Brain`: ~31 ms wall time.
- **Health automation**:
  - `~/scripts/obsidian-health.sh` (140 lines, bash) and `~/scripts/obsidian-health.py` (285 lines, python3).
  - Manual execution only (no systemd timer or cron). Writes to `Brain/Health.md` and `Brain/Memory/.health-report.md`. Must remain functional and untouched.

## 2. Harness Audit

| Harness | Binary & Version | Primary Config Path | Dir Mode | Native MCP | Hooks / Plugins | Instruction File |
|---|---|---|---|---|---|---|
| **AGY** | `agy` 1.6.4 | `~/.gemini/settings.json` | `755` | Yes (`mcpServers`) | `BeforeTool`, `SessionStart` | `~/.gemini/GEMINI.md` |
| **Claude Code** | `claude` 2.1.358 | `~/.claude.json` & `~/.claude/settings.json` | `755` | Yes (`mcpServers`) | `SessionStart`, `PreToolUse`, plugins | `~/.claude/CLAUDE.md`, `AGENTS.md` |
| **Codex** | `codex-cli` 0.180.0 | `~/.codex/config.toml` | `755` | Yes (`[mcp_servers.*]`) | `hooks.json`, plugins | `~/.codex/AGENTS.md` |
| **OpenCode** | `opencode` v2.6.7 | `~/.config/opencode/opencode.json` | `755` | Yes (`mcp` object) | `plugin` array | `~/.config/opencode/AGENTS.md` |
| **Hermes** | `Hermes Agent` v0.21.1 | `~/.hermes/config.yaml` | `700` | Yes (`mcp_servers`) | `~/.hermes/hooks`, `plugins` | `~/.hermes/SOUL.md` |
| **Pi** | `pi` 1.11.0 | `~/.pi/agent/settings.json` | `755` | Yes (`pi mcp`, extensions) | `~/.pi/agent/extensions/` | Extension/CLI |

- **Read-only / system paths**: System-owned extension directories is system-owned read-only. Never attempt to modify `system-owned directories`.
- **Existing MCP servers**: `rust-anything` (AGY, Claude, Codex, OpenCode), `reticle` (AGY, Claude, OpenCode), `career-scout` (Claude, OpenCode), plus 10 additional servers in OpenCode (`context7`, `deepwiki`, `figma`, `playwright`, `serena`, `fetch`, `sequential-thinking`, `memory`, `skillspector`, `shadcn`).

## 3. Reference Pattern Audit (`career-scout-mcp`)

- `~/Projects/career-scout-mcp` demonstrates clean SQLite WAL + FTS5 schema versioning (`SQLITE_SCHEMA_VERSION`), atomic file writes via `tempfile` + rename, and explicit read-only vs mutating MCP tool separation.
- `~/Projects/omawall` was not present on disk.

## 4. Backup Verification

- Pre-Phase-1 backup created at `~/.local/state/brain-mcp/backups/pre-phase1-20261225/vault`.
- 956 files archived and verified against `vault.sha256` with `sha256sum -c --quiet` (exit 0).
- No credentials or secret files were copied into `brain-mcp`.
