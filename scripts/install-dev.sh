#!/usr/bin/env bash
# Install prime-agent binaries to ~/.local/bin (or BIN_DIR).
# Default: install from pre-built target/release. Use --build to build first.
#
# Usage: ./install-dev.sh [--build] [--force] [--dry-run]
#   --build      run `cargo build --release --locked` before installing
#   --force      install even when a live daemon/session is detected
#   --dry-run    print what would happen; change nothing
#
# Env overrides:
#   CARGO_TARGET_DIR   alternate Cargo target dir (default: $REPO/target)
#   PA_RELEASES_DIR    backup/archive root (default: /mnt/sdb1/releases/prime-agent)
#   BIN_DIR            install destination (default: ~/.local/bin)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_DIR/target}"
RELEASE_DIR="$TARGET_DIR/release"
PA_RELEASES_DIR="${PA_RELEASES_DIR:-/mnt/sdb1/releases/prime-agent}"

DO_BUILD=0
FORCE=0
DRY_RUN=0

for arg in "$@"; do
  case "$arg" in
    --build)   DO_BUILD=1 ;;
    --force)   FORCE=1 ;;
    --dry-run) DRY_RUN=1 ;;
    *) echo "Unknown option: $arg"; exit 1 ;;
  esac
done

dry() {
  if [ "$DRY_RUN" -eq 1 ]; then
    echo "[dry-run] $*"
  else
    "$@"
  fi
}

# ── 1. Daemon / session guard ──────────────────────────────────────────────
if [ "$FORCE" -eq 0 ]; then
  LIVE=0
  if pgrep -x pa-daemon > /dev/null 2>&1; then
    LIVE=1
    echo "ERROR: pa-daemon is running."
  fi
  if ls "$HOME/.prime/agent/sessions/"*.jsonl > /dev/null 2>&1 && \
     find "$HOME/.prime/agent/sessions" -name "*.jsonl" -newer "$HOME/.prime/agent/sessions" -mmin -5 > /dev/null 2>&1; then
    # lightweight check: any session file touched in last 5 min
    RECENT=$(find "$HOME/.prime/agent/sessions" -name "*.jsonl" -mmin -5 2>/dev/null | head -1)
    if [ -n "$RECENT" ]; then
      LIVE=1
      echo "ERROR: active prime-agent session detected (recently modified session file)."
    fi
  fi
  if [ "$LIVE" -eq 1 ]; then
    echo ""
    echo "A prime-agent daemon or session is live. To install safely:"
    echo "  1. prime-agent daemon stop"
    echo "  2. Run this script again (or add --force to skip this check)"
    echo "  3. rm -rf ~/.prime/agent/kernel-venv"
    echo "  4. prime-agent daemon start"
    echo ""
    echo "Do NOT let this script delete the venv or restart the daemon."
    exit 1
  fi
fi

# ── 2. Optionally build ────────────────────────────────────────────────────
if [ "$DO_BUILD" -eq 1 ]; then
  echo "Building prime-agent (cargo build --release --locked)..."
  dry cargo build --release --locked
fi

# ── 3. Verify source binaries ──────────────────────────────────────────────
if [ ! -f "$RELEASE_DIR/prime-agent" ]; then
  echo "ERROR: $RELEASE_DIR/prime-agent not found."
  echo "Run with --build, or build manually: cargo build --release --locked"
  exit 1
fi

# ── 4. Back up existing binaries ──────────────────────────────────────────
STAMP=$(date +%Y%m%d-%H%M%S)
BACKUP_DIR="$PA_RELEASES_DIR/old/$STAMP"
echo "Backup dir: $BACKUP_DIR"
dry mkdir -p "$BACKUP_DIR"

for bin in prime-agent pa-daemon pa-merida; do
  if [ -f "$BIN_DIR/$bin" ]; then
    dry cp -p "$BIN_DIR/$bin" "$BACKUP_DIR/$bin"
  fi
done

# ── 5. Install binaries ────────────────────────────────────────────────────
dry mkdir -p "$BIN_DIR"

# prime-agent is required
echo "Installing prime-agent..."
dry rsync -a "$RELEASE_DIR/prime-agent" "$BIN_DIR/prime-agent"
dry chmod +x "$BIN_DIR/prime-agent"

# pa-daemon optional
if [ -f "$RELEASE_DIR/pa-daemon" ]; then
  echo "Installing pa-daemon..."
  dry rsync -a "$RELEASE_DIR/pa-daemon" "$BIN_DIR/pa-daemon"
  dry chmod +x "$BIN_DIR/pa-daemon"
else
  echo "SKIP: $RELEASE_DIR/pa-daemon not found (skipping)"
fi

# pa-merida optional
if [ -f "$RELEASE_DIR/pa-merida" ]; then
  echo "Installing pa-merida..."
  dry rsync -a "$RELEASE_DIR/pa-merida" "$BIN_DIR/pa-merida"
  dry chmod +x "$BIN_DIR/pa-merida"
else
  echo "SKIP: $RELEASE_DIR/pa-merida not found (skipping)"
fi

# runtime (keep as-is)
echo "Installing prime-agent-runtime..."
dry rsync -a "$REPO_DIR/prime-agent-runtime/" "$BIN_DIR/prime-agent-runtime/"

# ── 6. Archive release copy + LATEST symlink ──────────────────────────────
DATE_DIR="$PA_RELEASES_DIR/$STAMP"
echo "Archiving release to: $DATE_DIR"
dry mkdir -p "$DATE_DIR"

for bin in prime-agent pa-daemon pa-merida; do
  if [ -f "$RELEASE_DIR/$bin" ]; then
    dry cp -p "$RELEASE_DIR/$bin" "$DATE_DIR/$bin"
  fi
done

# LATEST symlink
if [ "$DRY_RUN" -eq 0 ]; then
  ln -sfn "$DATE_DIR" "$PA_RELEASES_DIR/LATEST"
else
  echo "[dry-run] ln -sfn $DATE_DIR $PA_RELEASES_DIR/LATEST"
fi

# ── 7. Report ─────────────────────────────────────────────────────────────
if [ "$DRY_RUN" -eq 0 ]; then
  echo ""
  echo "Installed to $BIN_DIR:"
  for bin in prime-agent pa-daemon pa-merida; do
    if [ -f "$BIN_DIR/$bin" ]; then
      SZ=$(du -h "$BIN_DIR/$bin" | cut -f1)
      VER=$("$BIN_DIR/$bin" --version 2>/dev/null || echo "n/a")
      printf "  %-20s  %s  %s\n" "$bin" "$SZ" "$VER"
    fi
  done
  echo ""
  echo "Done. Backups in: $BACKUP_DIR"
  echo "LATEST:           $PA_RELEASES_DIR/LATEST"
fi
