# Threat Model (`docs/THREAT_MODEL.md`)

## Trust Boundaries
1. **Trusted local user**: Controls `~/Documents/Brain`, `~/.local/state/brain-mcp/`, and harness config files.
2. **Untrusted model/MCP requests**: Treated as untrusted input; enforced via 5-tier `CapabilityScope` (`read`, `operational-write`, `candidate-memory-write`, `trusted-memory-write`, `administration`). Live harness registrations default to `--read-only`.
3. **Untrusted external/retrieved content**: Vault Markdown, skill definitions, and repository metadata are never executed as shell commands.

## Same-User Isolation Limitation
Capability flags and `0600` file permissions enforce logical boundaries inside `brain-mcp` and against other OS users. They do **not** isolate against arbitrary processes running under the same OS UID.

## Mitigations Verified in Phase 7
- **Path traversal & symlink escape**: `validate_rel_path`, `resolve_contained_for_write`, `follow_links(false)` in vault, skill, and backup walkers.
- **Memory poisoning**: `submit_candidate` strips caller-supplied `verified_independently`, starts at `Captured` / `Low`, and rejects secret-like patterns.
- **Skill script tampering**: `content_hash` binds `SKILL.md` + sorted `script_refs`; any script change resets `SkillTrust::Unverified` and `SkillCompatibilityStatus::Blocked`.
- **Secret protection**: `contains_secret_pattern` detects `ghp_`, `gho_`, `github_pat_`, `sk-`, `AKIA`, `AIza`, `ya29.`, `PRIVATE KEY`, `xoxb-`, `xoxp-`, `password=`, `api_key=`, `secret_key=`, `aws_secret_access_key=`, `Authorization: Bearer `, and `scheme://user:pass@` URLs. Limitation: pattern-based detection cannot catch arbitrary high-entropy secrets lacking known prefixes.
