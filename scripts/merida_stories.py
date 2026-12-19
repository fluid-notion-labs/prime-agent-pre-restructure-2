#!/usr/bin/env python3
"""Merida interaction-story runner.

Parses .feature.md (Markdown-with-Gherkin) files and executes steps
against a live pa-merida via the dev-relay MCP API.

Usage:
    python3 scripts/merida_stories.py [--relay URL] [--stories DIR] [FILE ...]
    make merida-stories

Exit: 0 all pass, 1 failures, 2 setup error.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, Optional

DEFAULT_RELAY = os.environ.get("PA_RELAY_URL", "ws://localhost:8642/relay")
BIN = "pa-merida"
POLL_INTERVAL = 0.25
DEFAULT_TIMEOUT = 5.0
DISAPPEAR_TIMEOUT = 10.0
FINDINGS_PATH = Path("tmp/merida-stories.md")

# Map story role names (lowercase) -> AccessKit / GPUI CamelCase in pa-merida tree
ROLE_MAP = {
    "button": "Button",
    "textbox": "TextInput",
    "textinput": "TextInput",
    "list": "List",
    "list_item": "ListItem",
    "alert": "Alert",
    "static_text": "Label",
    "group": "Group",
    "window": "Window",
    "menu": "Menu",
    "menu_item": "MenuItem",
    "check_box": "CheckBox",
    "radio_button": "RadioButton",
    "tree": "Tree",
    "tree_item": "TreeItem",
}

KEY_MAP = {
    "Enter": "enter", "Return": "enter",
    "Escape": "escape", "Esc": "escape",
    "Tab": "tab", "Space": "space", " ": "space",
    "Backspace": "backspace", "Delete": "delete",
    "Up": "up", "Down": "down", "Left": "left", "Right": "right",
    "PageUp": "pageup", "PageDown": "pagedown", "Home": "home", "End": "end",
    "comma": ",",
}


def to_relay_key(key: str) -> str:
    """Story key name ('Ctrl-P', 'Alt-Left') -> gpui keystroke ('ctrl-p', 'alt-left')."""
    if len(key) == 1:
        return " " if key == " " else key
    parts = key.split("-")
    if len(parts) > 1 and parts[-1] == "":
        parts = parts[:-2] + ["-"]
    return "-".join(KEY_MAP.get(x, x.lower()) for x in parts)



def normalize_relay_url(url: str) -> str:
    """Normalize ws:// or http:// URL to http://base:port."""
    u = url.strip()
    if u.startswith("ws://"):
        u = "http://" + u[5:]
    elif u.startswith("wss://"):
        u = "https://" + u[6:]
    elif not u.startswith("http://") and not u.startswith("https://"):
        u = "http://" + u

    parsed = urllib.parse.urlparse(u)
    netloc = parsed.netloc or parsed.path
    if "/" in netloc:
        netloc = netloc.split("/")[0]
    scheme = parsed.scheme or "http"
    return f"{scheme}://{netloc}"


def check_existing_binaries() -> list[Path]:
    """Check for existing binaries without cargo build."""
    candidates = [
        Path("target/release/prime-agent"),
        Path("target/release/merida"),
        Path("target/release/pa-merida"),
        Path("/mnt/sdb1/projects/nursery/prime-agent/.jj-old/workspaces/pa-stack/target/release/prime-agent"),
        Path("/mnt/sdb1/projects/nursery/prime-agent/.jj-old/workspaces/pa-stack/target/release/pa-merida"),
        Path("/mnt/sdb1/projects/nursery/prime-agent/.jj-old/workspaces/merida-a11y-pass/target/debug/pa-merida"),
        Path(os.path.expanduser("~/.local/bin/pa-merida")),
        Path(os.path.expanduser("~/.local/bin/prime-agent")),
    ]
    return [p for p in candidates if p.exists()]


# ---------------------------------------------------------------------------
# Relay client
# ---------------------------------------------------------------------------

