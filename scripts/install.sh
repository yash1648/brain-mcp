#!/usr/bin/env bash
set -euo pipefail

# Brain MCP — Portable User-Local Installer
# Inspect this script before running. Never requires root/sudo.
# Preserves existing unrelated binaries and never touches existing knowledge vaults.

VERSION="v0.2.0-rc.1"
DEFAULT_REPO="yash1648/brain-mcp"
EDITION="core"
INSTALL_DIR="${BRAIN_INSTALL_DIR:-${XDG_BIN_HOME:-$HOME/.local/bin}}"
FROM_DIR="${BRAIN_ARTIFACT_DIR:-}"
BASE_URL="${BRAIN_RELEASE_URL:-}"
DRY_RUN=0
UNATTENDED=0
ACTION="install"

usage() {
  cat <<'EOF'
Brain MCP User-Local Installer

Usage:
  install.sh [OPTIONS]

Options:
  --version <tag>       Release version tag (default: v0.2.0-rc.1)
  --edition <edition>   Edition to install: core | semantic (default: core)
  --install-dir <dir>   User-local bin directory (default: ~/.local/bin)
  --from-dir <dir>      Install from a local directory containing archive + SHA256SUMS
  --base-url <url>      Base URL hosting release archives and SHA256SUMS
  --dry-run             Show what would be done without modifying disk
  --yes                 Unattended mode (skip interactive confirmation)
  --rollback            Roll back to previous Brain MCP binary backup
  --uninstall           Remove installed Brain MCP binary (preserves vault and state)
  -h, --help            Show this help

Examples:
  ./scripts/install.sh --from-dir ./dist --edition core --yes
  ./scripts/install.sh --from-dir ./dist --edition semantic --version v0.2.0-rc.1
  ./scripts/install.sh --uninstall
EOF
}

log() { printf '[brain-install] %s\n' "$*"; }
err() { printf '[brain-install] ERROR: %s\n' "$*" >&2; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="${2:?missing value for --version}"; shift 2 ;;
    --edition) EDITION="${2:?missing value for --edition}"; shift 2 ;;
    --install-dir) INSTALL_DIR="${2:?missing value for --install-dir}"; shift 2 ;;
    --from-dir) FROM_DIR="${2:?missing value for --from-dir}"; shift 2 ;;
    --base-url) BASE_URL="${2:?missing value for --base-url}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    --yes|-y) UNATTENDED=1; shift ;;
    --rollback) ACTION="rollback"; shift ;;
    --uninstall) ACTION="uninstall"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) err "Unknown option: $1"; usage >&2; exit 2 ;;
  esac
done

if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
  err "Refusing to run as root/sudo. Brain MCP installs per-user into ~/.local/bin."
  exit 1
fi

case "$EDITION" in
  core|semantic) ;;
  *) err "Invalid edition '$EDITION'. Expected 'core' or 'semantic'."; exit 2 ;;
esac

