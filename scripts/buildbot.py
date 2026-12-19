#!/usr/bin/env python3
"""buildbot.py - run prime-agent releases on the build server (stdlib only).

Layout under <root> (default ~/Projects/buildbot) on the server:
  repo/            the one git repo (main checked out, never built in)
  <release>/       git worktree of repo/ detached at tag <release>; own target/ and out/
  current          relative symlink to one <release> dir (the only pointer)
  buildbot.toml    repo, bins, cargo_args, jobs

Release name = tag name = two-word name (johnny-five) or v0.x[.y]. Tags are never moved.
Every remote step is one `ssh host bash -s`; each script is built by a pure function.
Set PA_BUILDBOT_RUNNER=local to run the scripts with `bash -s` on this machine (tests).
Self-test (no ssh): scripts/buildbot.py --selftest
"""
from __future__ import annotations

import argparse
import os
import re
import shlex
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

DEFAULT_HOST = "mbpro.local"
DEFAULT_ROOT = "~/Projects/buildbot"
DEFAULTS = {
    "repo": "repo",
    "bins": ["prime-agent", "pa-daemon", "pa-merida"],
    "cargo_args": ["build", "--release", "--locked"],
    "jobs": 6,
}
NAME_RULE = "release name must be two lowercase words joined by '-' (johnny-five) or v0.x[.y] (v0.3, v0.3.1)"
TAG_RE = re.compile(r"^(?:[a-z]+-[a-z]+|v0\.\d+(?:\.\d+)?)$")
SAFE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
RESERVED = {"repo", "current", "prime-agent", "buildbot.toml"}


class BuildbotError(Exception):
    pass


# ---------- names, quoting, config ----------

def check_tag_name(name: str) -> str:
    if not TAG_RE.match(name):
        raise BuildbotError(f"bad tag name {name!r}: {NAME_RULE}")
    return name


def check_release_name(name: str) -> str:
    if "/" in name or ".." in name or not SAFE_RE.match(name):
        raise BuildbotError(f"unsafe release name {name!r}")
    if name in RESERVED:
        raise BuildbotError(f"{name!r} is a reserved dir name")
    return name


def q(value: object) -> str:
    return shlex.quote(str(value))


def qpath(root: str, *parts: str) -> str:
    """Quote a path under root; a leading ~/ becomes "$HOME"/ so it still expands."""
    full = "/".join([root.rstrip("/"), *parts])
    if full == "~":
        return '"$HOME"'
    if full.startswith("~/"):
        return '"$HOME"/' + shlex.quote(full[2:])
    return shlex.quote(full)


def parse_config(text: str) -> dict:
    """Parse the tiny buildbot.toml (string, int, list-of-string values)."""
    try:
        import tomllib

        return tomllib.loads(text)
    except ImportError:
        out: dict = {}
        for line in text.splitlines():
            m = re.match(r"^\s*(\w+)\s*=\s*(.+?)\s*$", line)
            if not m:
                continue
            key, val = m.groups()
            if val.startswith("["):
                out[key] = re.findall(r'"([^"]*)"', val)
            elif val.startswith('"'):
                out[key] = val.strip('"')
            else:
                out[key] = int(val)
        return out


def merged_config(text: str | None) -> dict:
    cfg = dict(DEFAULTS)
    if text:
        cfg.update(parse_config(text))
    return cfg


PRELUDE = 'set -euo pipefail\nexport PATH="$HOME/.cargo/bin:$PATH"\n'


def read_config_script(root: str) -> str:
    return PRELUDE + f"cat {qpath(root, 'buildbot.toml')} 2>/dev/null || true\n"


# ---------- BUILD.txt (format of scripts/stamp-release.sh, plus '# name:') ----------

def build_txt(commit: str, branch: str, dirty: bool, version: str, built_at: str,
              name: str, sha_lines: list[tuple[str, str]]) -> str:
    lines = [
        f"# commit: {commit}",
        f"# branch: {branch}",
        f"# dirty: {'yes' if dirty else 'no'}",
        f"# version: {version}",
        f"# built_at: {built_at}",
        "# written_by: buildbot.py",
        f"# name: {name}",
    ]
    lines += [f"{digest}  {bin_name}" for digest, bin_name in sha_lines]
    return "\n".join(lines) + "\n"


# ---------- remote scripts (pure: values in, script text out) ----------

