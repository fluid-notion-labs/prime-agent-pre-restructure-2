# Prime Agent Installation

## Quick Install

```bash
./scripts/merida/install-dev.sh
```

Installs pre-built prime-agent binaries to `~/.local/bin` from `target/release`.

## What It Does

1. Checks for a live daemon or session (refuses unless `--force`).
2. Backs up existing binaries to `$PA_RELEASES_DIR/old/<timestamp>/`.
3. Installs `prime-agent`, `pa-daemon`, and `pa-merida` (from local build or release channel).
4. Copies `prime-agent-runtime/` to `$BIN_DIR/prime-agent-runtime/` (local build only).
5. Archives the new binaries to `$PA_RELEASES_DIR/<timestamp>/` and updates `LATEST` (local build only; channels already have an archive).
6. Prints version and size for each installed binary.

## Options

| Flag / Env | Meaning |
|---|---|
| `--build` | Run `cargo build --release --locked` before installing |
| `--force` | Skip live-daemon guard |
| `--dry-run` | Print actions; change nothing |
| `--channel <name>` | Install from `$PA_RELEASES_DIR/<name>/` (e.g. `next-release`, `release`); verifies sha256 from `BUILD.txt` |
| `--promote <dir>` | Set `$PA_RELEASES_DIR/release` symlink to the named dated directory (must contain all 3 binaries) |
| `BIN_DIR` | Install destination (default: `~/.local/bin`) |
| `CARGO_TARGET_DIR` | Cargo target dir (default: `$REPO/target`) |
| `PA_RELEASES_DIR` | Release channel root (required; or the path in `~/.config/prime-agent/releases-dir`) |

## Release channels

Channels are symlinks under `$PA_RELEASES_DIR`:

- `next` → latest build from the tip of `release/next`
- `current` → last explicitly promoted build (may not exist yet)

Install from a channel (verifies sha256, no re-archive):

```bash
./scripts/merida/install-dev.sh --channel next-release --force
```

Promote a dated build to `release`:

```bash
./scripts/merida/install-dev.sh --promote 20261214-033534
./scripts/merida/install-dev.sh --promote 20261214-033534 --dry-run
```

## Prerequisites

- Rust toolchain and `cargo` installed (only for `--build`)
- Build artifacts in `target/release/` (or `CARGO_TARGET_DIR/release/`), or a valid channel
- Write access to `~/.local/bin` (or `BIN_DIR`)

## Stopping a live daemon

If `install-dev.sh` refuses because a daemon or session is live:

1. `prime-agent daemon stop`
2. Re-run the script (add `--force` to skip the check)
3. `rm -rf ~/.prime/agent/kernel-venv`
4. `prime-agent daemon start`

Do **not** let the script delete the venv or restart the daemon.
