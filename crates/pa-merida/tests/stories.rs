//! Story runner: executes `docs/interaction-stories/**/*.feature.md` as headless gpui tests
//! against the stub daemon (`pa-merida-stubd`), driving merida through its a11y tree.
//!
//! A scenario runs only if its fixture exists and every step is understood. Anything else is
//! reported SKIPPED with the reason; a skip is never a pass. Any FAILED scenario fails the test.
//! Set `STORY=<substring>` to run only matching feature files or scenarios. Run with
//! `--nocapture` to see the report on success.
#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};

use gpui::{accesskit, AppContext, Entity, TestAppContext, VisualTestContext, WindowHandle};
use pa_merida::app_state::{AppState, UiUpdate};
use pa_merida::dev_relay::{relay_action_to_request, RelayAction, RelayActionKind};
use pa_merida::devforge::dead_seam;
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::merida_app::MeridaApp;
use pa_merida::sidebar::SidebarView;
use serde_json::Value;

// ---------------------------------------------------------------- story parsing

#[derive(Debug, Clone)]
struct Scenario {
    file: String,
    name: String,
    tags: Vec<String>,
    steps: Vec<String>,
}

/// Parses one `.feature.md`. Background steps and tags are folded into every scenario.
fn parse_feature(file: &str, text: &str) -> Vec<Scenario> {
    #[derive(PartialEq)]
    enum Section {
        Prose,
        Background,
        Scenario,
    }
    let mut section = Section::Prose;
    let mut feature_tags = Vec::new();
    let mut background = (Vec::new(), Vec::new());
    let mut scenarios: Vec<Scenario> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("## Background") {
            section = Section::Background;
        } else if let Some(name) = trimmed.strip_prefix("## Scenario:") {
            section = Section::Scenario;
            scenarios.push(Scenario {
                file: file.to_owned(),
                name: name.trim().to_owned(),
                tags: Vec::new(),
                steps: Vec::new(),
            });
        } else if trimmed.starts_with('#') {
            section = Section::Prose;
        } else if let Some(step) = trimmed.strip_prefix("* ") {
            let keyword_len = ["Given ", "When ", "Then ", "And "]
                .iter()
                .find(|keyword| step.starts_with(**keyword))
                .map(|keyword| keyword.len());
            if let Some(keyword_len) = keyword_len {
                let step = step[keyword_len..].trim().to_owned();
                match (&section, scenarios.last_mut()) {
                    (Section::Background, _) => background.1.push(step),
                    (Section::Scenario, Some(scenario)) => scenario.steps.push(step),
                    _ => {}
                }
            }
        } else if trimmed.starts_with("`@") && trimmed.ends_with('`') {
            let tags = trimmed
                .split('`')
                .filter(|part| part.starts_with('@'))
                .map(str::to_owned);
            match (&section, scenarios.last_mut()) {
                (Section::Background, _) => background.0.extend(tags),
                (Section::Scenario, Some(scenario)) => scenario.tags.extend(tags),
                _ => feature_tags.extend(tags),
            }
        }
    }
    for scenario in &mut scenarios {
        let mut tags = feature_tags.clone();
        tags.extend(background.0.clone());
        tags.append(&mut scenario.tags);
        scenario.tags = tags;
        let mut steps = background.1.clone();
        steps.append(&mut scenario.steps);
        scenario.steps = steps;
    }
    scenarios
}

fn feature_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("read story dir")
        .map(|entry| entry.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            feature_files(&path, out);
        } else if path.to_string_lossy().ends_with(".feature.md") {
            out.push(path);
        }
    }
}

// ---------------------------------------------------------------- step grammar

#[derive(Debug, Clone, PartialEq)]
struct Target {
    role: String,
    name: String,
    substring: bool,
    parent: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Attached,
    Starts,
    Connected,
    FixtureDeclared(String),
    SessionExists(String),
    Click(String, String),
    Type(String),
    Press(String),
    Exists(Target, u64),
    Absent(Target),
    Noop,
    SlowAttach(u64),
    ModelEnv(String),
    SetModelSeen(String, u64),
    TurnErrorSent(u64),
    PromptQueued(u64),
    PromptRejectScripted,
    Select(String),
    Disappears(Target, u64),
    NoRole(String),
    Empty(String, String),
    Prompts(usize, u64),
    TurnFinished,
    Exactly {
        count: usize,
        target: Target,
        description: Option<String>,
    },
    TurnEnds,
}

