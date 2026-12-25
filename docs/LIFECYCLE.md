# Lifecycle Integration — `brain-mcp`

## Supported Lifecycle Events

| Event | Mechanism | Behavior |
|---|---|---|
| **Session Start** | `brain context --startup` (or `brain_context`) | Assembles project identity, active tasks, latest checkpoint, and verified decisions within `<= 700` tokens and `<= 2,800` chars (safe for 3,000-char hook limits). |
| **Project Detection** | `brain_project` (with `cwd`) | Detects Git root, worktree, branch, commit, dirty state; redacts credentials from remote URLs. |
| **Pre-Compaction Checkpoint** | `brain_checkpoint` / `brain checkpoint` | Atomically persists structured per-session state without scraping full transcripts. |
| **Post-Compaction Resume** | `brain_resume` / `brain resume` | Evaluates live Git commit/branch/working-tree drift and missing files without mutating the repo. |
| **Explicit Memory Write** | `brain_remember` / `brain_update` | Only available in `--write-enabled` mode; enforces optimistic revision & external-edit checks. |
