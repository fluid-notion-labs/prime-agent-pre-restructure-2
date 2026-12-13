# Prime Agent Local Installation

This directory contains installation scripts for prime-agent.

## Files

- `install-dev.sh` — Install (and optionally build) to `~/.local/bin`
- `INSTALL.md` — Full installation documentation
- `README.md` — This file

## Usage

```bash
# Install from pre-built target/release:
./install-dev.sh

# Build first, then install:
./install-dev.sh --build

# Preview without changing anything:
./install-dev.sh --dry-run

# Override install dir and backup root:
BIN_DIR=/tmp/test PA_RELEASES_DIR=/tmp/releases ./install-dev.sh --dry-run --force
```

## Installed Binaries

- `prime-agent` — main CLI (required; fails if missing from release dir)
- `pa-daemon` — daemon binary (skipped with message if not built)
- `pa-merida` — merida binary (skipped with message if not built)
- `prime-agent-runtime/` — runtime directory

## Release Archives

Each install copies the three binaries to `$PA_RELEASES_DIR/<timestamp>/` and
updates `$PA_RELEASES_DIR/LATEST` as a symlink. Old binaries go to
`$PA_RELEASES_DIR/old/<timestamp>/` before they are overwritten.