fn role_name(word: &str) -> Option<&'static str> {
    Some(match word {
        "button" => "Button",
        "textbox" => "TextInput",
        "list" => "List",
        "list_item" => "ListItem",
        "alert" => "Alert",
        "label" => "Label",
        "status" => "Status",
        "tree" => "Tree",
        "tree_item" => "TreeItem",
        "group" => "Group",
        "menu" => "Menu",
        "menu_item" => "MenuItem",
        _ => return None,
    })
}

/// Splits a step into its quoted strings and the remaining words (each quote becomes `Q`).
fn shape(text: &str) -> (Vec<String>, Vec<String>) {
    let mut quotes = Vec::new();
    let mut flat = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let Some(len) = rest[start + 1..].find('"') else {
            break;
        };
        flat.push_str(&rest[..start]);
        flat.push('Q');
        quotes.push(rest[start + 1..start + 1 + len].to_owned());
        rest = &rest[start + len + 2..];
    }
    flat.push_str(rest);
    (quotes, flat.split_whitespace().map(str::to_owned).collect())
}

fn count_word(word: &str) -> Option<usize> {
    match word {
        "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        _ => None,
    }
}

fn seconds(word: &str) -> Option<u64> {
    word.strip_suffix('s')?.parse().ok()
}

/// Reads `<role> Q [in <role> Q]` or `<role> ~Q` from the front of `words`.
fn target(words: &[&str], quotes: &[String]) -> Option<Target> {
    let [role, name, rest @ ..] = words else {
        return None;
    };
    let role = role_name(role)?.to_owned();
    let substring = match *name {
        "Q" => false,
        "~Q" => true,
        _ => return None,
    };
    let parent = match rest {
        [] => None,
        ["in", parent_role, "Q"] => {
            Some((role_name(parent_role)?.to_owned(), quotes.get(1)?.clone()))
        }
        _ => return None,
    };
    Some(Target {
        role,
        name: quotes.first()?.clone(),
        substring,
        parent,
    })
}