def status_script(root: str) -> str:
    return PRELUDE + f"""cd {qpath(root)}
cur=$(readlink current 2>/dev/null || true)
printf '%-28s %-20s %-10s %-6s %s\\n' DIR TAG SHA BUILT CURRENT
for d in */; do
  d=${{d%/}}
  [ "$d" = repo ] && continue
  [ -e "$d/.git" ] || continue
  tag=$(git -C "$d" describe --exact-match --tags HEAD 2>/dev/null || echo -)
  sha=$(git -C "$d" rev-parse --short=9 HEAD 2>/dev/null || echo -)
  built=no; [ -f "$d/out/BUILD.txt" ] && built=yes
  mark=; [ "$d" = "$cur" ] && mark='<- current'
  printf '%-28s %-20s %-10s %-6s %s\\n' "$d" "$tag" "$sha" "$built" "$mark"
done
echo "current -> ${{cur:-(none)}}"
"""


def fetch_script(root: str, repo: str, name: str) -> str:
    return PRELUDE + f"""NAME={q(name)}
cd {qpath(root)}
if git -C {q(repo)} remote get-url origin >/dev/null 2>&1; then
  git -C {q(repo)} fetch origin tag {q(name)} --no-tags
else
  echo "no origin remote: skipping fetch"
fi
want=$(git -C {q(repo)} rev-parse {q('refs/tags/' + name + '^{commit}')})
if [ -e {q(name)} ]; then
  have=$(git -C {q(name)} rev-parse HEAD)
  [ "$have" = "$want" ] || {{ echo "ERROR: $NAME exists at $have, tag is $want" >&2; exit 1; }}
  echo "$NAME: worktree present at $have"
else
  git -C {q(repo)} worktree add --detach "$PWD"/{q(name)} {q('refs/tags/' + name)}
  echo "$NAME: worktree added at $want"
fi
"""


def build_start_script(root: str, name: str, cargo_args: list[str], jobs: int) -> str:
    cargo = " ".join(q(a) for a in cargo_args)
    target = qpath(root, name, "target")
    return PRELUDE + f"""cd {qpath(root)}
for p in */build.pid; do
  [ -f "$p" ] || continue
  if kill -0 "$(cat "$p")" 2>/dev/null; then
    echo "ERROR: a build is already running ($p, pid $(cat "$p")); one cargo at a time" >&2; exit 1
  fi
done
cd {q(name)}
rm -f build.pid
export CARGO_TARGET_DIR={target}
nohup setsid cargo {cargo} -j {int(jobs)} >build.log 2>&1 </dev/null &
echo $! >build.pid
echo "started pid $(cat build.pid)"
"""


def build_poll_script(root: str, name: str) -> str:
    return PRELUDE + f"""cd {qpath(root, name)}
if [ -f build.pid ] && kill -0 "$(cat build.pid)" 2>/dev/null; then echo RUNNING; else echo DONE; fi
tail -n 3 build.log 2>/dev/null || true
"""


def collect_script(root: str, name: str, bins: list[str]) -> str:
    """Copy the built binaries to out/ and print facts as key=value lines."""
    bl = " ".join(q(b) for b in bins)
    return PRELUDE + f"""cd {qpath(root, name)}
[ ! -e out/BUILD.txt ] || {{ echo "ERROR: out/BUILD.txt exists; refusing" >&2; exit 1; }}
for b in {bl}; do
  [ -f "target/release/$b" ] || {{ echo "ERROR: target/release/$b missing; build first" >&2; exit 1; }}
done
mkdir -p out
for b in {bl}; do cp -p "target/release/$b" "out/$b"; done
echo "commit=$(git rev-parse HEAD)"
echo "branch=$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo unknown)"
if [ -n "$(git status --porcelain 2>/dev/null)" ]; then echo dirty=yes; else echo dirty=no; fi
v=$(awk '/^\\[workspace.package\\]/{{f=1;next}} /^\\[/{{f=0}} f && /^version/{{gsub(/.*= *"|".*/,"");print;exit}}' Cargo.toml 2>/dev/null || true)
echo "version=${{v:-unknown}}"
newest=$(cd out && stat -c %Y {bl} | sort -n | tail -1)
echo "built_at=$(date -u -d "@$newest" +%Y-%m-%dT%H:%M:%SZ)"
for b in {bl}; do (cd out && sha256sum "$b" | sed 's/^/sha=/'); done
"""


def write_build_txt_script(root: str, name: str) -> str:
    return PRELUDE + f"""cd {qpath(root, name, 'out')}
set -o noclobber
cat >BUILD.txt
sha256sum -c --ignore-missing BUILD.txt >/dev/null
echo "BUILD.txt written and verified"
"""


