# Prime Agent Local Installation

This directory contains installation scripts for prime-agent.

## Files

- `merida/install-dev.sh` — Install (and optionally build) to `~/.local/bin`
- `merida/INSTALL.md` — Full installation documentation
- `README.md` — This file

## Usage

```bash
# Install from pre-built target/release:
./merida/install-dev.sh

# Build first, then install:
./merida/install-dev.sh --build

# Install from a release channel (verifies sha256):
./merida/install-dev.sh --channel next-release --force

# Promote a dated build to the release channel:
./merida/install-dev.sh --promote 20261214-033534

# Preview without changing anything:
./merida/install-dev.sh --dry-run

# Override install dir and backup root:
BIN_DIR=/tmp/test PA_RELEASES_DIR=/tmp/releases ./merida/install-dev.sh --dry-run --force
```

## Installed Binaries

- `prime-agent` — main CLI
- `pa-daemon` — daemon binary
- `pa-merida` — merida binary
- `prime-agent-runtime/` — runtime directory (local build only)

## Release Channels

Channels are symlinks under `$PA_RELEASES_DIR` (set by `PA_RELEASES_DIR` or `~/.config/prime-agent/releases-dir`):

- `next-release` → latest all-features build
- `release` → last promoted build

Each channel directory contains `prime-agent`, `pa-daemon`, `pa-merida`, and `BUILD.txt`
(sha256 checksums). The script verifies checksums before installing.

## Release Archives

Local-build installs copy the three binaries to `$PA_RELEASES_DIR/<timestamp>/` and
update `$PA_RELEASES_DIR/LATEST`. Channel installs skip this (the archive already exists).
Old binaries go to `$PA_RELEASES_DIR/old/<timestamp>/` before they are overwritten.
