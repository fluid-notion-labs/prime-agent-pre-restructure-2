# Merida Interaction Story Language

**Status of this document**: ported from `feat/merida-stubd` and adjusted for the current stack (`pa-merida` with `StatusBar`, `SidebarView`, `TranscriptView`, `Composer`, `SettingsMenu`, `ViewPicker`, `TasksPanel`). Sections 6.3 and 6.4 (cucumber-rs hooks and a `pa-merida-tests` crate) were never built and are kept only as history. The runner that exists today is the headless gpui test `crates/pa-merida/tests/a11y_headless.rs` plus the stub daemon `pa-merida-stubd`. No story file has been run by a story runner yet.

A BDD-flavoured description language for testing merida through its accessibility tree and daemon event stream. Files use **Markdown with Gherkin** (MDG) format: `.feature.md` extension, renders as plain Markdown, executable by the runner.

---

## 1. File format

MDG is a strict superset of GitHub Flavoured Markdown. Keywords are Markdown headers; steps are list items.

```
# Feature: <name>

Prose context (ignored by runner, kept for living docs).

## Background

* Given …        ← runs before every Scenario in the Feature

## Scenario: <name>
`@tag1` `@tag2`

* Given …
* When …
* Then …
* And …
```

Rules:
- `# Feature` heading is required (one per file).
- `## Background` runs before every Scenario (after `before` hooks).
- `## Scenario` starts a new test case; tags on the line above.
- Steps are `* <keyword> <text>` list items — `Given`, `When`, `Then`, `And`.
- Prose paragraphs between steps are ignored.
- A fenced code block inside a step is a docstring argument.

---

## 2. Step verbs

### Setup (Given)

| Step text | Meaning |
|---|---|
| `merida is attached to an idle session` | daemon session exists, no turn in progress |
| `merida is attached to a busy session` | daemon session exists, a turn is mid-flight |
| `the composer is focused` | textbox "Message" has focus |

### Actions (When / And)

| Step text | Relay call |
|---|---|
| `I click the <role> "<name>"` | `a11y_action click <node_id>` |
| `I focus the <role> "<name>"` | `a11y_action focus <node_id>` |
| `I type "<text>"` | keyboard input (see §5) |
| `I press <key>` | keyboard input (Enter, Escape, Tab, …) |
| `I clear the <role> "<name>"` | focus + select-all + delete |

### Assertions (Then / And)

| Step text | Meaning |
|---|---|
| `the <role> "<name>" exists` | node present in tree snapshot |
| `the <role> "<name>" exists within <N>s` | poll tree until found, timeout N s |
| `the <role> "<name>" in <role> "<parent>" exists within <N>s` | scoped lookup |
| `the <role> "<name>" disappears within <N>s` | poll until absent |
| `no <role> is visible` | no node with that role in tree |
| `the daemon receives a <event> event` | daemon event log check (default 5 s) |
| `the daemon receives a <event> event within <N>s` | with explicit timeout |
| `the daemon did not receive a <event> event` | negative check after 1 s drain |
| `a tree snapshot is saved as "<label>"` | capture tree JSON for evidence |

### Role names

Taken from the AccessKit `Role` enum as used by gpui:
`button`, `textbox`, `list`, `list_item`, `alert`, `label`, `status`, `tree`, `tree_item`, `group`, `window`, `menu`, `menu_item`, `check_box`, `radio_button`.

Current stack: connection text, `Thinking`, and the build name are `label` nodes (not `static_text`). The status bar itself is `status "Status: <Connecting|Connected|Disconnected>, build: <name>"` (the socket path is hidden from the bar, S0 facets decision). The turn error is `alert "<message>"` with a child `button "Dismiss"`.

---

## 3. Target syntax (locating nodes)

A node is identified by **role + accessible name**:

```
<role> "<name>"
```

Examples: `button "Send"`, `textbox "Message"`, `list_item "hello world"`.

For disambiguation, scope to a named container:

```
<role> "<name>" in <role> "<parent>"
```

Example: `list_item "hello world" in list "Transcript"`.

Nodes are resolved at step execution time by walking the tree JSON received from `dev_relay` (`/data/a11y`). Name matching is case-sensitive exact match by default; prefix with `~` for substring: `list_item ~"hello"`.

---

## 4. Waits and timeouts

