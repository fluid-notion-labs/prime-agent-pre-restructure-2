# Prime Agent Installation from Buildbot

## Quick Install

```bash
./install-dev.sh
```

This installs prime-agent v0.10.7 to `~/.local/bin`.

## What It Does

1. Copies the prime-agent binary from buildbot
2. Copies the prime-agent-runtime directory
3. Makes binary executable

## Prerequisites

- SSH access to buildbot server (192.168.1.172)
- rsync installed
- Write access to ~/.local/bin

## Manual Install

If script fails, run these manually:

```bash
# Create local bin directory
mkdir -p ~/.local/bin

# Copy binary
rsync -av nick@192.168.1.172:~/Projects/buildbot/prime-agent/target/release/prime-agent ~/.local/bin/prime-agent

# Copy runtime directory
rsync -av nick@192.168.1.172:~/Projects/buildbot/prime-agent/target/release/prime-agent-runtime/ ~/.local/bin/prime-agent-runtime/

# Make executable
chmod +x ~/.local/bin/prime-agent

# Verify
prime-agent --version
```

## Troubleshooting

If kernel fails to start, check:
- Runtime directory exists: `ls ~/.local/bin/prime-agent-runtime/`
- Binary is executable: `ls -la ~/.local/bin/prime-agent`

## Updating

Re-run `./install-dev.sh` after new build completes.