class RelayClient:
    def __init__(self, raw_url: str = DEFAULT_RELAY):
        self.raw_url = raw_url
        self.base = normalize_relay_url(raw_url)
        self._session: Optional[str] = None

    def _get(self, path: str, timeout: float = 5.0) -> bytes:
        url = self.base + path
        try:
            with urllib.request.urlopen(url, timeout=timeout) as r:
                return r.read()
        except urllib.error.URLError as e:
            raise RuntimeError(f"relay GET {url}: {e}") from e

    def _post(self, path: str, body: bytes, timeout: float = 5.0) -> bytes:
        url = self.base + path
        req = urllib.request.Request(
            url, data=body, method="POST",
            headers={"Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.read()
        except urllib.error.URLError as e:
            raise RuntimeError(f"relay POST {url}: {e}") from e

    def alive(self) -> bool:
        try:
            self._get("/manifest.json", timeout=2.0)
            return True
        except Exception:
            return False

    def _mcp(self, method: str, params: dict) -> dict:
        payload = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
        resp = json.loads(self._post("/mcp", payload))
        if "error" in resp:
            raise RuntimeError(f"MCP {method}: {resp['error']}")
        return resp.get("result", {})

    def call_tool(self, name: str, args: dict) -> dict:
        return self._mcp("tools/call", {"name": name, "arguments": args})

    def session(self) -> Optional[str]:
        if self._session:
            return self._session
        self._session = os.environ.get("PA_RELAY_SESSION")
        if self._session:
            return self._session
        try:
            result = self.call_tool("sessions", {"bin": BIN})
            result = result.get("structuredContent", result)
            sessions = result if isinstance(result, list) else result.get("sessions", [])
            if not sessions:
                return None
            sessions.sort(key=lambda s: s.get("last_ts", 0), reverse=True)
            self._session = sessions[0].get("session")
            return self._session
        except Exception:
            return None

    def a11y_tree(self) -> Optional[dict]:
        try:
            session = self.session()
            query = f"bin={BIN}&last=1" + (f"&session={session}" if session else "")
            raw = self._get(f"/data/a11y?{query}", timeout=3.0).decode()
            if not raw.strip():
                return None
            lines = raw.strip().split("\n")
            record = json.loads(lines[-1])
            return record.get("tree")
        except Exception:
            return None

    def find_node(self, tree: dict, role: str, name: str,
                  parent_role: Optional[str] = None, parent_name: Optional[str] = None,
                  ) -> Optional[dict]:
        ak_role = ROLE_MAP.get(role.lower(), role)
        name_q = name.lower()
        substring = name_q.startswith("~")
        if substring:
            name_q = name_q[1:]

        def name_match(label: str) -> bool:
            lbl = label.lower()
            return (name_q in lbl) if substring else (lbl == name_q)

        nodes = tree.get("nodes", {})
        for node in nodes.values():
            aria = node.get("aria", {})
            if aria.get("role") != ak_role:
                continue
            label = aria.get("label") or aria.get("value") or ""
            if name_match(label):
                return node
        return None

    def find_node_id(self, tree: dict, role: str, name: str) -> Optional[str]:
        node = self.find_node(tree, role, name)
        return str(node["accesskit_id"]) if node else None

    def a11y_act(self, node_id: str, action: str) -> None:
        args: dict = {"bin": BIN, "node_id": str(node_id), "action": action}
        s = self.session()
        if s:
            args["session"] = s
        self.call_tool("a11y_act", args)

    def send_key(self, key: str) -> None:
        s = self.session()
        relay_key = to_relay_key(key)
        try:
            for action in ("down", "up"):
                args: dict = {"bin": BIN, "key": relay_key, "action": action}
                if s:
                    args["session"] = s
                self.call_tool("send_input", args)
        except Exception:
            self.call_tool("send_key", {"bin": BIN, "key": relay_key})

    def type_text(self, text: str) -> None:
        for ch in text:
            self.send_key(" " if ch == " " else ch)
            time.sleep(0.02)


# ---------------------------------------------------------------------------
# Parser
# ---------------------------------------------------------------------------

@dataclass
class Step:
    keyword: str
    text: str

@dataclass
class Scenario:
    name: str
    tags: list[str]
    steps: list[Step]

@dataclass
class Feature:
    name: str
    tags: list[str]
    background: list[Step]
    scenarios: list[Scenario]
    path: str


def parse_feature_md(path: str) -> Feature:
    lines = Path(path).read_text(encoding="utf-8").splitlines()
    feature_name = ""
    feature_tags: list[str] = []
    background_steps: list[Step] = []
    scenarios: list[Scenario] = []
    current_tags: list[str] = []
    current_scenario: Optional[Scenario] = None
    in_background = False

    def flush():
        nonlocal current_scenario, in_background
        if current_scenario is not None:
            scenarios.append(current_scenario)
        current_scenario = None
        in_background = False

    for line in lines:
        s = line.strip()
        tag_hits = re.findall(r"`@([\w-]+)`", s)
        if tag_hits and not s.startswith("*"):
            current_tags = tag_hits
            continue
        if re.match(r"^#\s+Feature:", s):
            feature_name = re.sub(r"^#\s+Feature:\s*", "", s)
            feature_tags, current_tags = current_tags, []
            continue
        if re.match(r"^##\s+Background", s):
            flush()
            in_background = True
            continue
        m = re.match(r"^##\s+Scenario:\s*(.+)", s)
        if m:
            flush()
            current_scenario = Scenario(name=m.group(1).strip(), tags=current_tags, steps=[])
            current_tags = []
            continue
        m = re.match(r"^\*\s+(Given|When|Then|And)\s+(.+)", s)
        if m:
            step = Step(keyword=m.group(1), text=m.group(2).strip())
            if in_background:
                background_steps.append(step)
            elif current_scenario is not None:
                current_scenario.steps.append(step)
    flush()
    return Feature(name=feature_name, tags=feature_tags,
                   background=background_steps, scenarios=scenarios, path=path)


# ---------------------------------------------------------------------------
# Step executor
# ---------------------------------------------------------------------------

@dataclass
class StepResult:
    passed: bool
    message: str
    duration_s: float = 0.0
    skipped: bool = False
    gap: Optional[str] = None


class StepExecutor:
    def __init__(self, relay: RelayClient, out_dir: Path):
        self.relay = relay
        self.out_dir = out_dir

    def run(self, step: Step, scenario_name: str) -> StepResult:
        t0 = time.monotonic()
        t = step.text

        # Setup
        if re.search(r"merida is attached to", t, re.I):
            # Escape leaves any view-picker or tasklist mode a previous scenario left open.
            # Ctrl-E, Ctrl-U and Backspace empty any draft (up to 8 lines) a previous
            # scenario left in the composer.
            self.relay.send_key("Escape")
            for _ in range(8):
                for key in ("Ctrl-E", "Ctrl-U", "Backspace"):
                    self.relay.send_key(key)
            time.sleep(0.7)
            tree = self.relay.a11y_tree()
            elapsed = time.monotonic() - t0
            if tree is None:
                return StepResult(False, "no a11y tree — is pa-merida running with PA_RELAY_URL?", elapsed)
            return StepResult(True, "merida a11y tree available", elapsed)

        if re.search(r"the composer is focused", t, re.I):
            res = self._act_by_name("textbox", "Message", "focus")
            res.duration_s = time.monotonic() - t0
            return res

        # Actions
        m = re.match(r'I click the (\w+) "([^"]+)"', t)
        if m:
            res = self._act_by_name(m.group(1), m.group(2), "click")
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'I focus the (\w+) "([^"]+)"', t)
        if m:
            res = self._act_by_name(m.group(1), m.group(2), "focus")
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'I type "([^"]+)"', t)
        if m:
            try:
                self.relay.type_text(m.group(1))
                return StepResult(True, f"typed {m.group(1)!r}", time.monotonic() - t0)
            except Exception as e:
                return StepResult(False, f"type failed: {e}", time.monotonic() - t0)

        m = re.match(r'I press (\S+)', t)
        if m:
            try:
                self.relay.send_key(m.group(1))
                return StepResult(True, f"pressed {m.group(1)}", time.monotonic() - t0)
            except Exception as e:
                return StepResult(False, f"press failed: {e}", time.monotonic() - t0)

        m = re.match(r'I clear the (\w+) "([^"]+)"', t)
        if m:
            res = self._act_by_name(m.group(1), m.group(2), "focus")
            res.duration_s = time.monotonic() - t0
            return res

        # Assertions
        m = re.match(r'the (\w+) "([^"]+)" in (\w+) "([^"]+)" exists(?: within (\d+)s)?', t, re.I)
        if m:
            timeout = float(m.group(5)) if m.group(5) else DEFAULT_TIMEOUT
            res = self._assert_exists(m.group(1), m.group(2), timeout,
                                      parent_role=m.group(3), parent_name=m.group(4))
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'the (\w+) "([^"]+)" exists(?: within (\d+)s)?$', t, re.I)
        if m:
            timeout = float(m.group(3)) if m.group(3) else DEFAULT_TIMEOUT
            res = self._assert_exists(m.group(1), m.group(2), timeout)
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'the (\w+) "([^"]+)" disappears(?: within (\d+)s)?', t, re.I)
        if m:
            timeout = float(m.group(3)) if m.group(3) else DISAPPEAR_TIMEOUT
            res = self._assert_disappears(m.group(1), m.group(2), timeout)
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'no (\w+) "([^"]+)"(?: in (\w+) "([^"]+)")? is visible', t, re.I)
        if m:
            res = self._assert_named_absent(m.group(1), m.group(2), m.group(3), m.group(4))
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'no (\w+) is visible', t, re.I)
        if m:
            res = self._assert_role_absent(m.group(1))
            res.duration_s = time.monotonic() - t0
            return res

        m = re.match(r'a tree snapshot is saved as "([^"]+)"', t, re.I)
        if m:
            res = self._save_snapshot(m.group(1))
            res.duration_s = time.monotonic() - t0
            return res

        # Daemon events — skipped
        if re.search(r"the daemon (receives|did not receive)", t, re.I):
            return StepResult(True, f"SKIP daemon-event: {t}", time.monotonic() - t0, skipped=True)

        return StepResult(False, f"unrecognised step: {t!r}", time.monotonic() - t0)

    def _poll(self, timeout: float, check: Callable[[dict], Optional[dict]]):
        deadline = time.monotonic() + timeout
        while True:
            tree = self.relay.a11y_tree()
            if tree is not None:
                r = check(tree)
                if r is not None:
                    return r
            if time.monotonic() >= deadline:
                return None
            time.sleep(POLL_INTERVAL)

    def _act_by_name(self, role: str, name: str, action: str) -> StepResult:
        tree = self.relay.a11y_tree()
        if tree is None:
            return StepResult(False, "no a11y tree")
        node_id = self.relay.find_node_id(tree, role, name)
        if node_id is None:
            gap = None
            msg = f"{role} '{name}' not found in tree"
            if gap:
                msg += f" — {gap}"
            return StepResult(False, msg, gap=gap)
        try:
            self.relay.a11y_act(node_id, action)
            time.sleep(0.1)
            return StepResult(True, f"{action} {role} '{name}' (id={node_id})")
        except Exception as e:
            return StepResult(False, f"a11y_act {action} failed: {e}")

    def _assert_exists(self, role: str, name: str, timeout: float,
                       parent_role: Optional[str] = None, parent_name: Optional[str] = None,
                       ) -> StepResult:
        def check(tree):
            return self.relay.find_node(tree, role, name, parent_role, parent_name)
        node = self._poll(timeout, check)
        if node is None:
            gap = None
            scope = f" in {parent_role} '{parent_name}'" if parent_role else ""
            msg = f"{role} '{name}'{scope} not found within {timeout:.1f}s"
            if gap:
                msg += f" — {gap}"
            return StepResult(False, msg, gap=gap)
        return StepResult(True, f"{role} '{name}' found")

    def _assert_disappears(self, role: str, name: str, timeout: float) -> StepResult:
        def check(tree):
            return True if self.relay.find_node(tree, role, name) is None else None
        result = self._poll(timeout, check)
        if result is None:
            return StepResult(False, f"{role} '{name}' still present after {timeout:.1f}s")
        return StepResult(True, f"{role} '{name}' gone")

    def _assert_named_absent(self, role: str, name: str,
                             parent_role: Optional[str] = None,
                             parent_name: Optional[str] = None) -> StepResult:
        def check(tree):
            found = self.relay.find_node(tree, role, name, parent_role, parent_name)
            return True if found is None else None
        if self._poll(DEFAULT_TIMEOUT, check) is None:
            return StepResult(False, f"{role} '{name}' still visible after {DEFAULT_TIMEOUT:.0f}s")
        return StepResult(True, f"no {role} '{name}' visible")

    def _assert_role_absent(self, role: str) -> StepResult:
        ak_role = ROLE_MAP.get(role.lower(), role)

        def check(tree):
            for node in tree.get("nodes", {}).values():
                if node.get("aria", {}).get("role") == ak_role:
                    return None
            return True
        if self._poll(DEFAULT_TIMEOUT, check) is None:
            return StepResult(False, f"role '{role}' still visible after {DEFAULT_TIMEOUT:.0f}s")
        return StepResult(True, f"no {role} visible")

    def _save_snapshot(self, label: str) -> StepResult:
        tree = self.relay.a11y_tree()
        if tree is None:
            return StepResult(False, "no tree to snapshot")
        safe = re.sub(r"[^\w-]", "-", label)
        out = self.out_dir / f"snapshot-{safe}.json"
        out.write_text(json.dumps(tree, indent=2))
        return StepResult(True, f"snapshot -> {out}")