def point_script(root: str, name: str) -> str:
    return PRELUDE + f"""NAME={q(name)}
cd {qpath(root)}
[ -f {q(name + '/out/BUILD.txt')} ] || {{ echo "ERROR: $NAME/out/BUILD.txt missing; collect first" >&2; exit 1; }}
ln -sfn {q(name)} current
echo "current -> $(readlink current)"
"""


def prune_target_script(root: str, name: str, yes: bool) -> str:
    target = qpath(root, name, "target")
    act = f"rm -rf -- {target}\necho deleted" if yes else 'echo "dry run: pass --yes to delete"'
    return PRELUDE + f"""cd {qpath(root, name)}
[ -d target ] && [ ! -L target ] || {{ echo "no target/ here"; exit 0; }}
if [ -f build.pid ] && kill -0 "$(cat build.pid)" 2>/dev/null; then echo "ERROR: build running" >&2; exit 1; fi
du -sh target
{act}
"""


def migrate_script(root: str, yes: bool) -> str:
    do = "" if yes else "DRY=1"
    return PRELUDE + f"""{do}
DRY=${{DRY:-0}}
cd {qpath(root)}
run() {{ if [ "$DRY" = 1 ]; then echo "[dry-run] $*"; else echo "+ $*"; "$@"; fi; }}
[ -d prime-agent/.git ] || {{ echo "ERROR: prime-agent/ repo not found (already migrated?)" >&2; exit 1; }}
[ ! -e repo ] || {{ echo "ERROR: repo/ already exists" >&2; exit 1; }}
bad=$(git -C prime-agent status --porcelain | grep -Ev '^\\?\\? target/?$' || true)
[ -z "$bad" ] || {{ echo "ERROR: prime-agent is dirty:" >&2; echo "$bad" >&2; exit 1; }}
if [ -e prime-agent-release-next ]; then
  bad=$(git -C prime-agent-release-next status --porcelain || true)
  [ -z "$bad" ] || {{ echo "ERROR: prime-agent-release-next is dirty:" >&2; echo "$bad" >&2; exit 1; }}
  run git -C prime-agent worktree remove prime-agent-release-next
fi
# Make main available BEFORE anything is renamed or deleted, so a failure leaves the old layout intact.
run git -C prime-agent fetch origin main
if [ "$DRY" != 1 ]; then git -C prime-agent rev-parse -q --verify origin/main >/dev/null || {{ echo "ERROR: origin/main missing after fetch" >&2; exit 1; }}; fi
run git -C prime-agent checkout -B main origin/main
run mv prime-agent repo
run rm -rf -- repo/target
echo "migrate done (DRY=$DRY)"
"""


# ---------- runner ----------

def run_remote(host: str, script: str, stdin_extra: str = "", capture: bool = False) -> subprocess.CompletedProcess:
    if os.environ.get("PA_BUILDBOT_RUNNER") == "local":
        cmd = ["bash", "-s"]
    else:
        cmd = ["ssh", "-o", "BatchMode=yes", host, "bash", "-s"]
    return subprocess.run(cmd, input=script + stdin_extra, text=True, capture_output=capture)


def remote(host: str, script: str, stdin_extra: str = "") -> str:
    r = run_remote(host, script, stdin_extra, capture=True)
    sys.stderr.write(r.stderr)
    if r.returncode != 0:
        raise BuildbotError(f"remote step failed (exit {r.returncode})")
    return r.stdout


def load_config(a) -> dict:
    return merged_config(remote(a.host, read_config_script(a.root)))


# ---------- add-only checks ----------

def default_dest() -> str:
    env = os.environ.get("PA_RELEASES_DIR")
    if env:
        return env
    cfg = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "prime-agent" / "releases-dir"
    if cfg.is_file():
        first = cfg.read_text().splitlines()
        if first and first[0].strip():
            return first[0].strip()
    return "/mnt/data/releases/prime-agent"


def check_drop_free(dest: str, name: str) -> Path:
    drop = Path(dest) / name
    if drop.exists():
        raise BuildbotError(f"drop dir exists, add-only: {drop}")
    return drop


def git_out(repo: str, *args: str) -> str:
    r = subprocess.run(["git", "-C", repo, *args], text=True, capture_output=True)
    if r.returncode != 0:
        raise BuildbotError(f"git {' '.join(args)} failed: {r.stderr.strip()}")
    return r.stdout.strip()


# ---------- subcommands ----------

