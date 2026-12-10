# Prime Agent Installation

## Quick Install

```bash
./install-dev.sh
```

This builds and installs prime-agent binaries to `~/.local/bin`.

## What It Does

1. Builds prime-agent from source with `cargo build --release`
2. Installs binaries to `~/.local/bin/`:
   - `prime-agent` - main CLI
   - `pa-daemon` - daemon binary (if available)
3. Copies the prime-agent-runtime directory to `~/.local/bin/prime-agent-runtime/`
4. Makes binaries executable
5. Verifies installation (always overwrites existing files)

## Prerequisites

- Cargo installed
- Rust toolchain installed
- Write access to `~/.local/bin`

## Manual Install

If script fails, run these manually (always overwrites):

```bash
# Build the project first
cargo build --release

# Create local bin directory
mkdir -p ~/.local/bin

# Copy main binary (always overwrite)
rsync -av target/release/prime-agent ~/.local/bin/prime-agent
chmod +x ~/.local/bin/prime-agent

# Copy daemon binary if it exists (always overwrite)
if [ -f target/release/pa-daemon ]; then
    rsync -av target/release/pa-daemon ~/.local/bin/pa-daemon
    chmod +x ~/.local/bin/pa-daemon
fi

# Copy runtime directory from repo root (always overwrite)
rsync -av prime-agent-runtime/ ~/.local/bin/prime-agent-runtime/

# Verify
prime-agent --version
```

## Troubleshooting

- If binary seems old, re-run `./install-dev.sh` to force overwrite
- Runtime directory will be replaced entirely

## Updating

Re-run `./install-dev.sh` after new build completes to overwrite previous installation.