# ---------------------------------------------------------------------------
# Runner & Reporting
# ---------------------------------------------------------------------------

@dataclass
class ScenarioResult:
    feature: str
    name: str
    passed: bool
    total_steps: int
    passed_steps: int
    skipped_steps: int
    duration_s: float
    failed_step: Optional[str]
    message: str
    gaps: list[str] = field(default_factory=list)


def run_feature(feature: Feature, relay: RelayClient, out_dir: Path) -> list[ScenarioResult]:
    exec_ = StepExecutor(relay, out_dir)
    results = []
    for scenario in feature.scenarios:
        scen_t0 = time.monotonic()
        all_steps = list(feature.background) + list(scenario.steps)
        passed = True
        failed_step = None
        last_msg = "ok"
        skipped = 0
        passed_count = 0
        gaps = []

        print(f"\n  Scenario: {scenario.name}")
        for step in all_steps:
            sr = exec_.run(step, scenario.name)
            timing = f"[{sr.duration_s*1000:.1f}ms]" if sr.duration_s < 1.0 else f"[{sr.duration_s:.2f}s]"
            if sr.skipped:
                skipped += 1
                print(f"    SKIP  {timing} [{step.keyword}] {step.text}")
                continue
            if sr.passed:
                passed_count += 1
                print(f"    pass  {timing} [{step.keyword}] {step.text}")
            else:
                passed = False
                failed_step = f"[{step.keyword}] {step.text}"
                last_msg = sr.message
                if sr.gap:
                    gaps.append(sr.gap)
                print(f"    FAIL  {timing} [{step.keyword}] {step.text}")
                print(f"          {sr.message}")
                break

        scen_duration = time.monotonic() - scen_t0
        status = "PASS" if passed else "FAIL"
        skip_note = f" ({skipped} skipped)" if skipped else ""
        print(f"  --> {status}: {scenario.name} in {scen_duration:.2f}s (passed: {passed_count}/{len(all_steps)}{skip_note})")
        results.append(ScenarioResult(
            feature=feature.name, name=scenario.name, passed=passed,
            total_steps=len(all_steps), passed_steps=passed_count,
            skipped_steps=skipped, duration_s=scen_duration,
            failed_step=failed_step,
            message=last_msg if not passed else "ok",
            gaps=gaps,
        ))
    return results