def cmd_status(a) -> None:
    sys.stdout.write(remote(a.host, status_script(a.root)))


def cmd_tag(a) -> None:
    check_tag_name(a.name)
    ref = f"refs/tags/{a.name}"
    if subprocess.run(["git", "-C", a.repo, "rev-parse", "-q", "--verify", ref],
                      capture_output=True).returncode == 0:
        raise BuildbotError(f"tag {a.name} already exists locally")
    if git_out(a.repo, "ls-remote", "--tags", "origin", ref):
        raise BuildbotError(f"tag {a.name} already exists on origin")
    sha = git_out(a.repo, "rev-parse", f"{a.rev}^{{commit}}")
    git_out(a.repo, "tag", "-a", a.name, sha, "-m", f"release {a.name}")
    git_out(a.repo, "push", "origin", ref)
    print(f"{a.name} -> {sha}")


def cmd_fetch(a, cfg=None) -> None:
    check_release_name(a.name)
    cfg = cfg or load_config(a)
    sys.stdout.write(remote(a.host, fetch_script(a.root, cfg["repo"], a.name)))


def cmd_build(a) -> None:
    check_release_name(a.name)
    cfg = load_config(a)
    cmd_fetch(a, cfg)
    sys.stdout.write(remote(a.host, build_start_script(a.root, a.name, cfg["cargo_args"], cfg["jobs"])))
    print(f"follow: ssh {a.host} tail -f {a.root}/{a.name}/build.log")
    if a.wait:
        while True:
            out = remote(a.host, build_poll_script(a.root, a.name))
            if out.startswith("DONE"):
                print(out.split("\n", 1)[1], end="")
                break
            time.sleep(a.poll)


def cmd_collect(a) -> None:
    check_release_name(a.name)
    dest = a.dest or default_dest()
    drop = check_drop_free(dest, a.name)
    cfg = load_config(a)
    facts = remote(a.host, collect_script(a.root, a.name, cfg["bins"]))
    kv = dict(line.split("=", 1) for line in facts.splitlines() if "=" in line and not line.startswith("sha="))
    shas = [tuple(line[4:].split("  ", 1)) for line in facts.splitlines() if line.startswith("sha=")]
    text = build_txt(kv["commit"], kv["branch"], kv["dirty"] == "yes", kv["version"],
                     kv["built_at"], a.name, shas)
    sys.stdout.write(remote(a.host, write_build_txt_script(a.root, a.name), text))
    src = f"{a.root}/{a.name}/out/"
    if os.environ.get("PA_BUILDBOT_RUNNER") != "local":
        src = f"{a.host}:{src}"
    elif src.startswith("~/"):
        src = str(Path.home() / src[2:])
    drop.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["rsync", "-a", src, f"{drop}/"], check=True)
    print(f"collected into {drop}")


def cmd_point(a) -> None:
    check_release_name(a.name)
    sys.stdout.write(remote(a.host, point_script(a.root, a.name)))


def cmd_prune(a) -> None:
    check_release_name(a.name)
    sys.stdout.write(remote(a.host, prune_target_script(a.root, a.name, a.yes)))


def cmd_migrate(a) -> None:
    sys.stdout.write(remote(a.host, migrate_script(a.root, a.yes)))


# ---------- selftest ----------

