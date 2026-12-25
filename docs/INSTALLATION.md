# Installation & Upgrade Guide — `brain-mcp`

## 1. Build Options

- **Lexical-only (default, recommended)**:
  ```bash
  cargo build --release --locked
  ```
  Produces `./target/release/brain` (`~3.5 ms` startup, `~14.6 MB` RSS, zero ML runtime dependencies).

- **Semantic-enabled (opt-in ONNX)**:
  ```bash
  cargo build --release --locked --features semantic
  ```
  Enables local `fastembed` (`BAAI/bge-small-en-v1.5`) support. Model weights are only downloaded when explicitly authorized via `brain models install --confirm`.

## 2. Stable User-Local Executable (`~/.local/bin/brain`)

- Inspect target: `brain self-bin status`
- Dry-run install: `brain self-bin install --dry-run`
- Install / atomic upgrade (refuses to overwrite unrelated `brain` binaries): `brain self-bin install --confirm`
- Rollback to previous version: `brain self-bin rollback --confirm`

## 3. Harness Registration

```bash
brain harness list
brain harness plan --all
brain harness install <name> --confirm          # read-only MCP by default
brain harness install <name> --write-enabled --confirm
brain harness test --all
```