The runner polls the a11y tree (500 ms cadence, matching `dev_relay`'s push rate) until the assertion passes or the timeout expires. Default timeout: **5 s** for `exists`, **10 s** for `disappears`, **5 s** for daemon events. Override per step: `within <N>s`.

Timeout on failure: save a tree snapshot labelled `<scenario>-failed-<step>` before reporting the error.

---

## 5. Daemon event checks

The runner subscribes to daemon events independently of `dev_relay` (separate IPC/HTTP connection to the pa-daemon). Two kinds of daemon check exist. (1) Commands merida sent: the stub log records each command, for example `prompt`. (2) Session events merida received, matched by wire `type`: `agent_start`, `message_start`, `message_update`, `message_end`, `turn_end`, `agent_end`. The names `prompt_queued`, `prompt_success`, `prompt_error`, `turn_started`, `turn_finished` from the first draft are NOT wire events and must not be used. The older stub fixtures still emit `turn_started`; that is a fixture bug, see `acceptance/README.md`. Events accumulate per scenario; assertions drain from the front of the queue.

---

## 5b. Story header

Every story has a `**Status**:` line after the Feature title: `written`, `needs-runner`, `needs-code`, or `out-of-scope-in-this-stack`. Acceptance stories (`acceptance/`) also carry a header table, see `acceptance/README.md`.

---

## 6. Setup and teardown

### 6.1  Background keyword

Use `Background` for steps shared across all scenarios in a feature. Background steps run after the `before` hook, before each scenario's own steps.

```markdown
## Background

* Given merida is attached to an idle session
```

### 6.2  Tags and fixtures

Tag a scenario to request a specific fixture:

```markdown
`@busy-session`

## Scenario: Send while busy
```

Recognised fixture tags:

| Tag | Fixture |
|---|---|
| `@idle-session` | default; starts daemon with a fresh idle session |
| `@busy-session` | starts daemon, injects a long-running turn before the scenario |
| `@no-session` | starts daemon with no session attached |
| `@offline` | daemon started with no network, models stubbed |
| `@stub:<name>` | start `pa-merida-stubd` with `crates/pa-merida/fixtures/stubd/<name>.json` (names in `stub-map.json`: `offline` = turn-error, `busy-reject`) |
| `@real-daemon` | needs a real `prime-agent` daemon on an isolated socket |

### 6.3  Before and After hooks (Rust)

cucumber-rs exposes one `before` and one `after` hook per `Cucumber` builder. Both receive `(&Feature, Option<&Rule>, &Scenario, &mut World)`. Tags on the scenario are available via `scenario.tags`, so a single hook function dispatches to the right fixture.

```rust
// hooks/fixtures.rs
pub async fn before_hook(
    _feat: &Feature,
    _rule: Option<&Rule>,
    scenario: &Scenario,
    world: &mut MeridaWorld,
) {
    // Start an isolated pa-daemon on a free port.
    let daemon = spawn_daemon().await;

    // Launch merida with PA_RELAY_URL pointed at dev-relay.
    let merida = spawn_merida(&daemon, &world.relay_url).await;

    if scenario.tags.iter().any(|t| t == "busy-session") {
        inject_busy_turn(&daemon).await;
    }

    world.daemon = Some(daemon);
    world.merida = Some(merida);
}

pub async fn after_hook(
    _feat: &Feature,
    _rule: Option<&Rule>,
    scenario: &Scenario,
    finished: &ScenarioFinished,
    world: Option<&mut MeridaWorld>,
) {
    if let Some(w) = world {
        if matches!(finished, ScenarioFinished::StepFailed(..)) {
            // Save tree snapshot on failure.
            w.save_tree_snapshot(&format!("{}-failed", scenario.name)).await;
        }
        // Teardown in reverse order.
        if let Some(merida) = w.merida.take() { merida.kill().await; }
        if let Some(daemon) = w.daemon.take() { daemon.kill().await; }
    }
}
```

Registered on the builder:

```rust
MeridaWorld::cucumber()
    .before(|f, r, sc, w| Box::pin(before_hook(f, r, sc, w)))
    .after(|f, r, sc, fin, w| Box::pin(after_hook(f, r, sc, fin, w)))
    .run("tests/features")
    .await;
```

> **Limitation**: cucumber-rs accepts only one `before` and one `after` hook.
> All fixture logic must route through those two functions using tag dispatch.

### 6.4  File layout

```
crates/pa-merida-tests/
  Cargo.toml
  tests/
    run.rs                   ← integration test entry point (calls MeridaWorld::cucumber())
  features/
    send_idle.feature.md
    send_busy.feature.md
    attach_busy.feature.md
    composer_focus.feature.md
    send_error.feature.md
  steps/
    ui.rs                    ← Given/When/Then for a11y tree actions and assertions
    daemon.rs                ← Then steps for daemon event checks
  hooks/
    fixtures.rs              ← before_hook, after_hook, spawn_daemon, spawn_merida
  support/
    world.rs                 ← MeridaWorld struct (daemon handle, merida handle, relay client)
    relay.rs                 ← dev-relay HTTP client: poll tree, send actions
    daemon_events.rs         ← daemon event subscription and queue
```

---

## 7. Recommended runner approach

**Use cucumber-rs with a custom MDG parser** (not a standalone pulldown-cmark tool).

Reasons:
- cucumber-rs already provides async step dispatch, `World`, tag filtering, `before`/`after` hooks, and JUnit/pretty output — no reinvention.
- The custom `Parser` trait emits `Stream<Item = gherkin::Feature>`. A thin pulldown-cmark walk (Heading → keyword, ListItem → step text) produces those structs cleanly.
- MDG files render as normal Markdown in GitHub and VS Code — readable as a manual checklist today, executable by the runner tomorrow.
- Alternative (plain `.feature` + pulldown-cmark prose extractor) loses the living-doc rendering.

**cucumber-rs MDG support status.** Not built-in (open issue #309, Nov 2023). The custom Parser path is the intended extension point; no fork required.
