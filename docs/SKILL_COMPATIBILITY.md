# Skill Compatibility Matrix

`evaluate_skill_compatibility` classifies each skill per target harness (`agy`, `claude-code`, `codex`, `opencode`, `hermes`, `pi`):

- `native`: Harness is in `compatible_harnesses`.
- `portable`: Markdown `SKILL.md` (`Portable` / `InstructionOnly`) without unverified executable scripts.
- `adapter_required`: Non-native skill requiring format translation.
- `blocked`: `Executable` skill with `SkillTrust::Unverified` (requires explicit `brain skills approve --confirm`).
- `unsupported`: Marked `Unsupported` or `HarnessExtension` from a different origin harness.
