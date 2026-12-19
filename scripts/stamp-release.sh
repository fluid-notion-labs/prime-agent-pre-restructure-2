#!/usr/bin/env bash
# stamp-release.sh - write BUILD.txt for a release drop
# Usage: stamp-release.sh <git-worktree-path> <drop-dir>
# Writes <drop-dir>/BUILD.txt (comment lines + sha256 lines).
# Format is compatible with install-dev.sh sha256 verifier (55d2fd16+).
# Run it right after the build; refuses to overwrite an existing BUILD.txt.
set -euo pipefail

usage() {
  echo "Usage: $0 <git-worktree-path> <drop-dir>" >&2
  echo "  git-worktree-path: a git worktree or repo dir with HEAD at the built commit" >&2
  echo "  drop-dir: release drop directory containing the binaries" >&2
  exit 1
}

[ $# -eq 2 ] || usage

WORKTREE="$1"
DROP="$2"

[ -d "$WORKTREE/.git" ] || [ -f "$WORKTREE/.git" ] || { echo "ERROR: $WORKTREE is not a git worktree" >&2; exit 1; }
[ -d "$DROP" ] || { echo "ERROR: drop dir not found: $DROP" >&2; exit 1; }
for BIN in prime-agent pa-daemon pa-merida; do
  [ -f "$DROP/$BIN" ] || { echo "ERROR: $DROP/$BIN missing; a drop needs all 3 binaries" >&2; exit 1; }
done

OUT="$DROP/BUILD.txt"
if [ -f "$OUT" ]; then
  echo "ERROR: $OUT already exists. Remove it first if you intend to overwrite." >&2
  exit 1
fi

# Git info
COMMIT=$(git -C "$WORKTREE" rev-parse HEAD)
BRANCH=$(git -C "$WORKTREE" rev-parse --abbrev-ref HEAD 2>/dev/null || echo "unknown")
DIRTY=""
if [ -n "$(git -C "$WORKTREE" status --porcelain 2>/dev/null)" ]; then
  DIRTY="yes"
else
  DIRTY="no"
fi

# Cargo workspace version
VERSION="unknown"
CARGO_TOML="$WORKTREE/Cargo.toml"
if [ -f "$CARGO_TOML" ]; then
  VERSION=$(awk '/^\[workspace.package\]/{f=1;next} /^\[/{f=0} f && /^version/{gsub(/.*= *"|".*/,"");print;exit}' "$CARGO_TOML")
  [ -n "$VERSION" ] || VERSION="unknown"
fi

# Build time = mtime of the newest binary, not the time of stamping.
BUILT_AT=$(date -u -d "@$(stat -c %Y "$DROP"/prime-agent "$DROP"/pa-daemon "$DROP"/pa-merida | sort -n | tail -1)" +"%Y-%m-%dT%H:%M:%SZ")

# sha256 for each binary
{
  echo "# commit: $COMMIT"
  echo "# branch: $BRANCH"
  echo "# dirty: $DIRTY"
  echo "# version: $VERSION"
  echo "# built_at: $BUILT_AT"
  echo "# written_by: stamp-release.sh"
  for BIN in prime-agent pa-daemon pa-merida; do
    (cd "$DROP" && sha256sum "$BIN")
  done
} > "$OUT"

echo "Wrote $OUT"

# Verify (uses install-dev.sh compatible check)
cd "$DROP"
grep -E '^[0-9a-f]{64} ' "$OUT" | sha256sum -c - && echo "sha256 OK"
