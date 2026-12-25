# Evidence Model — `brain-mcp` Phase 5

## Structured Evidence Kinds

`user_confirmation`, `file_reference`, `git_commit`, `test_result`, `command_result`, `configuration_reference`, `documentation_reference`, `checkpoint_reference`, `agent_observation`.

## Trust Rules

- Self-reported `confidence` never bypasses evidence checks.
- `agent_observation` has `verified_independently = false` and cannot satisfy promotion requirements on its own.
- External URLs are never fetched automatically; commands in evidence are never executed.