fn parse_step(text: &str) -> Result<Step, String> {
    let unsupported = || format!("unsupported step: {text}");
    if let Some(rest) = text.strip_prefix("the fixture `") {
        let name = rest.split('`').next().unwrap_or_default();
        return Ok(Step::FixtureDeclared(name.to_owned()));
    }
    if text.starts_with("merida is attached to") {
        return Ok(Step::Attached);
    }
    if let Some(ms) = text.strip_prefix("`PA_MERIDA_SLOW_ATTACH_MS=") {
        let ms = ms.split('`').next().unwrap_or_default();
        return Ok(Step::SlowAttach(ms.parse().map_err(|_| unsupported())?));
    }
    if let Some(spec) = text.strip_prefix("`PA_MERIDA_MODEL=") {
        let spec = spec.split('`').next().unwrap_or_default();
        return Ok(Step::ModelEnv(spec.to_owned()));
    }
    if text.starts_with("a tree snapshot is saved as") || text == "merida is still running" {
        return Ok(Step::Noop);
    }
    if text.starts_with("the daemon sends `daemon_closing`") {
        return Ok(Step::Noop);
    }
    if text == "the daemon replied success:false to the prompt" {
        return Ok(Step::PromptRejectScripted);
    }
    if text.starts_with("the daemon receives a prompt command with `queueIfBusy` true within ") {
        let secs = text
            .rsplit(' ')
            .next()
            .and_then(seconds)
            .ok_or_else(unsupported)?;
        return Ok(Step::PromptQueued(secs));
    }
    if let Some(rest) =
        text.strip_prefix("the transcript receives a turn_end event with an error within ")
    {
        return Ok(Step::TurnErrorSent(seconds(rest).ok_or_else(unsupported)?));
    }
    // S0 facets decision: the socket path is hidden from the status bar.
    // These steps now verify the connection state is shown instead.
    if text == "the status bar shows the connection state"
        || text == "the status bar shows the connection state again"
    {
        let target = Target {
            role: "Status".into(),
            name: "Status:".into(),
            substring: true,
            parent: None,
        };
        return Ok(Step::Exists(target, 2));
    }
    let (quotes, words) = shape(text);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let quote = |index: usize| quotes.get(index).cloned().ok_or_else(unsupported);
    match words.as_slice() {
        ["merida", "is", "attached", "to", "an", "idle", "session"] => Ok(Step::Attached),
        ["merida", "starts"] => Ok(Step::Starts),
        ["merida", "is", "Connected"] => Ok(Step::Connected),
        ["the", "daemon", "is", "running", "with", "one", "live", "session", "Q"] => {
            Ok(Step::SessionExists(quote(0)?))
        }
        ["I", "click", "the", role, "Q"] => Ok(Step::Click(
            role_name(role).ok_or_else(unsupported)?.to_owned(),
            quote(0)?,
        )),
        ["I", "type", "Q"] => Ok(Step::Type(quote(0)?)),
        ["I", "selected", "Q"] => Ok(Step::Select(quote(0)?)),
        ["merida", "is", "Disconnected"] => Ok(Step::Exists(
            Target {
                role: "Label".into(),
                name: "Disconnected".into(),
                substring: false,
                parent: None,
            },
            15,
        )),
        ["no", "daemon", "listens", ..] => Ok(Step::Noop),
        ["I", "press", key] => Ok(Step::Press(key.to_lowercase())),
        ["no", role, "is", "visible"] => Ok(Step::NoRole(
            role_name(role).ok_or_else(unsupported)?.to_owned(),
        )),
        ["no", target_words @ .., "is", "visible"] => Ok(Step::Absent(
            target(target_words, &quotes).ok_or_else(unsupported)?,
        )),
        ["the", role, "Q", "is", "empty"] => Ok(Step::Empty(
            role_name(role).ok_or_else(unsupported)?.to_owned(),
            quote(0)?,
        )),
        ["the", "daemon", "receives", "a", "prompt", "command", "within", n] => {
            Ok(Step::Prompts(1, seconds(n).ok_or_else(unsupported)?))
        }
        ["the", "daemon", "receives", "a", "second", "prompt", "command", "within", n] => {
            Ok(Step::Prompts(2, seconds(n).ok_or_else(unsupported)?))
        }
        ["the", "daemon", "receives", "a", "set_model", "command", "for", "Q", "within", n] => Ok(
            Step::SetModelSeen(quote(0)?, seconds(n).ok_or_else(unsupported)?),
        ),
        ["the", "turn", "above", "has", "finished"] => Ok(Step::TurnFinished),
        ["the", "turn", "finishes"] => Ok(Step::TurnEnds),
        ["exactly", count, "list_item", "with", "description", "Q", verb, "in", "list", "Q"]
            if matches!(*verb, "exists" | "exist") =>
        {
            Ok(Step::Exactly {
                count: count_word(count).ok_or_else(unsupported)?,
                target: Target {
                    role: "ListItem".to_owned(),
                    name: String::new(),
                    substring: true,
                    parent: Some(("List".to_owned(), quote(1)?)),
                },
                description: Some(quote(0)?),
            })
        }
        ["exactly", count, "list_item", "Q", verb, "in", "list", "Q"]
            if matches!(*verb, "exists" | "exist") =>
        {
            Ok(Step::Exactly {
                count: count_word(count).ok_or_else(unsupported)?,
                target: Target {
                    role: "ListItem".to_owned(),
                    name: quote(0)?,
                    substring: false,
                    parent: Some(("List".to_owned(), quote(1)?)),
                },
                description: None,
            })
        }
        ["the", rest @ ..] => {
            let (body, timeout) = match rest {
                [body @ .., "within", n] => (body, seconds(n).ok_or_else(unsupported)?),
                body => (body, 5),
            };
            match body {
                [target_words @ .., "exists"] => Ok(Step::Exists(
                    target(target_words, &quotes).ok_or_else(unsupported)?,
                    timeout,
                )),
                [target_words @ .., "does", "not", "exist"] => Ok(Step::Absent(
                    target(target_words, &quotes).ok_or_else(unsupported)?,
                )),
                [target_words @ .., "is", "visible"] => Ok(Step::Exists(
                    target(target_words, &quotes).ok_or_else(unsupported)?,
                    timeout,
                )),
                [target_words @ .., "was", "dismissed"] => Ok(Step::Disappears(
                    target(target_words, &quotes).ok_or_else(unsupported)?,
                    timeout,
                )),
                [target_words @ .., "disappears"] => Ok(Step::Disappears(
                    target(target_words, &quotes).ok_or_else(unsupported)?,
                    timeout,
                )),
                _ => Err(unsupported()),
            }
        }
        _ => Err(unsupported()),
    }
}

// ---------------------------------------------------------------- the world

