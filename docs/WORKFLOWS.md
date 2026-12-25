# Engineering Workflows

`brain-core::workflows::builtin_workflows()` defines 10 declarative, advisory engineering workflows:

`repo-discovery`, `feature-impl`, `debugging`, `code-review`, `security-audit`, `tdd`, `perf-opt`, `docs`, `release-prep`, `cross-harness-handover`.

- **CLI**: `brain workflows list|inspect|recommend`.
- **MCP (read-only)**: `brain_workflows`, `brain_workflow_inspect`.
- Workflows never auto-execute shell commands or launch external harnesses.
