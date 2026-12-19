#!/usr/bin/env bash
# cut-release.sh - cut a stamped release drop from built binaries
# Usage: scripts/cut-release.sh [--target-dir <dir>] [--profile release|debug]
#        [--channel <name>] [--name <dropname>] [--allow-dirty] [--dry-run]
#
# Copies prime-agent, pa-daemon, pa-merida from <target>/<profile>/
# into a new dated drop dir in PA_RELEASES_DIR, stamps it with stamp-release.sh,
# and optionally points a channel symlink at it.
#
# Env overrides:
#   PA_RELEASES_DIR    release archive root (or path in ~/.config/prime-agent/releases-dir)
#   CARGO_TARGET_DIR   alternate Cargo target dir (default: <repo>/target)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

usage() {
  echo "Usage: $0 [--target-dir <dir>] [--profile release|debug] [--channel <name>]" >&2
  echo "          [--name <dropname>] [--allow-dirty] [--dry-run]" >&2
  echo "" >&2
  echo "  --target-dir <dir>  Cargo target dir (default: \$CARGO_TARGET_DIR or <repo>/target)" >&2
  echo "  --profile <name>    Build profile: release or debug (default: release)" >&2
  echo "  --channel <name>    Create/replace symlink <releases>/<name> -> drop" >&2
  echo "  --name <dropname>   Drop dir name (default: YYYYMMDD-HHMMSS)" >&2
  echo "  --allow-dirty       Skip uncommitted-changes check" >&2
  echo "  --dry-run           Print actions; change nothing" >&2
  exit 1
}

# Releases dir resolution (same logic as install-dev.sh)
if [ -z "${PA_RELEASES_DIR:-}" ]; then
  _cfg="${XDG_CONFIG_HOME:-$HOME/.config}/prime-agent/releases-dir"
  [ -f "$_cfg" ] && PA_RELEASES_DIR="$(head -n 1 "$_cfg")"
fi
if [ -z "${PA_RELEASES_DIR:-}" ] || [ ! -d "$PA_RELEASES_DIR" ]; then
  echo "ERROR: releases dir not set. Set PA_RELEASES_DIR or write the path to" >&2
  echo "       ${XDG_CONFIG_HOME:-$HOME/.config}/prime-agent/releases-dir" >&2
  exit 1
fi

TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_DIR/target}"
PROFILE="release"
CHANNEL=""
DROP_NAME=""
ALLOW_DIRTY=0
DRY_RUN=0

while [ $# -gt 0 ]; do
  case "$1" in
    --target-dir)
      shift
      [ $# -gt 0 ] || { echo "ERROR: --target-dir requires a path" >&2; exit 1; }
      TARGET_DIR="$1"
      ;;
    --profile)
      shift
      [ $# -gt 0 ] || { echo "ERROR: --profile requires a name" >&2; exit 1; }
      PROFILE="$1"
      ;;
    --channel)
      shift
      [ $# -gt 0 ] || { echo "ERROR: --channel requires a name" >&2; exit 1; }
      CHANNEL="$1"
      ;;
    --name)
      shift
      [ $# -gt 0 ] || { echo "ERROR: --name requires a value" >&2; exit 1; }
      DROP_NAME="$1"
      ;;
    --allow-dirty) ALLOW_DIRTY=1 ;;
    --dry-run)     DRY_RUN=1 ;;
    -h|--help)     usage ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
  shift
done

[ "$PROFILE" = "release" ] || [ "$PROFILE" = "debug" ] || {
  echo "ERROR: --profile must be 'release' or 'debug'" >&2; exit 1
}

dry() {
  if [ "$DRY_RUN" -eq 1 ]; then
    echo "[dry-run] $*"
  else
    "$@"
  fi
}

# 1. Resolve drop name
if [ -z "$DROP_NAME" ]; then
  STAMP=$(date +%Y%m%d-%H%M%S)
  if [ "$PROFILE" = "debug" ]; then
    DROP_NAME="${STAMP}-debug"
  else
    DROP_NAME="$STAMP"
  fi
fi

DROP_DIR="$PA_RELEASES_DIR/$DROP_NAME"
if [ -e "$DROP_DIR" ]; then
  echo "ERROR: drop dir already exists: $DROP_DIR" >&2
  exit 1
fi

# 2. Uncommitted-changes check
if [ "$ALLOW_DIRTY" -eq 0 ]; then
  DIRTY=$(git -C "$REPO_DIR" status --porcelain --untracked-files=no 2>/dev/null || true)
  if [ -n "$DIRTY" ]; then
    echo "ERROR: worktree has uncommitted changes to tracked files." >&2
    echo "       Use --allow-dirty to skip this check." >&2
    exit 1
  fi
