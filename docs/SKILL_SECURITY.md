# Skill Security Model

1. **Static advisory scanner** (`analyze_skill_security`): flags `curl | sh`, `wget | sh`, `rm -rf /`, `sudo `, `chmod 777`, secret-like token patterns (`contains_secret_pattern`), prompt-injection markers, and bundled `scripts/` or `bin/` files.
2. **No automatic execution**: Discovered skill scripts are never executed automatically.
3. **Executable gating**: Skills with bundled scripts default to `SkillKind::Executable` + `SkillTrust::Unverified`, are excluded from `brain_skill_recommend`, and return `SkillCompatibilityStatus::Blocked` until explicitly approved via `brain skills approve <skill> --confirm`.
4. **Symlink safety**: `SkillRegistryStore::discover` uses `follow_links(false)` and skips symlinks.