class SelfTest(unittest.TestCase):
    def test_names(self):
        for ok in ["johnny-five", "v0.3", "v0.3.1"]:
            check_tag_name(ok)
        for bad in ["a", "a-b-c", "Johnny-five", "v1.0", "v0", "a/b", "x..y", "", "-a-b", "a b-c"]:
            with self.assertRaises(BuildbotError, msg=bad):
                check_tag_name(bad)
        for bad in ["a/b", "..", "a..b", "repo", "current", "-x", "a b", ""]:
            with self.assertRaises(BuildbotError, msg=bad):
                check_release_name(bad)

    def test_build_txt(self):
        txt = build_txt("c" * 40, "HEAD", False, "0.1.0", "2026-01-01T00:00:00Z", "johnny-five",
                        [("a" * 64, "prime-agent")])
        self.assertEqual(txt, "# commit: " + "c" * 40 + "\n# branch: HEAD\n# dirty: no\n# version: 0.1.0\n"
                         "# built_at: 2026-01-01T00:00:00Z\n# written_by: buildbot.py\n# name: johnny-five\n"
                         + "a" * 64 + "  prime-agent\n")

    def test_quoting(self):
        odd = "x'; touch PWNED; echo '$(touch PWNED2)"
        with tempfile.TemporaryDirectory() as d:
            for s in [fetch_script(d, "repo", odd), point_script(d, odd), prune_target_script(d, odd, True),
                      collect_script(d, odd, ["b;c"]), build_start_script(d, odd, ["build", "x y"], 6)]:
                subprocess.run(["bash", "-s"], input=s, text=True, capture_output=True, cwd=d)
            self.assertEqual(os.listdir(d), [])
        self.assertFalse(os.path.exists("PWNED") or os.path.exists("PWNED2"))
        self.assertEqual(qpath("~/Projects/buildbot", "x y"), '"$HOME"/\'Projects/buildbot/x y\'')
        self.assertEqual(qpath("/a b"), "'/a b'")

    def test_script_shape(self):
        s = build_start_script("/r", "n", ["build", "--release", "--locked"], 6)
        self.assertIn("CARGO_TARGET_DIR=/r/n/target", s)
        self.assertIn("cargo build --release --locked -j 6", s)
        self.assertIn("one cargo at a time", s)
        self.assertIn("rm -rf -- /r/n/target", prune_target_script("/r", "n", True))
        self.assertNotIn("rm -rf", prune_target_script("/r", "n", False))
        self.assertNotIn("--force", fetch_script("/r", "repo", "n"))

    def test_add_only(self):
        with tempfile.TemporaryDirectory() as d:
            check_drop_free(d, "x")
            (Path(d) / "x").mkdir()
            with self.assertRaises(BuildbotError):
                check_drop_free(d, "x")

    def test_config(self):
        self.assertEqual(merged_config(None), DEFAULTS)
        self.assertEqual(merged_config('jobs = 2\nbins = ["a"]')["bins"], ["a"])


def sh(*cmd, cwd=None):
    return subprocess.run(cmd, cwd=cwd, check=True, text=True, capture_output=True).stdout


def migrate_e2e() -> None:
    """migrate on the real old layout: repo has NO local main, only origin/main (the mbpro case)."""
    os.environ["PA_BUILDBOT_RUNNER"] = "local"
    env = ["-c", "user.name=t", "-c", "user.email=t@t"]
    with tempfile.TemporaryDirectory() as d:
        origin = f"{d}/origin.git"
        sh("git", "init", "-q", "--bare", "-b", "main", origin)
        seed = f"{d}/seed"
        sh("git", "init", "-q", "-b", "main", seed)
        Path(seed, "f").write_text("1")
        sh("git", "-C", seed, "add", ".")
        sh("git", "-C", seed, *env, "commit", "-qm", "c1")
        sh("git", "-C", seed, "remote", "add", "origin", origin)
        sh("git", "-C", seed, "push", "-q", "origin", "main")
        sh("git", "-C", seed, "checkout", "-q", "-b", "release/next")
        sh("git", "-C", seed, "push", "-q", "origin", "release/next")
        root = f"{d}/bb"
        os.makedirs(root)
        old = f"{root}/prime-agent"
        sh("git", "clone", "-q", "-b", "release/next", origin, old)  # no local main
        sh("git", "-C", old, "update-ref", "-d", "refs/remotes/origin/main")  # mbpro had no origin/main either
        assert sh("git", "-C", old, "branch", "--list", "main").strip() == ""
        os.makedirs(f"{old}/target")
        Path(old, "target/x").write_text("x")
        a = argparse.Namespace(host="x", root=root, yes=False)
        cmd_migrate(a)  # dry run changes nothing
        assert os.path.isdir(old) and not os.path.exists(f"{root}/repo")
        a.yes = True
        cmd_migrate(a)
        assert not os.path.exists(old) and os.path.isdir(f"{root}/repo/.git")
        assert not os.path.exists(f"{root}/repo/target")
        assert sh("git", "-C", f"{root}/repo", "branch", "--show-current").strip() == "main"
        # failure leaves the old layout intact: origin without main
        root2 = f"{d}/bb2"
        os.makedirs(root2)
        old2 = f"{root2}/prime-agent"
        sh("git", "clone", "-q", "-b", "release/next", origin, old2)
        sh("git", "-C", old2, "remote", "set-url", "origin", f"{d}/nonexistent.git")
        a2 = argparse.Namespace(host="x", root=root2, yes=True)
        try:
            cmd_migrate(a2)
            raise AssertionError("migrate should have failed")
        except BuildbotError:
            pass
        assert os.path.isdir(old2) and not os.path.exists(f"{root2}/repo"), "failed migrate must not move anything"
    print("migrate e2e OK")


