# Operational Rollout (`docs/OPERATIONAL_ROLLOUT.md`)

## Six-Harness Status
All six harnesses (`agy`, `claude`, `codex`, `opencode`, `hermes`, `pi`) are configured with `~/.local/bin/brain serve --vault ~/Documents/Brain --read-only --profile development` (`0` conflicts). Lifecycle integration (`brain harness install --all --confirm`, read-only): managed instruction block in each native instruction file (Hermes: `SOUL.md`); verified read-only `SessionStart` hooks for Claude and Codex only; other harnesses use instruction discovery + explicit CLI/MCP fallback. Backups: `~/.local/state/brain-mcp/vaults/<vault-key>/harness-backups/<harness>/`.

## OpenCode Restart Note
`opencode serve --service` (background service) has active MCP children (`15540`, `15542`, `15543`) and was left running to avoid interrupting active work. When idle:
```bash
systemctl --user restart opencode   # or restart your opencode serve --service unit
opencode mcp list
```

## Profile & Capability Rollout
- Default registered mode: `--read-only` (`CapabilityScope::Read`).
- Recommended daily development profile: `--profile core` (9 tools) or `--profile development` (22 tools; full profile 31) for task/handover continuity.
- Write-enabled adapter registrations use `--capability candidate-memory-write` only.
- Never grant ordinary harness sessions `trusted-memory-write` or `administration`.

## Authorization Scope Binding
- Mutating MCP tools resolve the pinned project from the server process working directory; caller-provided `cwd` and `project_id` values must match it. HOME/root/ancestor-pinned servers cannot mutate.
- Sessions are server-issued (`brain_session_start` → `sbt_…` token, BLAKE3 hash stored); checkpoints/tasks/handoffs/candidates must present the matching bound session id+token+harness. Caller-supplied identity alone is not authorization.
- Handover acceptance additionally requires the server-issued `hot_…` acceptance token (hash stored) from the target harness's own bound session; double acceptance and stale-generation/non-owner updates are fenced.
- Task, handover and candidate operations verify the referenced record belongs to the pinned project and the bound session owns it where applicable.
- Learning candidates are restricted to project scope; global scope requires `administration` capability. Storage-level capability enforcement backs the MCP boundary.
- Same-OS-UID processes can still read/write state; this binding protects the MCP tool boundary only.
