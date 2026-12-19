# Build server (buildbot)

`scripts/buildbot.py` runs releases on the build server (`--host`, default `mbpro.local`; `--root`, default `~/Projects/buildbot`). It is stdlib Python. Each remote step is one `ssh -o BatchMode=yes host bash -s`.

## Layout (under root)

- `repo/`: the one git repo. `main` is checked out. Never build here.
- `<release>/`: a git worktree of `repo/`, detached at the release tag. It has its own `target/` and `out/` (3 binaries + `BUILD.txt`).
- `current`: relative symlink to one `<release>` dir. It is the only pointer. It never follows `release/next`.
- `buildbot.toml`: `repo`, `bins`, `cargo_args`, `jobs` (defaults: `repo`, the 3 bins, `build --release --locked`, 6).

Release name = tag name. It is two lowercase words (`johnny-five`) or `v0.x[.y]`. Tags are never moved or deleted.

## Release flow

1. `buildbot.py tag johnny-five [rev]` (local, in the repo): annotated tag, then `git push origin refs/tags/<name>`.
2. `buildbot.py build johnny-five [--wait]`: fetch the tag, add the worktree, run `cargo build --release --locked -j 6` in the background with `CARGO_TARGET_DIR=<release>/target`. Log: `<release>/build.log`, pid: `build.pid`.
3. `buildbot.py collect johnny-five [--dest DIR]`: copy bins to `out/`, write `out/BUILD.txt`, rsync `out/` to `<dest>/<name>/`.
4. `buildbot.py point johnny-five`: set `current` (needs `out/BUILD.txt`).

Other commands: `status` (read-only list), `fetch <name>`, `prune-target <name> [--yes]` (deletes `<release>/target` only).

`--dest` default: `$PA_RELEASES_DIR`, then `~/.config/prime-agent/releases-dir`, then `/mnt/data/releases/prime-agent`. `BUILD.txt` follows `scripts/stamp-release.sh` (commit, branch, dirty, version, built_at, sha256 lines) plus `# name:` and `# written_by: buildbot.py`.

## Migration (old layout)

Old: `prime-agent/` (repo, all-features checked out, big `target/`) plus a `prime-agent-release-next` worktree. Run `buildbot.py migrate` to see the plan. Add `--yes` to act:

1. Refuse if either checkout has changes (untracked `target/` is allowed).
2. `git worktree remove prime-agent-release-next`, then `mv prime-agent repo`.
3. `git -C repo checkout main`, then delete `repo/target`.

## Rules

- One cargo at a time on the server. `build` refuses if any `*/build.pid` is alive.
- Never move or delete tags. Pushes are add-only: no force, and `tag` refuses if origin has the name.
- `collect` is add-only: it refuses if the drop dir or `out/BUILD.txt` exists.
- Release names with `/` or `..` are refused. Nothing is deleted except `<release>/target` (and the `migrate` list).
- Nothing builds unless you call `build`. Test with `buildbot.py --selftest` (no ssh).
