# Prime Agent Installation

## Quick Install

```bash
./install-dev.sh
```

Installs pre-built prime-agent binaries to `~/.local/bin` from `target/release`.

## What It Does

1. Checks for a live daemon or session (refuses unless `--force`).
2. Backs up existing binaries to `$PA_RELEASES_DIR/old/<timestamp>/`.
3. Installs `prime-agent`, `pa-daemon`, and `pa-merida` from `$CARGO_TARGET_DIR/release` (skips missing optional binaries with a message; fails if `prime-agent` is missing).
4. Copies `prime-agent-runtime/` to `$BIN_DIR/prime-agent-runtime/`.
5. Archives the new binaries to `$PA_RELEASES_DIR/<timestamp>/` and updates a `LATEST` symlink there.
6. Prints version and size for each installed binary.

## Options

| Flag / Env | Meaning |
|---|---|
| `--build` | Run `cargo build --release --locked` before installing |
| `--force` | Skip live-daemon guard |
| `--dry-run` | Print actions; change nothing |
| `BIN_DIR` | Install destination (default: `~/.local/bin`) |
| `CARGO_TARGET_DIR` | Cargo target dir (default: `$REPO/target`) |
| `PA_RELEASES_DIR` | Backup/archive root (default: `/mnt/sdb1/releases/prime-agent`) |

## Prerequisites

- Rust toolchain and `cargo` installed (only for `--build`)
- Build artifacts in `target/release/` (or `CARGO_TARGET_DIR/release/`)
- Write access to `~/.local/bin` (or `BIN_DIR`)

## Stopping a live daemon

If `install-dev.sh` refuses because a daemon or session is live:

1. `prime-agent daemon stop`
2. Re-run the script (add `--force` to skip the check)
3. `rm -rf ~/.prime/agent/kernel-venv`
4. `prime-agent daemon start`

Do **not** let the script delete the venv or restart the daemon.
