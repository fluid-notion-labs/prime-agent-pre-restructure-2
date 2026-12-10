# Prime Agent Local Installation

This directory contains installation scripts for prime-agent.

## Files

- `install-dev.sh` - Build and install (always overwrites) to `~/.local/bin/`
- `INSTALL.md` - Installation documentation
- `README.md` - This file

## Usage

1. Build: `cargo build --release`
2. Install: `./install-dev.sh` (always overwrites previous installation)

## Installed Binaries

- `~/.local/bin/prime-agent` - main CLI
- `~/.local/bin/pa-daemon` - daemon binary (if available)
- `~/.local/bin/prime-agent-runtime/` - runtime directory

## Requirements

- Cargo installed
- Rust toolchain installed
- Build artifacts in `target/release/`
- Runtime at repo root `prime-agent-runtime/`
