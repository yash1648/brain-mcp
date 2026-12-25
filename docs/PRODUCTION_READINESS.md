# Production Readiness (`docs/PRODUCTION_READINESS.md`)

**Status**: Ready for local single-user production use (`--read-only` MCP default across all 6 harnesses).

## Verified Controls
- 7/7 Phase 7 audit findings resolved (`docs/AUDIT_PHASE7.md`).
- Full operational + canonical backup/restore verified in isolated DR tests.
- INT8 semantic search (`Xenova/bge-small-en-v1.5-int8`) verified on live vault (`334` chunks in `58.78s`, incremental `0.55s` / `0` re-embedded, `579.23 MB` indexing peak RSS, `124.93 MB` query/eval peak RSS).
- MCP schema profiles (`full` 3,341 est tokens -> `core` 1,156 est tokens / `skills` 712 est tokens).
- `cargo fmt`, `cargo clippy -D warnings` (default & `--all-features`), `cargo test` (default & `--all-features`), `cargo audit` (0 vulnerabilities), `cargo deny check advisories licenses`, and `obsidian-health.sh` all passing.

## Known Operational Notes
- OpenCode `opencode serve --service` (background service) was left running to avoid interrupting active work; restart when idle to load the updated `~/.local/bin/brain`.
- Native paid-inference roundtrips across external harness CLIs were not invoked automatically without separate quota authorization.