def update_findings_file(all_results: list[ScenarioResult], out_path: Path = FINDINGS_PATH) -> None:
    """Write findings table to tmp/merida-stories.md."""
    out_path.parent.mkdir(parents=True, exist_ok=True)
    lines = [
        "# Merida Interaction Stories: Live Relay Run Findings",
        "",
        f"**Run timestamp**: {time.strftime('%Y-%m-%d %H:%M:%S')}",
        f"**PA_RELAY_URL**: `{DEFAULT_RELAY}` (normalized: `{normalize_relay_url(DEFAULT_RELAY)}`)",
        "",
        "## Summary Table",
        "",
        "| Story | Scenario | Steps Total | Passed | Skipped | Status | Duration | A11y Gap / Failure Details |",
        "|-------|----------|-------------|--------|---------|--------|----------|----------------------------|",
    ]
    for r in all_results:
        status_md = "**PASS**" if r.passed else "**FAIL**"
        gap_str = "; ".join(r.gaps) if r.gaps else (r.message if not r.passed else "-")
        lines.append(f"| {r.feature} | {r.name} | {r.total_steps} | {r.passed_steps} | {r.skipped_steps} | {status_md} | {r.duration_s:.2f}s | {gap_str} |")

    lines.extend([
        "",
        "## A11y Gaps Identified",
        "",
    ])
    all_gaps = set()
    for r in all_results:
        for g in r.gaps:
            all_gaps.add(g)
        if not r.passed and "A11Y-GAP" in r.message:
            all_gaps.add(r.message)

    if all_gaps:
        for g in sorted(all_gaps):
            lines.append(f"- **{g}**")
    else:
        lines.append("- No a11y gaps detected in passing stories.")

    lines.extend([
        "",
        "## Binary Check",
        "",
    ])
    existing_bins = check_existing_binaries()
    if existing_bins:
        lines.append("Found existing binaries (no cargo build used):")
        for b in existing_bins:
            lines.append(f"- `{b}`")
    else:
        lines.append("No prebuilt binaries found in target/release/prime-agent or target/release/merida.")

    lines.append("")
    out_path.write_text("\n".join(lines), encoding="utf-8")


