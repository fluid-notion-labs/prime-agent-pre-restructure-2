#!/usr/bin/env bash
# Install prime-agent binaries to ~/.local/bin (or BIN_DIR).
# Default: install from pre-built target/release. Use --build to build first.
# Use --channel to install from a named release channel (skips archive step).
# Use --promote to point the `current` symlink at a dated directory.
#
# Usage: ./install-dev.sh [--build] [--force] [--dry-run] [--channel <name>] [--promote <dir>]
#   --build          run `cargo build --release --locked` before installing
#   --force          install even when a live daemon/session is detected
#   --dry-run        print what would happen; change nothing
#   --channel <name> install from $PA_RELEASES_DIR/<name>/ (e.g. next, current)
#   --promote <dir>  set $PA_RELEASES_DIR/current -> <dir> (dir must contain the 3 binaries)
#
# Env overrides:
#   CARGO_TARGET_DIR   alternate Cargo target dir (default: $REPO/target)
#   PA_RELEASES_DIR    backup/archive root (required; or path in ~/.config/prime-agent/releases-dir)
#   BIN_DIR            install destination (default: ~/.local/bin)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_DIR/target}"
RELEASE_DIR="$TARGET_DIR/release"
# Releases dir: $PA_RELEASES_DIR, else the path in ~/.config/prime-agent/releases-dir.
if [ -z "${PA_RELEASES_DIR:-}" ]; then
  _cfg="${XDG_CONFIG_HOME:-$HOME/.config}/prime-agent/releases-dir"
  [ -f "$_cfg" ] && PA_RELEASES_DIR="$(head -n 1 "$_cfg")"
fi
if [ -z "${PA_RELEASES_DIR:-}" ] || [ ! -d "$PA_RELEASES_DIR" ]; then
  echo "ERROR: releases dir not set. Set PA_RELEASES_DIR or write the path to" >&2
  echo "       ${XDG_CONFIG_HOME:-$HOME/.config}/prime-agent/releases-dir" >&2
  exit 1
fi

DO_BUILD=0
FORCE=0
DRY_RUN=0
CHANNEL=""
PROMOTE=""

while [ $# -gt 0 ]; do
  case "$1" in
    --build)   DO_BUILD=1 ;;
    --force)   FORCE=1 ;;
    --dry-run) DRY_RUN=1 ;;
    --channel)
      shift
      [ $# -gt 0 ] || { echo "ERROR: --channel requires a name"; exit 1; }
      CHANNEL="$1"
      ;;
    --promote)
      shift
      [ $# -gt 0 ] || { echo "ERROR: --promote requires a directory name"; exit 1; }
      PROMOTE="$1"
      ;;
    *) echo "Unknown option: $1"; exit 1 ;;
  esac
  shift
done

dry() {
  if [ "$DRY_RUN" -eq 1 ]; then
    echo "[dry-run] $*"
  else
    "$@"
  fi
}

# ── 0. --promote: set current symlink, then exit ───────────────────────────
if [ -n "$PROMOTE" ]; then
  TARGET_PATH="$PA_RELEASES_DIR/$PROMOTE"
  if [ ! -d "$TARGET_PATH" ]; then
    echo "ERROR: $TARGET_PATH does not exist or is not a directory"
    exit 1
  fi
  for bin in prime-agent pa-daemon pa-merida; do
    if [ ! -f "$TARGET_PATH/$bin" ]; then
      echo "ERROR: $TARGET_PATH/$bin not found; refusing to promote incomplete directory"
      exit 1
    fi
  done
  echo "Promoting $PROMOTE to current channel..."
  if [ "$DRY_RUN" -eq 1 ]; then
    echo "[dry-run] ln -sfn $PROMOTE $PA_RELEASES_DIR/current"
  else
    ln -sfn "$PROMOTE" "$PA_RELEASES_DIR/current"
    echo "Done. $PA_RELEASES_DIR/current -> $PROMOTE"
  fi
  exit 0
fi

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

