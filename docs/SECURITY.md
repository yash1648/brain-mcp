# Security Architecture & Threat Model — `brain-mcp`

## 1. Threat Mitigations

1. **Path Traversal & Symlink Escapes**:
   - All vault relative paths are validated against `..` components, NUL bytes, and absolute prefixes.
   - `canonicalize_contained(vault_root, rel_path)` resolves symlinks and verifies `canonical_target.starts_with(&canonical_vault_root)`. For non-existent write targets, the deepest existing ancestor is canonicalized and checked.
   - Symlinks pointing outside `vault_root` are rejected during both indexing and read/write operations.

2. **Sensitive File Exclusion**:
   - Default exclusion patterns skip `.git`, `.obsidian`, `.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa*`, `id_ed25519*`, `*credentials*`, `*secret*`, `*oauth*`, `auth.json`, `.second-brain-mcp`, and configurable user exclusions.
   - Files exceeding `max_file_bytes` (default 2 MiB) are skipped to prevent memory exhaustion.

3. **Prompt Injection Defense**:
   - Retrieved notes are untrusted data. `brain_context` and `brain_search` wrap retrieved content in explicit boundary markers (`<untrusted_memory source="..." status="...">...</untrusted_memory>`) and strip/neutralize control sequences.
   - Neither CLI nor MCP ever executes shell commands or code blocks found in notes.

4. **Unauthorized Modification & Read-Only Mode**:
   - `brain serve --read-only` and CLI `--read-only` reject all mutating operations (`remember`, `update`, `checkpoint`, `restore`) before touching disk or SQLite.
   - Unverified agent observations default to `VerificationStatus::Unverified` and are never auto-promoted to `Verified`.

5. **SQL Injection**:
   - All SQLite queries use parameterized `rusqlite::params![]` bindings.
   - FTS5 user queries are tokenized/escaped into safe phrase/term queries so malformed syntax (unmatched quotes, `NEAR/`, column prefixes) cannot cause FTS5 parse errors or injection.

6. **Git Remote Credential Redaction**:
   - `project` detector strips `user:password@` or `token@` from Git remote URLs before storing or returning project metadata.

7. **Safe Backup & Restore**:
   - Backups include a BLAKE3 manifest (`manifest.json`).
   - Restore validates every archive/manifest path for traversal/symlink escape, verifies BLAKE3 checksums before writing, supports `--dry-run`, and requires explicit `--confirm` to mutate a target vault.

8. **Bounded Inputs & Outputs**:
   - Search `limit` capped (default 10, max 50).
   - Context budget capped (default 2,000 estimated tokens, max 16,000).
   - MCP response payloads bounded to prevent context flooding.

## 2. Residual Limitations

- Local processes running as the same OS UID can still read/modify files in `~/Documents/Brain` directly via the OS filesystem; `brain-mcp` enforces containment and optimistic concurrency within its own API/CLI boundary, not OS-level MAC/SELinux isolation.
- Token counts are character-based estimates (`bytes / 4` or `chars / 4`), not exact tokenizer counts for every model.
- Prompt injection mitigation relies on structural separation and explicit untrusted-data framing; downstream LLM harnesses must still respect system/data boundaries.
