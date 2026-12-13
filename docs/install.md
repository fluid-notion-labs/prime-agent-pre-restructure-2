# Prime Agent Installation from Local Build

## Quick Install

```bash
./scripts/install-dev.sh
```

Installs from `target/release` to `~/.local/bin`.

## What It Does

1. Checks for a live daemon/session (refuses unless `--force`).
2. Backs up existing binaries to `$PA_RELEASES_DIR/old/<timestamp>/`.
3. Installs `prime-agent`, `pa-daemon`, and `pa-merida` (skips missing optional binaries).
4. Copies `prime-agent-runtime/` to `~/.local/bin/prime-agent-runtime/`.
5. Archives binaries to `$PA_RELEASES_DIR/<timestamp>/` and updates a `LATEST` symlink.
6. Prints version and size for each installed binary.

## Options

| Flag / Env | Meaning |
|---|---|
| `--build` | Run `cargo build --release --locked` first |
| `--force` | Skip live-daemon guard |
| `--dry-run` | Print actions; change nothing |
| `BIN_DIR` | Install destination (default: `~/.local/bin`) |
| `CARGO_TARGET_DIR` | Cargo target dir (default: `$REPO/target`) |
| `PA_RELEASES_DIR` | Backup/archive root (default: `/mnt/sdb1/releases/prime-agent`) |

## Prerequisites

- `cargo` installed (only needed with `--build`)
- Build artifacts already in `target/release/` or `CARGO_TARGET_DIR/release/`
- Write access to `~/.local/bin`

## Manual Steps

```bash
cargo build --release --locked
BIN_DIR=~/.local/bin ./scripts/install-dev.sh
```

## Troubleshooting

If the script refuses because a daemon or session is live:

1. `prime-agent daemon stop`
2. Re-run the script (or add `--force`)
3. `rm -rf ~/.prime/agent/kernel-venv`
4. `prime-agent daemon start`