# Reject system-managed directories
case "$INSTALL_DIR" in
  /|/bin|/bin/*|/sbin|/sbin/*|/usr|/usr/bin|/usr/sbin|/usr/local/bin|/lib*|/etc*|/opt*)
    err "Refusing to install into system-managed directory: $INSTALL_DIR"
    exit 1
    ;;
esac

TARGET_BIN="$INSTALL_DIR/brain"
STATE_ROOT="${XDG_STATE_HOME:-$HOME/.local/state}/brain-mcp"
BACKUP_BIN="$STATE_ROOT/bin-backup/brain.prev"

detect_target_triple() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${os}:${arch}" in
    Linux:x86_64|Linux:amd64)
      printf 'x86_64-unknown-linux-gnu'
      ;;
    *)
      err "Unsupported platform: ${os} (${arch}). Currently supported: Linux x86_64 (x86_64-unknown-linux-gnu)."
      err "You can build from source on other platforms with: cargo build --release --locked"
      exit 1
      ;;
  esac
}

is_brain_mcp_binary() {
  local bin="$1"
  [[ -x "$bin" ]] || return 1
  local out
  out="$("$bin" --version 2>/dev/null || true)"
  [[ "$out" == brain\ * ]]
}

confirm_action() {
  local prompt="$1"
  if [[ "$UNATTENDED" -eq 1 || "$DRY_RUN" -eq 1 ]]; then
    return 0
  fi
  if [[ ! -t 0 ]]; then
    err "Non-interactive shell detected. Pass --yes to confirm."
    exit 1
  fi
  printf '%s [y/N] ' "$prompt"
  local reply
  read -r reply
  [[ "$reply" =~ ^[Yy]$ ]]
}

if [[ "$ACTION" == "uninstall" ]]; then
  if [[ ! -e "$TARGET_BIN" ]]; then
    log "Brain MCP is not installed at $TARGET_BIN (nothing to remove)."
    exit 0
  fi
  if ! is_brain_mcp_binary "$TARGET_BIN"; then
    err "Refusing to remove $TARGET_BIN: it does not appear to be a Brain MCP executable."
    exit 1
  fi
  if ! confirm_action "Remove $TARGET_BIN? (Your knowledge vault and state will be preserved.)"; then
    log "Uninstall cancelled."
    exit 0
  fi
  if [[ "$DRY_RUN" -eq 1 ]]; then
    log "Dry run: would remove $TARGET_BIN (vault and state preserved)."
    exit 0
  fi
  rm -f -- "$TARGET_BIN"
  log "Removed $TARGET_BIN. Your Markdown vault and XDG state were preserved."
  exit 0
fi

if [[ "$ACTION" == "rollback" ]]; then
  if [[ ! -f "$BACKUP_BIN" ]]; then
    err "No rollback backup found at $BACKUP_BIN."
    exit 1
  fi
  if [[ -e "$TARGET_BIN" ]] && ! is_brain_mcp_binary "$TARGET_BIN"; then
    err "Refusing to overwrite unrelated executable at $TARGET_BIN."
    exit 1
  fi
  if ! confirm_action "Roll back $TARGET_BIN from $BACKUP_BIN?"; then
    log "Rollback cancelled."
    exit 0
  fi
  if [[ "$DRY_RUN" -eq 1 ]]; then
    log "Dry run: would restore $BACKUP_BIN -> $TARGET_BIN"
    exit 0
  fi
  mkdir -p -- "$INSTALL_DIR"
  local_tmp="$INSTALL_DIR/.brain.rollback.$$"
  cp -- "$BACKUP_BIN" "$local_tmp"
  chmod 0755 "$local_tmp"
  "$local_tmp" --version >/dev/null
  mv -f -- "$local_tmp" "$TARGET_BIN"
  log "Rolled back $TARGET_BIN ($("$TARGET_BIN" --version))"
  exit 0
fi

TARGET_TRIPLE="$(detect_target_triple)"
ARCHIVE_NAME="brain-${VERSION}-${TARGET_TRIPLE}-${EDITION}.tar.gz"

if [[ -z "$FROM_DIR" && -z "$BASE_URL" ]]; then
  if [[ -f "./dist/${ARCHIVE_NAME}" && -f "./dist/SHA256SUMS" ]]; then
    FROM_DIR="./dist"
  else
    BASE_URL="https://github.com/${DEFAULT_REPO}/releases/download/${VERSION}"
  fi
fi

if [[ -e "$TARGET_BIN" ]] && ! is_brain_mcp_binary "$TARGET_BIN"; then
  err "Refusing to overwrite unrelated executable at $TARGET_BIN."
  exit 1
fi

TMPDIR_WORK="$(mktemp -d)"
cleanup() { rm -rf -- "$TMPDIR_WORK"; }
trap cleanup EXIT

ARCHIVE_PATH="$TMPDIR_WORK/$ARCHIVE_NAME"
SUMS_PATH="$TMPDIR_WORK/SHA256SUMS"

if [[ -n "$FROM_DIR" ]]; then
  if [[ ! -f "$FROM_DIR/$ARCHIVE_NAME" ]]; then
    err "Archive not found: $FROM_DIR/$ARCHIVE_NAME"
    exit 1
  fi
  if [[ ! -f "$FROM_DIR/SHA256SUMS" ]]; then
    err "Checksum file not found: $FROM_DIR/SHA256SUMS"
    exit 1
  fi
  cp -- "$FROM_DIR/$ARCHIVE_NAME" "$ARCHIVE_PATH"
  cp -- "$FROM_DIR/SHA256SUMS" "$SUMS_PATH"
else
  command -v curl >/dev/null 2>&1 || { err "curl is required for remote downloads."; exit 1; }
  BASE_URL="${BASE_URL%/}"
  log "Downloading $ARCHIVE_NAME and SHA256SUMS..."
  curl -fsSL --proto '=https' --tlsv1.2 -o "$ARCHIVE_PATH" "$BASE_URL/$ARCHIVE_NAME"
  curl -fsSL --proto '=https' --tlsv1.2 -o "$SUMS_PATH" "$BASE_URL/SHA256SUMS"
fi

# Verify SHA-256 checksum of the exact selected archive before inspecting or extracting
EXPECTED_LINE="$(grep -E "[[:space:]](\./)?${ARCHIVE_NAME}\$" "$SUMS_PATH" | head -n 1 || true)"
if [[ -z "$EXPECTED_LINE" ]]; then
  err "No checksum entry found for $ARCHIVE_NAME in SHA256SUMS."
  exit 1
fi
EXPECTED_HASH="${EXPECTED_LINE%%[[:space:]]*}"
if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL_HASH="$(sha256sum "$ARCHIVE_PATH" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL_HASH="$(shasum -a 256 "$ARCHIVE_PATH" | awk '{print $1}')"
else
  err "Neither sha256sum nor shasum is available to verify archive integrity."
  exit 1
fi

if [[ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]]; then
  err "Checksum verification failed for $ARCHIVE_NAME!"
  err "Expected: $EXPECTED_HASH"
  err "Actual:   $ACTUAL_HASH"
  exit 1
fi
log "Checksum verified ($ACTUAL_HASH)."

# Reject malformed or unsafe archives (path traversal, absolute paths, symlinks/hardlinks)
if ! TAR_LIST="$(tar -tzf "$ARCHIVE_PATH" 2>/dev/null)"; then
  err "Malformed tar.gz archive: $ARCHIVE_NAME"
  exit 1
fi
if printf '%s\n' "$TAR_LIST" | grep -qE '(^/|^\.\./|/\.\./|/\.\.$)'; then
  err "Unsafe archive rejected (absolute path or path traversal detected)."
  exit 1
fi
if tar -tvzf "$ARCHIVE_PATH" | grep -qE '^[lh]'; then
  err "Unsafe archive rejected (symlinks or hardlinks are not allowed)."
  exit 1
fi

EXTRACT_DIR="$TMPDIR_WORK/extracted"
mkdir -p -- "$EXTRACT_DIR"
tar -xzf "$ARCHIVE_PATH" -C "$EXTRACT_DIR"

EXTRACTED_BIN="$EXTRACT_DIR/brain"
if [[ ! -f "$EXTRACTED_BIN" ]]; then
  err "Archive $ARCHIVE_NAME did not contain expected 'brain' binary."
  exit 1
fi
chmod 0755 "$EXTRACTED_BIN"

if [[ "$DRY_RUN" -eq 1 ]]; then
  log "Dry run: would install $ARCHIVE_NAME ($EDITION) to $TARGET_BIN"
  exit 0
fi

if ! confirm_action "Install Brain MCP ($VERSION, $EDITION) to $TARGET_BIN?"; then
  log "Installation cancelled."
  exit 0
fi

"$EXTRACTED_BIN" self-bin install --target "$TARGET_BIN" --confirm >/dev/null
INSTALLED_VER="$("$TARGET_BIN" --version)"
log "Installed $INSTALLED_VER ($EDITION) at $TARGET_BIN"

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    log "NOTE: $INSTALL_DIR is not in your PATH."
    log "Add it to your shell profile:  export PATH=\"$INSTALL_DIR:\$PATH\""
    ;;
esac

log "Next steps:"
log "  1. Initialize your vault:   brain init"
log "  2. Index your notes:        brain index"
log "  3. Inspect harnesses:       brain doctor"
log "  4. Connect a harness (RO):  brain harness install <name> --confirm"
