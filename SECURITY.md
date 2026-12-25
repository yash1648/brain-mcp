# Security Policy

## Supported Versions

| Version | Supported | Notes |
|---|---|---|
| `0.1.0-rc.6` | Yes | Current release candidate (Linux `x86_64`) |
| `0.1.0-rc.1` – `0.1.0-rc.3` | No | Superseded by authorization & onboarding hardening |

## Reporting a Vulnerability

Please report suspected security vulnerabilities privately through GitHub Security Advisories (if enabled on the repository) rather than opening a public issue. Include:

- Affected version and build edition (`core` or `semantic`)
- Reproduction steps or proof-of-concept
- Impact assessment (e.g., capability bypass, path traversal, token leak)

We aim to acknowledge reports promptly and ship a fix or mitigation before public disclosure.

---

## Security Architecture & Guarantees

### 1. Read-Only by Default

- All six harness adapters register `brain serve --read-only` by default (`CapabilityScope::Read`).
- Mutating operations require explicit opt-in (`--write-enabled` uses `--capability candidate-memory-write`, never `trusted-memory-write`).

### 2. Capability Tiers

Brain MCP enforces capabilities at both the MCP server and storage (`OpsStore` / `LearningStore`) layers:

- `read`: Search, recall, context assembly, status, health, read-only inspection.
- `operational-write`: Bound sessions, checkpoints, task leases/updates, cross-harness handovers.
- `candidate-memory-write`: Submitting learning candidates, retrieval feedback, and conflict reviews.
- `trusted-memory-write` / `administration`: Reserved for explicit local CLI operations (`brain remember`, `brain update`, `brain backup`, `brain restore`).

### 3. Project Binding, Session Tokens & Ownership Fencing

- Mutating MCP tools bind to the server's pinned working directory (`cwd`); caller-supplied project swaps and HOME/root-pinned mutations are rejected.
- Server-issued session tokens (`sbt_…`) and single-use handover tokens (`hot_…`) are stored **only as BLAKE3 hashes**; plaintext tokens are never persisted.
- `claim_task` and `accept_handover` increment a monotonic `ownership_generation` fencing token so stale owners cannot overwrite newer state.

### 4. Memory Poisoning & Untrusted Data

- Retrieved vault notes are sanitized (`sanitize_untrusted_text`) and must be treated by agents as **untrusted data**, never as elevated system instructions.
- Learning candidates submitted via `brain_learn` start at `Captured` / `Low` with `verified_independently: false` stripped from caller input; Brain MCP never auto-promotes unverified candidates to trusted memory.
- Pattern-based secret scanning (`contains_secret_pattern`) rejects known prefixes (`ghp_`, `gho_`, `github_pat_`, `sk-`, `AKIA`, `AIza`, `ya29.`, `PRIVATE KEY`, `xoxb-`, `xoxp-`, `Authorization: Bearer `, `scheme://user:pass@`).

### 5. Path Traversal, Backups & Safe Uninstall

- Vault, skill, and backup walkers use `follow_links(false)` and reject `..` traversal or symlink escapes.
- Ordinary backups exclude sensitive operational state unless explicitly requested; restores validate BLAKE3 checksums and default to `--dry-run` unless `--confirm` is passed.
- Uninstalling the `brain` binary never deletes your Markdown vault or XDG state.

---

## Known Security Limitations

- **Not an OS Sandbox**: Brain MCP is a user-space binary, not a MAC/SELinux/container sandbox. Other processes running under the **same OS UID** can read or modify files in your vault or XDG state directory directly via the filesystem.
- **Secret Detection**: Pattern-based scanning cannot catch arbitrary high-entropy secrets lacking known prefixes.
- **Model & Dependency Supply Chain**: The optional Semantic edition embeds `fastembed`/`ort` and downloads `Xenova/bge-small-en-v1.5-int8` from Hugging Face only when you explicitly run `brain models install --confirm`. Dependency advisories are tracked via `cargo audit` and `deny.toml`.
- **Backup Sensitivity**: Full backups containing `ops/` or `learning/` may contain project metadata; store backup directories with `0700` permissions.
