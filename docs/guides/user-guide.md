# Brain MCP User Guide

Practical, executable workflows for daily use. Every command below works with the default **Core** edition unless marked `(Semantic)`.

---

## 1. First Five Minutes

```bash
brain init                        # Initialize vault (~/.local/state/brain-mcp + ~/Documents/Brain)
brain index                       # Build SQLite FTS5 & graph index
brain doctor                      # Inspect vault, index, and 6 harnesses
brain search "onboarding"         # Run your first lexical query
brain context --startup           # Preview compact startup context (<= 700 tokens)
```

## 2. Fresh Vault vs. Existing Obsidian / Markdown Vault

- **Fresh standalone vault**: Run `brain init`. If `~/Documents/Brain` does not exist or has no `.md` files, `brain init` creates it with a single `Welcome.md` starter note. Repeating `brain init` never overwrites existing notes.
- **Custom vault location**: Pass `--vault /path/to/notes` or set `export BRAIN_VAULT=/path/to/notes`.
- **Existing Obsidian vault**: Point `--vault` (or `BRAIN_VAULT`) at your existing Obsidian vault, then run `brain init && brain index`. Brain MCP never writes SQLite files inside your vault and leaves Obsidian `.obsidian/` settings untouched.

## 3. Memory Types & Metadata

Notes are plain Markdown with optional YAML frontmatter (`brain remember` writes this automatically):

- `memory_type`: `working` | `semantic` (default) | `episodic` | `procedural` | `project` | `decision`
- `scope`: `global` | `project` | `session` | `legacy`
- `verification_status`: `verified` | `observed` | `assumption` | `unverified`

```bash
brain remember \
  --path "Decisions/api-versioning.md" \
  --title "Use URI path versioning" \
  --memory-type decision \
  --scope project \
  --tag api \
  --content "Prefix public REST routes with /v1/."
```

## 4. Project-Scoped Knowledge

Brain MCP detects the current project from `--cwd` (Git root + sanitized remote URL, or directory fallback):

```bash
brain search "versioning" --project <project_id>
brain context --objective "add v1 endpoint" --max-tokens 1500
```

## 5. Lexical, Semantic & Hybrid Search

```bash
# Lexical FTS5 (default in Core)
brain search "connection pool" --mode lexical --limit 5

# Exact phrase & tag filter
brain search "timeout" --exact --tag reliability

# Semantic / Hybrid (Semantic edition + installed model; Core falls back to lexical)
brain search "how we handle retries" --mode hybrid --explain
```

## 6. Context Profiles & Token Budgets

`brain context` assembles project-scoped + global notes within a strict token budget (`--max-tokens`, default `2000`, max `16000`):

```bash
brain context --startup                           # <= 700 tokens, <= 3000 chars
brain context --objective "fix panic" --profile debugging --max-tokens 1200
```

Available context profiles: `coding`, `debugging`, `planning`, `review`, `security`, `architecture`.

## 7. Task Registry & Cooperative Leases

Tasks are stored atomically in `$XDG_STATE_HOME/brain-mcp/vaults/<key>/ops/tasks/` with monotonic `ownership_generation` fencing tokens:

```bash
brain task create --title "Harden auth" --objective "Add rate limit"
brain tasks
brain task claim <task_id> --harness claude --session s1
brain task update <task_id> --generation 1 --revision 1 --status in_progress --summary "Added limiter"
```

## 8. Session Management, Checkpoints & Cross-Harness Handovers

```bash
# Start / inspect sessions
brain session start --harness claude
brain session list

# Save an atomic checkpoint and resume with live Git drift detection
brain checkpoint --harness claude --session <session_id> --objective "Implement rate limiter" --next "Add tests"
brain resume --session <session_id>

# Hand off from Claude Code to Codex
brain handoff create --from claude --to codex --task <task_id>
brain handoff accept <handover_id> --harness codex --session <session_id> --acceptance-token <hot_token>
```

## 9. Evidence-Controlled Learning

Agents cannot auto-promote unverified notes. Candidates require evidence and explicit review:

```bash
brain learn submit --title "Run all-features tests" --claim "Always run cargo test --all-features before release" --harness claude --ref "cargo test --all-features"
brain learn list
brain learn review --id <candidate_id> --decision verify --confirm
brain learn promote --id <candidate_id> --confirm
```

## 10. Universal Skills & Advisory Workflows

```bash
brain skills discover                             # Scan all 6 harness skill roots
brain skills list
brain skills inspect brain-mcp
brain skills sync --target claude --target-root ~/.claude/skills --skill brain-mcp --dry-run
brain workflows list
```

## 11. Automatic Maintenance (Opt-In)

```bash
brain maintenance status
brain maintenance plan --daily
brain maintenance run --daily
brain maintenance schedule --confirm              # Opt-in systemd user timers
brain maintenance disable --confirm               # Disable user timers
```

## 12. Backup, Recovery & Migration

```bash
# Create & verify a BLAKE3-manifested backup (vault + operational state)
brain backup
brain backup --verify ~/.local/state/brain-mcp/backups/<backup_id>

# Dry-run restore (safe) vs. confirmed restore
brain restore --from ~/.local/state/brain-mcp/backups/<backup_id> --dry-run
brain restore --from ~/.local/state/brain-mcp/backups/<backup_id> --target /tmp/restored-vault --confirm
```

To migrate from an existing Second Brain folder, point `--vault /path/to/old-brain` and run `brain init && brain index`. Legacy notes without YAML frontmatter are automatically indexed with `scope: legacy`.

## 13. Privacy & Authorization

- Harnesses default to `--read-only`.
- Ordinary write-enabled sessions should use `--capability operational-write` or `candidate-memory-write`.
- See [SECURITY.md](../../SECURITY.md) and [PRIVACY.md](../PRIVACY.md).

## 14. Troubleshooting

- **`database does not exist yet in read-only mode`**: Run `brain index` once without `--read-only`.
- **Harness config conflict**: Run `brain doctor` and `brain harness plan <name>` to inspect diffs before applying `--confirm`.
- **Stale generation error on task update**: Re-read the task with `brain task status <task_id>` to get the current `ownership_generation` and `revision`.
