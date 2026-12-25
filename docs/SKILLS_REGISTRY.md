# Universal Skills Registry

`brain-mcp` indexes existing harness skill roots (`~/.gemini/antigravity-cli/skills`, `~/.gemini/config/skills`, `~/.agents/skills`, `~/.claude/skills`, `~/.codex/skills`, `~/.config/opencode/skills`, `~/.hermes/skills`, `~/.pi/agent/skills`, and project-local equivalents) without moving or altering original `SKILL.md` files.

- **Canonical storage**: Original `SKILL.md` files remain authoritative.
- **Derived index**: SQLite schema v3 (`skills`, `skills_fts`, `skill_edges`, `skill_usage`) with BLAKE3 content-hash incremental updates and symlink-safe traversal (`follow_links(false)`).
- **CLI**: `brain skills discover|list|search|inspect|recommend|deps|approve|sync|rollback|stats|improve`.
- **MCP (read-only)**: `brain_skills`, `brain_skill_search`, `brain_skill_inspect`, `brain_skill_recommend`.
