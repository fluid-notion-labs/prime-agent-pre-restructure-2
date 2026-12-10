#!/bin/bash
# Install prime-agent from repository build
# Usage: ./install-dev.sh

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
BIN_DIR="$HOME/.local/bin"
RELEASE_DIR="$REPO_DIR/target/release"

# Create local bin directory (will overwrite if exists)
mkdir -p "$BIN_DIR"

# Build all binaries
echo "Building prime-agent binaries..."
cargo build --release

# Copy main prime-agent binary (always overwrite)
echo "Installing prime-agent..."
rsync -av "$RELEASE_DIR/prime-agent" "$BIN_DIR/prime-agent"
chmod +x "$BIN_DIR/prime-agent"

# Copy pa-daemon binary (always overwrite if exists)
if [ -f "$RELEASE_DIR/pa-daemon" ]; then
    echo "Installing pa-daemon..."
    rsync -av "$RELEASE_DIR/pa-daemon" "$BIN_DIR/pa-daemon"
    chmod +x "$BIN_DIR/pa-daemon"
fi

# Copy prime-agent-runtime directory (always overwrite)
echo "Installing prime-agent-runtime..."
rsync -av "$REPO_DIR/prime-agent-runtime/" "$BIN_DIR/prime-agent-runtime/"

# Verify installation
echo "Verifying installation..."
if [ -f "$BIN_DIR/prime-agent" ]; then
    echo "  prime-agent v$(prime-agent --version | tr -d '[:space:]')"
fi
if [ -f "$BIN_DIR/pa-daemon" ]; then
    echo "  pa-daemon installed"
fi
if [ -d "$BIN_DIR/prime-agent-runtime/" ]; then
    echo "  prime-agent-runtime installed"
fi

echo "Done."