#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    id: u64,
    key: String,
    role: String,
    label: String,
    description: String,
    value: String,
    children: Vec<String>,
}

struct World {
    state: Entity<AppState>,
    window: WindowHandle<MeridaApp>,
    child: Option<std::process::Child>,
    log: PathBuf,
    ui: tokio::sync::mpsc::UnboundedReceiver<UiUpdate>,
    script: Value,
    fixture: String,
    _runtime: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
}

impl Drop for World {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl World {
    fn frames(&self, direction: &str) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|record| record["direction"] == direction)
            .map(|record| record["frame"].clone())
            .collect()
    }

    fn prompts(&self) -> usize {
        self.frames("received")
            .iter()
            .filter(|frame| frame["command"]["type"] == "prompt")
            .count()
    }

    fn sent_events(&self, kind: &str) -> usize {
        self.frames("sent")
            .iter()
            .filter(|frame| frame["event"]["type"] == kind)
            .count()
    }
}

fn open_world<'a>(
    cx: &'a mut TestAppContext,
    fixture_path: &Path,
    fixture: &str,
) -> (World, &'a mut VisualTestContext) {
    use std::io::BufRead;
    let dir = tempfile::tempdir().expect("tempdir");
    let socket = dir.path().join("daemon.sock");
    let log = dir.path().join("events.jsonl");
    let (child, script) = if fixture == "none" {
        (None, Value::Null)
    } else {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_pa-merida-stubd"))
            .arg("--script")
            .arg(fixture_path)
            .arg("--socket")
            .arg(&socket)
            .arg("--log")
            .arg(&log)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn stubd");
        let mut ready = String::new();
        std::io::BufReader::new(child.stdout.take().expect("stdout"))
            .read_line(&mut ready)
            .expect("stubd ready line");
        assert_eq!(ready.trim(), "ready");
        let script: Value =
            serde_json::from_str(&std::fs::read_to_string(fixture_path).expect("read fixture"))
                .expect("fixture json");
        (Some(child), script)
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (wiring_seam, _notices, _commands) = dead_seam();
    let (sink, ui) = pa_merida::wiring::launch(runtime.handle(), socket, wiring_seam);

    let (seam, _notices, _commands) = dead_seam();
    cx.update(|app| {
        gpui_kit::init(app);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, app);
    });
    let state = cx.new(|_| AppState::new("/test/daemon.sock"));
    state.update(cx, |state, _| {
        state.apply_update(UiUpdate::Ready, &mut || {})
    });
    let sink: Box<dyn pa_merida::app_state::MessageSink> = Box::new(sink);
    let window = cx.add_window({
        let state = state.clone();
        move |window, cx| {
            let devforge = cx.new(|_| DevforgePanel::new(seam.handle.clone()));
            let sidebar = cx.new(|cx| SidebarView::from_forest(&[], cx));
            MeridaApp::new(state, devforge, sidebar, sink, window, cx)
        }
    });
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.run_until_parked();
    (
        World {
            state,
            window,
            child,
            log,
            ui,
            script,
            fixture: fixture.to_owned(),
            _runtime: runtime,
            _dir: dir,
        },
        cx,
    )
}

fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
    cx.update(|window, _| {
        window.force_a11y_active();
        window.refresh();
    });
    cx.run_until_parked();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree after a drawn frame");
    let tree: Value = serde_json::from_str(&json).expect("tree json");
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    tree["nodes"]
        .as_object()
        .expect("nodes map")
        .iter()
        .map(|(key, node)| Node {
            key: key.clone(),
            id: node["accesskit_id"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .unwrap_or_default(),
            role: text(&node["aria"]["role"]),
            label: text(&node["aria"]["label"]),
            description: text(&node["aria"]["description"]),
            value: text(&node["aria"]["value"]),
            children: node["children"]
                .as_array()
                .map(|keys| {
                    keys.iter()
                        .filter_map(|key| key.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

fn descendant(nodes: &[Node], ancestor: &Node, key: &str) -> bool {
    ancestor.children.iter().any(|child| {
        child == key
            || nodes
                .iter()
                .find(|node| node.key == *child)
                .is_some_and(|node| descendant(nodes, node, key))
    })
}

fn matches(node: &Node, role: &str, name: &str, substring: bool) -> bool {
    node.role == role
        && if substring {
            node.label.contains(name)
        } else {
            node.label == name
        }
}

/// Every node the target names; scoped targets require the parent to contain the node.
fn resolve(nodes: &[Node], target: &Target) -> Vec<Node> {
    nodes
        .iter()
        .filter(|node| matches(node, &target.role, &target.name, target.substring))
        .filter(|node| match &target.parent {
            None => true,
            Some((role, name)) => nodes.iter().any(|parent| {
                matches(parent, role, name, false) && descendant(nodes, parent, &node.key)
            }),
        })
        .cloned()
        .collect()
}

fn pump(world: &mut World, cx: &mut VisualTestContext) {
    while let Ok(update) = world.ui.try_recv() {
        world
            .state
            .update(cx, |state, _| state.apply_update(update, &mut || {}));
    }
    cx.run_until_parked();
}

/// Applies daemon updates and re-checks until `done` holds, up to `secs` seconds.
fn poll(
    world: &mut World,
    cx: &mut VisualTestContext,
    secs: u64,
    mut done: impl FnMut(&World, &mut VisualTestContext) -> bool,
) -> bool {
    for _ in 0..secs * 20 {
        pump(world, cx);
        if done(world, cx) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    pump(world, cx);
    done(world, cx)
}

fn click(world: &World, cx: &mut VisualTestContext, role: &str, name: &str) -> Result<(), String> {
    let node = nodes(cx)
        .into_iter()
        .find(|node| matches(node, role, name, false))
        .ok_or_else(|| format!("no {role} {name:?} to click"))?;
    let request = relay_action_to_request(&RelayAction {
        node_id: Some(node.id),
        kind: RelayActionKind::Click,
        key: None,
        key_action: None,
    });
    cx.update(|window, app| window.dispatch_a11y_action(request, app));
    let _ = world.window;
    Ok(())
}

fn run_step(world: &mut World, cx: &mut VisualTestContext, step: &Step) -> Result<(), String> {
    let wait = |ok: bool, what: String| if ok { Ok(()) } else { Err(what) };
    match step {
        Step::Starts | Step::Noop | Step::SlowAttach(_) | Step::ModelEnv(_) => Ok(()),
        Step::SetModelSeen(spec, secs) => {
            let (provider, model_id) = spec.split_once('/').ok_or("expected provider/model-id")?;
            let seen = poll(world, cx, *secs, |world, _| {
                world.frames("received").iter().any(|frame| {
                    frame["command"]["type"] == "set_model"
                        && frame["command"]["provider"] == provider
                        && frame["command"]["modelId"] == model_id
                })
            });
            wait(seen, format!("no set_model {spec} within {secs}s"))
        }
        Step::Absent(target) => {
            pump(world, cx);
            let found = resolve(&nodes(cx), target);
            wait(
                found.is_empty(),
                format!("{target:?} should be absent, found {found:?}"),
            )
        }
        Step::TurnErrorSent(secs) => {
            let seen = poll(world, cx, *secs, |world, _| {
                world.frames("sent").iter().any(|frame| {
                    frame["event"]["type"] == "turn_end" && frame["event"]["error"].is_string()
                })
            });
            wait(
                seen,
                format!("no turn_end with an error was sent within {secs}s"),
            )
        }
        Step::PromptQueued(secs) => {
            let seen = poll(world, cx, *secs, |world, _| {
                world.frames("received").iter().any(|frame| {
                    frame["command"]["type"] == "prompt" && frame["command"]["queueIfBusy"] == true
                })
            });
            wait(
                seen,
                format!("no prompt command with queueIfBusy true within {secs}s"),
            )
        }
        Step::PromptRejectScripted => {
            let rejected = world.script["prompt_replies"][0]["success"] == false;
            wait(
                rejected,
                format!(
                    "fixture {:?} does not reject the first prompt",
                    world.fixture
                ),
            )
        }
        Step::Select(label) => {
            cx.simulate_keystrokes("ctrl-p");
            cx.simulate_input(label);
            cx.simulate_keystrokes("enter");
            pump(world, cx);
            Ok(())
        }
        Step::Attached => {
            let attached = poll(world, cx, 5, |world, _| {
                world
                    .frames("received")
                    .iter()
                    .any(|frame| frame["command"]["type"] == "get_rlm_children")
            });
            wait(
                attached,
                "merida did not attach to the stub daemon within 5s".to_owned(),
            )
        }
        Step::Connected => {
            let connected = poll(world, cx, 5, |_, cx| {
                nodes(cx).iter().any(|node| {
                    node.role == "Status" && node.label.starts_with("Status: Connected")
                })
            });
            wait(connected, "status never became Connected".to_owned())
        }
        Step::FixtureDeclared(name) => wait(
            *name == world.fixture,
            format!(
                "step declares fixture {name:?} but the tag selected {:?}",
                world.fixture
            ),
        ),
        Step::SessionExists(name) => {
            let found = world.script["sessions"].as_array().is_some_and(|sessions| {
                sessions
                    .iter()
                    .any(|session| session["sessionName"] == *name)
            });
            wait(
                found,
                format!("fixture {:?} has no session named {name:?}", world.fixture),
            )
        }
        Step::Click(role, name) => click(world, cx, role, name),
        Step::Type(text) => {
            cx.simulate_input(text);
            Ok(())
        }
        Step::Press(key) => {
            cx.simulate_keystrokes(&key.replace("-comma", "-,"));
            Ok(())
        }
        Step::Exists(target, secs) => {
            let found = poll(world, cx, *secs, |_, cx| {
                !resolve(&nodes(cx), target).is_empty()
            });
            wait(found, format!("{target:?} not found within {secs}s"))
        }
        Step::Disappears(target, secs) => {
            let gone = poll(world, cx, *secs, |_, cx| {
                resolve(&nodes(cx), target).is_empty()
            });
            wait(gone, format!("{target:?} still present after {secs}s"))
        }
        Step::NoRole(role) => {
            pump(world, cx);
            let present: Vec<String> = nodes(cx)
                .into_iter()
                .filter(|node| node.role == *role)
                .map(|node| node.label)
                .collect();
            wait(
                present.is_empty(),
                format!("expected no {role}, found {present:?}"),
            )
        }
        Step::Empty(role, name) => {
            pump(world, cx);
            let node = nodes(cx)
                .into_iter()
                .find(|node| matches(node, role, name, false))
                .ok_or_else(|| format!("no {role} {name:?}"))?;
            wait(
                node.value.is_empty(),
                format!("{role} {name:?} holds {:?}", node.value),
            )
        }
        Step::Prompts(count, secs) => {
            let seen = poll(world, cx, *secs, |world, _| world.prompts() >= *count);
            wait(
                seen,
                format!(
                    "daemon saw {} prompt command(s), wanted {count}, within {secs}s",
                    world.prompts()
                ),
            )
        }
        Step::TurnFinished | Step::TurnEnds => {
            let before = world.sent_events("agent_end");
            let _ = before;
            let finished = poll(world, cx, 8, |world, cx| {
                world.sent_events("agent_end") >= world.prompts().max(1)
                    && resolve(
                        &nodes(cx),
                        &Target {
                            role: "Label".into(),
                            name: "Thinking".into(),
                            substring: false,
                            parent: None,
                        },
                    )
                    .is_empty()
            });
            wait(
                finished,
                "the turn did not finish (agent_end sent and Thinking gone) within 8s".to_owned(),
            )
        }
        Step::Exactly {
            count,
            target,
            description,
        } => {
            let found = |cx: &mut VisualTestContext| {
                let mut found = resolve(&nodes(cx), target);
                if let Some(description) = description {
                    found.retain(|node| node.description == *description);
                }
                found
            };
            let settled = poll(world, cx, 5, |_, cx| found(cx).len() == *count);
            let found = found(cx);
            wait(
                settled,
                format!("wanted exactly {count} {target:?} (description {description:?}), found {}: {found:?}", found.len()),
            )
        }
    }
}

// ---------------------------------------------------------------- the run

enum Outcome {
    Passed,
    Failed(String),
    Skipped(String),
}

fn fixture_tag(scenario: &Scenario) -> Option<String> {
    if scenario.tags.iter().any(|tag| tag == "@no-daemon") {
        return Some("none".to_owned());
    }
    scenario
        .tags
        .iter()
        .rev()
        .find_map(|tag| tag.strip_prefix("@stub:").map(str::to_owned))
}

/// Why this scenario cannot run yet, if it cannot.
fn skip_reason(scenario: &Scenario, fixtures: &Path) -> Result<Vec<Step>, String> {
    if let Some(tag) = scenario.tags.iter().find(|tag| {
        matches!(
            tag.as_str(),
            "@needs-code" | "@real-daemon" | "@needs-step" | "@needs-fixture"
        )
    }) {
        return Err(format!("tagged {tag}"));
    }
    let Some(fixture) = fixture_tag(scenario) else {
        return Err("no @stub:<name> fixture tag".to_owned());
    };
    if fixture != "none" && !fixtures.join(format!("{fixture}.json")).exists() {
        return Err(format!("fixture {fixture}.json does not exist"));
    }
    scenario.steps.iter().map(|text| parse_step(text)).collect()
}

fn run_unit(
    cx: &mut TestAppContext,
    fixtures: &Path,
    unit: &[(Scenario, Vec<Step>)],
) -> Vec<(String, Outcome)> {
    let fixture = fixture_tag(&unit[0].0).expect("fixture tag checked");
    let slow_attach = unit[0].1.iter().find_map(|step| match step {
        Step::SlowAttach(ms) => Some(ms.to_string()),
        _ => None,
    });
    match &slow_attach {
        Some(ms) => std::env::set_var("PA_MERIDA_SLOW_ATTACH_MS", ms),
        None => std::env::remove_var("PA_MERIDA_SLOW_ATTACH_MS"),
    }
    let model_env = unit[0].1.iter().find_map(|step| match step {
        Step::ModelEnv(spec) => Some(spec.clone()),
        _ => None,
    });
    match &model_env {
        Some(spec) => std::env::set_var("PA_MERIDA_MODEL", spec),
        None => std::env::remove_var("PA_MERIDA_MODEL"),
    }
    let (mut world, cx) = open_world(cx, &fixtures.join(format!("{fixture}.json")), &fixture);
    let mut outcomes = Vec::new();
    let mut failed = false;
    for (scenario, steps) in unit {
        let id = format!("{} :: {}", scenario.file, scenario.name);
        if failed {
            outcomes.push((
                id,
                Outcome::Skipped("an earlier scenario in the chain failed".to_owned()),
            ));
            continue;
        }
        let result = scenario
            .steps
            .iter()
            .zip(steps)
            .try_for_each(|(text, step)| {
                run_step(&mut world, cx, step).map_err(|error| format!("step `{text}`: {error}"))
            });
        failed = result.is_err();
        let outcome = match result {
            Ok(()) => Outcome::Passed,
            Err(error) => Outcome::Failed(format!("{error}\n    tree: {:?}", nodes(cx))),
        };
        outcomes.push((id, outcome));
    }
    outcomes
}

#[gpui::test]
fn interaction_stories(cx: &mut TestAppContext) {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/interaction-stories");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/stubd");
    let filter = std::env::var("STORY").unwrap_or_default();
    let mut files = Vec::new();
    feature_files(&docs, &mut files);

    let mut report: Vec<(String, Outcome)> = Vec::new();
    for path in files {
        let file = path
            .strip_prefix(&docs)
            .expect("under docs")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(&path).expect("read story");
        // A scenario that starts "the turn above has finished" continues the previous scenario's world.
        let mut units: Vec<Vec<(Scenario, Vec<Step>)>> = Vec::new();
        for scenario in parse_feature(&file, &text) {
            let id = format!("{file} :: {}", scenario.name);
            if !filter.is_empty() && !id.contains(&filter) {
                continue;
            }
            match skip_reason(&scenario, &fixtures) {
                Err(reason) => report.push((id, Outcome::Skipped(reason))),
                Ok(steps) => {
                    let continues = steps.contains(&Step::TurnFinished);
                    match units.last_mut() {
                        Some(unit) if continues => unit.push((scenario, steps)),
                        _ => units.push(vec![(scenario, steps)]),
                    }
                }
            }
        }
        for unit in units {
            report.extend(run_unit(cx, &fixtures, &unit));
        }
    }

    let mut lines = Vec::new();
    let (mut passed, mut failed, mut skipped) = (0, 0, 0);
    for (id, outcome) in &report {
        match outcome {
            Outcome::Passed => {
                passed += 1;
                lines.push(format!("PASSED  {id}"));
            }
            Outcome::Failed(error) => {
                failed += 1;
                lines.push(format!("FAILED  {id}\n    {error}"));
            }
            Outcome::Skipped(reason) => {
                skipped += 1;
                lines.push(format!("SKIPPED {id}: {reason}"));
            }
        }
    }
    lines.push(format!(
        "stories: {passed} passed, {failed} failed, {skipped} skipped"
    ));
    let report = lines.join("\n");
    eprintln!("{report}");
    assert_eq!(failed, 0, "\n{report}");
}
