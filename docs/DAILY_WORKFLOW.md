# Daily Workflow (`docs/DAILY_WORKFLOW.md`)

1. Start your harness (`--read-only` MCP registered by default, recommended `--profile core` for lowest schema overhead).
2. Retrieve startup context (`brain_context` or `brain context`).
3. Claim or inspect active tasks (`brain task list`, `brain task claim`).
4. Save periodic checkpoints (`brain checkpoint`).
5. Submit observations as candidates (`brain learn submit`), review and promote only after verification.
6. Run `brain backup` regularly to snapshot both Markdown and operational state (`ops/`, `checkpoints/`, `learning/`, `skills_state/`, `skill_sync_manifests/`).