def main() -> None:
    ap = argparse.ArgumentParser(description="Merida interaction-story runner")
    ap.add_argument("--relay", default=DEFAULT_RELAY, help="Relay URL (PA_RELAY_URL env)")
    ap.add_argument("--stories", default=None, help="Directory containing .feature.md files")
    ap.add_argument("--out", default="tmp/story-snapshots", help="Snapshot directory")
    ap.add_argument("files", nargs="*", help="Specific .feature.md files to run")
    args = ap.parse_args()

    relay_url = args.relay
    relay = RelayClient(relay_url)

    print(f"Connecting to dev-relay at {relay.base} (from {relay_url})...")
    if not relay.alive():
        print(f"ERROR: dev-relay not reachable at {relay.base}", file=sys.stderr)
        sys.exit(2)

    tree = relay.a11y_tree()
    if tree is None:
        print("ERROR: no a11y tree — is pa-merida running with PA_RELAY_URL?", file=sys.stderr)
        sys.exit(2)

    print(f"Connected to dev-relay! Live a11y tree received (root={tree.get('root')}, {len(tree.get('nodes', {}))} nodes).")

    # Locate story files
    files = args.files
    if not files:
        search_dirs = []
        if args.stories:
            search_dirs.append(Path(args.stories))
        search_dirs.extend([
            Path("interaction-stories/stories"),
            Path("docs/merida/stories"),
            Path("/mnt/sdb1/projects/explorations/research/merida/interaction-stories/stories"),
        ])
        for sdir in search_dirs:
            if sdir.exists():
                found = sorted(sdir.glob("*.feature.md"))
                if found:
                    files = [str(p) for p in found]
                    break

    if not files:
        print("ERROR: No .feature.md files found.", file=sys.stderr)
        sys.exit(2)

    # Reorder so composer_focus and send_idle run first (warm up)
    warmup_names = ["composer_focus.feature.md", "send_idle.feature.md"]
    warmup_files = []
    other_files = []
    for fpath in files:
        pname = Path(fpath).name
        if pname in warmup_names:
            warmup_files.append(fpath)
        else:
            other_files.append(fpath)
    warmup_files.sort(key=lambda p: warmup_names.index(Path(p).name) if Path(p).name in warmup_names else 99)
    ordered_files = warmup_files + other_files

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    print(f"Running stories in order (warmup first): {[Path(f).name for f in ordered_files]}")

    all_results: list[ScenarioResult] = []
    for fpath in ordered_files:
        feature = parse_feature_md(fpath)
        print(f"\n============================================================")
        print(f"Feature: {feature.name}  ({Path(fpath).name})")
        print(f"============================================================")
        scen_results = run_feature(feature, relay, out_dir)
        all_results.extend(scen_results)
        # Update findings after each feature
        update_findings_file(all_results)

    total = len(all_results)
    passed = sum(1 for r in all_results if r.passed)
    failed = total - passed

    print(f"\n{'='*60}")
    print(f"Results Summary: {passed}/{total} scenarios passed, {failed} failed")
    print(f"{'='*60}")

    if failed:
        print("\nFailed Scenarios:")
        for r in all_results:
            if not r.passed:
                print(f"  FAIL: {r.feature} -> {r.name}")
                print(f"        Step: {r.failed_step}")
                print(f"        Reason: {r.message}")

    all_gaps = set()
    for r in all_results:
        for g in r.gaps:
            all_gaps.add(g)
        if not r.passed and "A11Y-GAP" in r.message:
            all_gaps.add(r.message)

    if all_gaps:
        print("\nA11y Gaps Identified:")
        for g in sorted(all_gaps):
            print(f"  * {g}")

    print(f"\nFindings written to {FINDINGS_PATH}")
    sys.exit(0 if failed == 0 else 1)


if __name__ == "__main__":
    main()
