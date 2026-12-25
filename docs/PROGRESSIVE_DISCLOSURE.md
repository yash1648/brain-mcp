# Progressive Skill Disclosure

To preserve startup context budgets:

- **Level 1 (`<= 250` estimated tokens)**: `progressive_level1_summary` lists skill names compactly and is appended to `build_context_for_project` at lowest priority (`priority: 7`) so it never displaces objective, checkpoint, active tasks, decisions, or preferences.
- **Level 2 (`<= 500` estimated tokens)**: `progressive_level2_recommendations` returns task-relevant descriptions and source paths via `brain skills recommend` / `brain_skill_recommend`.
- **Level 3**: Full instructions are loaded only on explicit `brain skills inspect <skill> --instructions` or `brain_skill_inspect(..., include_instructions=true)`.
