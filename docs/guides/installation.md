# Installation, Upgrades & Uninstallation

Brain MCP is distributed as a single, self-contained Rust executable (`brain`) that installs per-user into `~/.local/bin/brain` (never requires `sudo` or system directories).

## Supported Platforms

| Target Triple | Status | Notes |
|---|---|---|
| `x86_64-unknown-linux-gnu` | **Supported & Verified** | Prebuilt Core and Semantic release archives |
| Other Linux / macOS / Windows | **Build from Source** | Not prebuilt or CI-verified; use `cargo build --release --locked` |

## Method 1: User-Local Installer Script (`scripts/install.sh`)

You can inspect [`scripts/install.sh`](../../scripts/install.sh) before executing it. It verifies `SHA256SUMS` before extracting, rejects archives with path traversal or symlinks, refuses to overwrite an unrelated `brain` binary, and never modifies existing knowledge vaults.

```bash
# Install Core edition from a local release directory (e.g. ./dist)
./scripts/install.sh --from-dir ./dist --edition core --yes

# Install Semantic edition from a local release directory
./scripts/install.sh --from-dir ./dist --edition semantic --yes

# Dry-run without modifying disk
./scripts/install.sh --from-dir ./dist --edition core --dry-run
```

If `~/.local/bin` is not in your `PATH`, add it to your shell profile:

```bash
export PATH="$HOME/.local/bin:$PATH"
```

## Method 2: Manual Download & Verification (No Installer Script)

```bash
# 1. Verify the release archive checksum
sha256sum -c SHA256SUMS --ignore-missing

# 2. Inspect archive contents (no unexpected paths or symlinks)
tar -tzf brain-v0.1.0-rc.6-x86_64-unknown-linux-gnu-core.tar.gz

# 3. Extract to a temporary directory and install via self-bin
mkdir -p /tmp/brain-unpack
tar -xzf brain-v0.1.0-rc.6-x86_64-unknown-linux-gnu-core.tar.gz -C /tmp/brain-unpack
/tmp/brain-unpack/brain self-bin install --confirm
rm -rf /tmp/brain-unpack
```

## Method 3: Build from Source

Requires Rust (`edition = "2024"`, tested with `rustc 1.100.1`):

```bash
# Core edition (recommended)
cargo build --release --locked
./target/release/brain self-bin install --confirm

# Semantic edition (optional local ONNX embeddings)
cargo build --release --locked --features semantic --target-dir target-semantic
./target-semantic/release/brain self-bin install --confirm
```

## Upgrades & Rollback

Every `self-bin install --confirm` atomically saves the previous `brain` executable to `$XDG_STATE_HOME/brain-mcp/bin-backup/brain.prev` before replacing `~/.local/bin/brain`.

```bash
# Check installed binary status
brain self-bin status

# Roll back to the previous Brain MCP executable
brain self-bin rollback --confirm
# Or via installer script:
./scripts/install.sh --rollback --yes
```

## Uninstallation

Removing the `brain` binary **never** deletes your Markdown vault (`~/Documents/Brain`) or XDG state (`~/.local/state/brain-mcp/`).

```bash
# Remove only the installed binary (preserves vault and state)
./scripts/install.sh --uninstall --yes
```

To also disconnect harnesses cleanly before uninstalling:

```bash
brain harness uninstall --all --confirm
```
