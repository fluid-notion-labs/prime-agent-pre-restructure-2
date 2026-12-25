# Prime Agent Installation from Local Build

## Quick Install

```bash
./scripts/merida/install-dev.sh
```

Installs from `target/release` to `~/.local/bin`.

## What It Does

1. Checks for a live daemon/session (refuses unless `--force`).
2. Backs up existing binaries to `$PA_RELEASES_DIR/old/<timestamp>/`.
3. Installs `prime-agent`, `pa-daemon`, and `pa-merida`.
4. Copies `prime-agent-runtime/` to `~/.local/bin/prime-agent-runtime/` (local build only).
5. Archives binaries to `$PA_RELEASES_DIR/<timestamp>/` and updates a `LATEST` symlink (local build only).
6. Prints version and size for each installed binary.

## Options

| Flag / Env | Meaning |
|---|---|
| `--build` | Run `cargo build --release --locked` first |
| `--force` | Skip live-daemon guard |
| `--dry-run` | Print actions; change nothing |
| `--channel <name>` | Install from release channel (e.g. `next-release`, `release`); verifies sha256 |
| `--promote <dir>` | Set `$PA_RELEASES_DIR/release` → named dated directory |
| `BIN_DIR` | Install destination (default: `~/.local/bin`) |
| `CARGO_TARGET_DIR` | Cargo target dir (default: `$REPO/target`) |
| `PA_RELEASES_DIR` | Release channel root (required; or the path in `~/.config/prime-agent/releases-dir`) |

## Release Channels

Install from a pre-built channel:

```bash
./scripts/merida/install-dev.sh --channel next-release --force
./scripts/merida/install-dev.sh --channel release --force
```

Promote a dated build to `release`:

```bash
./scripts/merida/install-dev.sh --promote 20261214-033534
```

## Prerequisites

- `cargo` installed (only needed with `--build`)
- Build artifacts already in `target/release/` or a valid release channel
- Write access to `~/.local/bin`

## Troubleshooting

If the script refuses because a daemon or session is live:

1. `prime-agent daemon stop`
2. Re-run the script (or add `--force`)
3. `rm -rf ~/.prime/agent/kernel-venv`
4. `prime-agent daemon start`