def local_e2e() -> None:
    """status/fetch/build-poll/point/prune/migrate against a temp root, no ssh."""
    os.environ["PA_BUILDBOT_RUNNER"] = "local"
    with tempfile.TemporaryDirectory() as d:
        root = f"{d}/bb"
        os.makedirs(root)
        repo = f"{root}/repo"
        sh("git", "init", "-q", "-b", "main", repo)
        env = ["-c", "user.name=t", "-c", "user.email=t@t"]
        Path(repo, "Cargo.toml").write_text('[workspace.package]\nversion = "9.9.9"\n')
        sh("git", "-C", repo, "add", ".")
        sh("git", "-C", repo, *env, "commit", "-qm", "c1")
        sh("git", "-C", repo, *env, "tag", "-a", "johnny-five", "-m", "t")
        a = argparse.Namespace(host="x", root=root, name="johnny-five", wait=False, poll=1, yes=False, dest=None)
        cmd_fetch(a, merged_config(None))
        cmd_fetch(a, merged_config(None))  # idempotent
        rel = f"{root}/johnny-five"
        assert os.path.isdir(rel)
        # collect needs binaries: fake a build
        os.makedirs(f"{rel}/target/release")
        for b in DEFAULTS["bins"]:
            Path(rel, "target/release", b).write_text(b)
        a.dest = f"{d}/drops"
        os.environ["HOME"] = d  # rsync src ~ handling stays inside temp
        cmd_collect(a)
        assert Path(a.dest, "johnny-five", "BUILD.txt").is_file()
        txt = Path(a.dest, "johnny-five", "BUILD.txt").read_text()
        assert "# version: 9.9.9" in txt and "# name: johnny-five" in txt, txt
        try:
            cmd_collect(a)
            raise AssertionError("second collect must refuse")
        except BuildbotError:
            pass
        cmd_point(a)
        assert os.readlink(f"{root}/current") == "johnny-five"
        import io, contextlib
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            cmd_status(a)
        assert "johnny-five" in buf.getvalue() and "<- current" in buf.getvalue(), buf.getvalue()
        cmd_prune(a)
        assert os.path.isdir(f"{rel}/target")  # dry run
        a.yes = True
        cmd_prune(a)
        assert not os.path.exists(f"{rel}/target") and os.path.isfile(f"{rel}/out/BUILD.txt")
        # point refuses without BUILD.txt
        a.name = "other-name"
        try:
            cmd_point(a)
            raise AssertionError("point must refuse")
        except BuildbotError:
            pass
    print("local e2e OK")


def selftest() -> int:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(SelfTest)
    res = unittest.TextTestRunner(verbosity=1).run(suite)
    if not res.wasSuccessful():
        return 1
    local_e2e()
    migrate_e2e()
    return 0


# ---------- cli ----------

def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="prime-agent build server helper")
    p.add_argument("--selftest", action="store_true")
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--host", default=DEFAULT_HOST)
    common.add_argument("--root", default=DEFAULT_ROOT)
    sub = p.add_subparsers(dest="cmd")
    sub.add_parser("status", parents=[common]).set_defaults(fn=cmd_status)
    t = sub.add_parser("tag", parents=[common], help="create + push an annotated tag (local, add-only)")
    t.add_argument("name")
    t.add_argument("rev", nargs="?", default="HEAD")
    t.add_argument("--repo", default=".")
    t.set_defaults(fn=cmd_tag)
    for n, fn in [("fetch", cmd_fetch), ("build", cmd_build), ("collect", cmd_collect),
                  ("point", cmd_point), ("prune-target", cmd_prune)]:
        s = sub.add_parser(n, parents=[common])
        s.add_argument("name")
        s.set_defaults(fn=fn)
        if n == "build":
            s.add_argument("--wait", action="store_true")
            s.add_argument("--poll", type=int, default=15)
        if n == "collect":
            s.add_argument("--dest")
        if n == "prune-target":
            s.add_argument("--yes", action="store_true")
    m = sub.add_parser("migrate", parents=[common], help="old layout -> repo/ (dry run unless --yes)")
    m.add_argument("--yes", action="store_true")
    m.set_defaults(fn=cmd_migrate)
    return p


def main(argv: list[str] | None = None) -> int:
    p = parser()
    a = p.parse_args(argv)
    if a.selftest:
        return selftest()
    if not a.cmd:
        p.print_help()
        return 2
    try:
        a.fn(a)
    except BuildbotError as e:
        print(f"ERROR: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
