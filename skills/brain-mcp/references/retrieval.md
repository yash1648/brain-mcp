# Retrieval & Context Budgets

## Tools

- `brain_project`: Detect the current project identity (`project_id`, root, remote) from the server's pinned working directory.
- `brain_context`: Assemble token-budgeted context (`objective`, `query`, `max_tokens`, `profile`: `coding | debugging | planning | review | security | architecture`).
- `brain_search`: Search notes (`query`, optional `project_id`, `memory_type`, `tag`, `verification_status`, `after`, `before`, `exact_phrase`, `limit`, `mode`: `auto | lexical | semantic | hybrid | graph`, `explain`).
- `brain_recall`: Read a specific note by `path_or_id`.
- `brain_related` / `brain_explain`: Traverse wikilinks and explicit relationships or inspect ranking signals.

## Token Discipline

- Use `max_tokens: 700` for startup context and `max_tokens: 2000` (default) for deep task context.
- Filter by `project_id` and `memory_type` (`decision`, `procedural`, `project`, `semantic`, `episodic`, `working`) before increasing `limit`.
- If `semantic` or `hybrid` mode is unavailable (Core edition or no installed model), Brain MCP automatically falls back to lexical FTS5 search.
