# Git-State Validation & Crash Recovery — `brain-mcp` Phase 4

## Git Drift Classification

`evaluate_git_drift` inspects live Git state without mutating the repository:
- `unchanged`: Same branch, HEAD, and working-tree fingerprint.
- `compatible`: Same branch & HEAD, working-tree status changed.
- `requires_review`: HEAD commit changed or expected files missing.
- `incompatible`: Branch diverged or merge/rebase/cherry-pick in progress.

## Recovery

- `brain session recover <id>` evaluates live Git drift against the session's recorded state.
- `brain resume` loads the latest valid checkpoint and evaluates drift without resetting, stashing, or committing user changes.