fi

# 3. Locate and validate binaries
BIN_DIR_SRC="$TARGET_DIR/$PROFILE"
HEAD_SHA=$(git -C "$REPO_DIR" rev-parse HEAD 2>/dev/null || echo "unknown")
echo "HEAD: $HEAD_SHA"

MISSING=0
for BIN in prime-agent pa-daemon pa-merida; do
  BPATH="$BIN_DIR_SRC/$BIN"
  if [ ! -f "$BPATH" ]; then
    echo "ERROR: binary not found: $BPATH" >&2
    MISSING=1
  elif [ ! -x "$BPATH" ]; then
    echo "ERROR: binary not executable: $BPATH" >&2
    MISSING=1
  fi
done
[ "$MISSING" -eq 0 ] || exit 1

# Warn if any binary is older than the HEAD commit (print info so human can judge)
HEAD_TIME=$(git -C "$REPO_DIR" log -1 --format="%ct" HEAD 2>/dev/null || echo 0)
for BIN in prime-agent pa-daemon pa-merida; do
  BPATH="$BIN_DIR_SRC/$BIN"
  BMTIME=$(stat -c %Y "$BPATH")
  if [ "$BMTIME" -lt "$HEAD_TIME" ]; then
    echo "WARNING: $BIN mtime $(date -u -d "@$BMTIME" +"%Y-%m-%dT%H:%M:%SZ") is older than HEAD commit $(date -u -d "@$HEAD_TIME" +"%Y-%m-%dT%H:%M:%SZ") (HEAD: $HEAD_SHA)"
  fi
done

# 4. Validate channel target (must not be a real directory)
if [ -n "$CHANNEL" ]; then
  CHANNEL_PATH="$PA_RELEASES_DIR/$CHANNEL"
  if [ -e "$CHANNEL_PATH" ] && [ ! -L "$CHANNEL_PATH" ]; then
    echo "ERROR: $CHANNEL_PATH exists and is not a symlink; refusing to replace" >&2
    exit 1
  fi
fi

# 5. Create drop dir and copy binaries
echo "Drop: $DROP_DIR"
dry mkdir -p "$DROP_DIR"
for BIN in prime-agent pa-daemon pa-merida; do
  BPATH="$BIN_DIR_SRC/$BIN"
  echo "  copy $BIN  ($(du -h "$BPATH" | cut -f1))"
  dry cp -p "$BPATH" "$DROP_DIR/$BIN"
done

# 6. Stamp and verify
echo "Stamping release..."
if [ "$DRY_RUN" -eq 1 ]; then
  echo "[dry-run] $SCRIPT_DIR/stamp-release.sh $REPO_DIR $DROP_DIR"
  echo "[dry-run] (cd $DROP_DIR && sha256sum -c BUILD.txt)"
else
  "$SCRIPT_DIR/stamp-release.sh" "$REPO_DIR" "$DROP_DIR"
  echo "Verifying sha256..."
  (cd "$DROP_DIR" && sha256sum -c BUILD.txt)
fi

# 7. Channel symlink
if [ -n "$CHANNEL" ]; then
  CHANNEL_PATH="$PA_RELEASES_DIR/$CHANNEL"
  if [ -L "$CHANNEL_PATH" ]; then
    OLD_TARGET=$(readlink "$CHANNEL_PATH")
    echo "Channel '$CHANNEL' was -> $OLD_TARGET"
  fi
  if [ "$DRY_RUN" -eq 1 ]; then
    echo "[dry-run] ln -sfn $DROP_NAME $CHANNEL_PATH"
  else
    ln -sfn "$DROP_NAME" "$CHANNEL_PATH"
    echo "Channel '$CHANNEL' -> $DROP_NAME"
  fi
fi

# 8. Summary
echo ""
echo "── Release summary ──────────────────────────────────────"
echo "  Drop:    $DROP_DIR"
echo "  HEAD:    $HEAD_SHA"
if [ -n "$CHANNEL" ]; then
  echo "  Channel: $PA_RELEASES_DIR/$CHANNEL -> $DROP_NAME"
fi
echo "  Binaries:"
for BIN in prime-agent pa-daemon pa-merida; do
  BPATH="$BIN_DIR_SRC/$BIN"
  SZ=$(du -h "$BPATH" | cut -f1)
  printf "    %-20s  %s\n" "$BIN" "$SZ"
done
echo "─────────────────────────────────────────────────────────"