# ── 2. Resolve source directory ────────────────────────────────────────────
if [ -n "$CHANNEL" ]; then
  CHANNEL_PATH="$PA_RELEASES_DIR/$CHANNEL"
  # check symlink/dir exists and is not dangling
  if [ ! -e "$CHANNEL_PATH" ]; then
    if [ -L "$CHANNEL_PATH" ]; then
      echo "ERROR: channel '$CHANNEL' is a dangling symlink (target missing)"
    else
      echo "ERROR: channel '$CHANNEL' not found in $PA_RELEASES_DIR"
    fi
    exit 1
  fi
  if [ ! -d "$CHANNEL_PATH" ]; then
    echo "ERROR: $CHANNEL_PATH is not a directory"
    exit 1
  fi
  CHANNEL_REAL="$(cd "$CHANNEL_PATH" && pwd -P)"
  RELEASE_DIR="$CHANNEL_REAL"
  echo "Channel: $CHANNEL -> $CHANNEL_REAL"

  # ── sha256 verification from BUILD.txt ────────────────────────────────
  BUILD_TXT="$CHANNEL_REAL/BUILD.txt"
  if [ ! -f "$BUILD_TXT" ]; then
    echo "ERROR: BUILD.txt not found in $CHANNEL_REAL"
    exit 1
  fi
  echo "Verifying sha256 checksums from BUILD.txt..."
  while IFS= read -r line; do
    # lines with checksums: "<hash>  <filename>"
    if [[ "$line" =~ ^([0-9a-f]{64})[[:space:]]+([^[:space:]]+)$ ]]; then
      expected="${BASH_REMATCH[1]}"
      fname="${BASH_REMATCH[2]}"
      fpath="$CHANNEL_REAL/$fname"
      if [ ! -f "$fpath" ]; then
        echo "ERROR: $fname listed in BUILD.txt but not found"
        exit 1
      fi
      actual=$(sha256sum "$fpath" | cut -d' ' -f1)
      if [ "$actual" != "$expected" ]; then
        echo "ERROR: sha256 mismatch for $fname"
        echo "  expected: $expected"
        echo "  actual:   $actual"
        exit 1
      fi
      echo "  OK  $fname"
    fi
  done < "$BUILD_TXT"
fi

# ── 3. Optionally build (not applicable with --channel) ───────────────────
if [ "$DO_BUILD" -eq 1 ]; then
  if [ -n "$CHANNEL" ]; then
    echo "WARNING: --build ignored when --channel is set"
  else
    echo "Building prime-agent (cargo build --release --locked)..."
    dry cargo build --release --locked
  fi
fi

# ── 4. Verify source binaries ──────────────────────────────────────────────
if [ -z "$CHANNEL" ] && [ ! -f "$RELEASE_DIR/prime-agent" ]; then
  echo "ERROR: $RELEASE_DIR/prime-agent not found."
  echo "Run with --build, or build manually: cargo build --release --locked"
  exit 1
fi

# ── 5. Back up existing binaries ──────────────────────────────────────────
STAMP=$(date +%Y%m%d-%H%M%S)
BACKUP_DIR="$PA_RELEASES_DIR/old/$STAMP"
echo "Backup dir: $BACKUP_DIR"
dry mkdir -p "$BACKUP_DIR"

for bin in prime-agent pa-daemon pa-merida; do
  if [ -f "$BIN_DIR/$bin" ]; then
    dry cp -p "$BIN_DIR/$bin" "$BACKUP_DIR/$bin"
  fi
done

# ── 6. Install binaries ────────────────────────────────────────────────────
dry mkdir -p "$BIN_DIR"

# prime-agent is required when installing from local build;
# when installing from channel, install whatever the channel provides.
if [ -n "$CHANNEL" ]; then
  REQUIRED_BINS=(prime-agent pa-daemon pa-merida)
else
  REQUIRED_BINS=(prime-agent)
fi

for bin in prime-agent pa-daemon pa-merida; do
  if [ -f "$RELEASE_DIR/$bin" ]; then
    echo "Installing $bin..."
    dry rsync -a "$RELEASE_DIR/$bin" "$BIN_DIR/$bin"
    dry chmod +x "$BIN_DIR/$bin"
  elif [ -n "$CHANNEL" ]; then
    echo "SKIP: $bin not found in channel (skipping)"
  elif [ "$bin" = "prime-agent" ]; then
    echo "ERROR: prime-agent not found in $RELEASE_DIR"
    exit 1
  else
    echo "SKIP: $RELEASE_DIR/$bin not found (skipping)"
  fi
done

# runtime (keep as-is, only for local builds)
if [ -z "$CHANNEL" ]; then
  echo "Installing prime-agent-runtime..."
  dry rsync -a "$REPO_DIR/prime-agent-runtime/" "$BIN_DIR/prime-agent-runtime/"
fi

# ── 7. Archive release copy (local build only) ────────────────────────────
if [ -z "$CHANNEL" ]; then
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
    ln -sfn "$(basename "$DATE_DIR")" "$PA_RELEASES_DIR/LATEST"
  else
    echo "[dry-run] ln -sfn $(basename "$DATE_DIR") $PA_RELEASES_DIR/LATEST"
  fi
fi

# ── 8. Report ─────────────────────────────────────────────────────────────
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
  if [ -z "$CHANNEL" ]; then
    echo "LATEST:           $PA_RELEASES_DIR/LATEST"
  fi
fi
