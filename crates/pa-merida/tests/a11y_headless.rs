//! Headless a11y checks: the real views inside gpui's test platform, driven
//! through the same window entry points dev-relay uses. No display, relay or
//! daemon. Debug-only because `dev_relay` is.
#![cfg(debug_assertions)]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    accesskit, AppContext, Entity, Keystroke, TestAppContext, VisualTestContext, WindowHandle,
};
use pa_merida::app_state::{
    AppMode, AppState, ConnectionStatus, MessageSink, TranscriptRow, UiUpdate,
};
use pa_merida::build_info::BuildInfo;
use pa_merida::composer::Composer;
use pa_merida::demos::DemoId;
use pa_merida::dev_relay::{
    dispatch_actions, relay_action_to_request, KeyAction, RelayAction, RelayActionKind,
};
use pa_merida::devforge::{dead_seam, DevforgeCmd, DevforgeEvent, ScenarioStatus};
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::merida_app::MeridaApp;
use pa_merida::sidebar::SidebarView;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

#[derive(Clone, Default)]
struct RecordingSink(Rc<RefCell<Vec<String>>>);

impl MessageSink for RecordingSink {
    fn send_message(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }
}

/// Records model requests and picks; message sends are ignored.
#[derive(Clone, Default)]
struct ModelSink(Rc<RefCell<Vec<String>>>);

impl MessageSink for ModelSink {
    fn send_message(&mut self, _text: &str) {}

    fn request_models(&mut self) {
        self.0.borrow_mut().push("request_models".to_owned());
    }

    fn select_model(&mut self, provider: &str, model_id: &str) {
        self.0
            .borrow_mut()
            .push(format!("select_model {provider}/{model_id}"));
    }
}

/// One node of the debug a11y tree, as dev-relay would ship it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    id: u64,
    role: String,
    label: String,
    description: String,
}

struct App {
    window: WindowHandle<MeridaApp>,
    state: Entity<AppState>,
    sent: Rc<RefCell<Vec<String>>>,
}

fn open(cx: &mut TestAppContext) -> (App, &mut VisualTestContext) {
    let sink = RecordingSink::default();
    let sent = sink.0.clone();
    let (app, cx) = open_with_sink(cx, Box::new(sink));
    (App { sent, ..app }, cx)
}

fn open_with_sink(
    cx: &mut TestAppContext,
    sink: Box<dyn MessageSink>,
) -> (App, &mut VisualTestContext) {
    let (seam, _notices, _commands) = dead_seam();
    cx.update(|app| {
        gpui_kit::init(app);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, app);
    });
    let state = cx.new(|_| AppState::new("/test/daemon.sock"));
    state.update(cx, |state, _| {
        state.apply_update(UiUpdate::Ready, &mut || {});
    });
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
        App {
            window,
            state,
            sent: Rc::default(),
        },
        cx,
    )
}

/// The tree dev-relay's pump would post: force a11y on, draw, dump.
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
    tree["nodes"]
        .as_object()
        .expect("nodes map")
        .values()
        .map(|node| Node {
            id: node["accesskit_id"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .unwrap_or_default(),
            role: node["aria"]["role"].as_str().unwrap_or_default().to_owned(),
            label: node["aria"]["label"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            description: node["aria"]["description"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        })
        .collect()
}

fn find(nodes: &[Node], role: &str, label: &str) -> Option<Node> {
    nodes
        .iter()
        .find(|n| n.role == role && n.label == label)
        .cloned()
}

fn relay_action(node: &Node, kind: RelayActionKind) -> accesskit::ActionRequest {
    relay_action_to_request(&RelayAction {
        node_id: Some(node.id),
        kind,
        key: None,
        key_action: None,
    })
}

#[gpui::test]
fn chat_tree_names_the_composer_and_the_transcript(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    let nodes = nodes(cx);
    let found = (
        find(&nodes, "TextInput", "Message").is_some(),
        find(&nodes, "List", "Transcript").is_some(),
    );
    assert_eq!(found, (true, true), "tree: {nodes:#?}");
}

#[gpui::test]
fn clicking_the_composer_then_typing_and_enter_sends_and_lists_the_message(
    cx: &mut TestAppContext,
) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    let composer = find(&nodes(cx), "TextInput", "Message").expect("composer node");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&composer, RelayActionKind::Click), app);
    });
    cx.simulate_input("hello from idle");
    cx.simulate_keystrokes("enter");

    assert_eq!(*app.sent.borrow(), vec!["hello from idle".to_owned()]);
    let rows = app
        .state
        .read_with(cx, |state, _| state.transcript().to_vec());
    assert_eq!(
        rows,
        vec![TranscriptRow::User {
            text: "hello from idle".to_owned()
        }]
    );
    let nodes = nodes(cx);
    assert!(
        find(&nodes, "ListItem", "hello from idle").is_some(),
        "tree: {nodes:#?}"
    );
}

#[gpui::test]
fn ctrl_t_through_dispatch_keystroke_toggles_the_tasklist(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    cx.update(|window, app| {
        window.dispatch_keystroke(Keystroke::parse("ctrl-t").expect("keystroke"), app)
    });
    let mode = app.state.read_with(cx, |state, _| state.mode());
    assert_eq!(mode, AppMode::Tasklist);
}

#[gpui::test]
fn status_bar_exposes_the_connection_state(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    let nodes = nodes(cx);
    // S0 facets decision: socket path is hidden from the status bar.
    let label = "Status: Disconnected, build: dev";
    assert!(find(&nodes, "Status", label).is_some(), "tree: {nodes:#?}");
    // The socket path must no longer appear anywhere in the status label.
    assert!(
        !nodes
            .iter()
            .any(|n| n.role == "Status" && n.label.contains("socket")),
        "socket path leaked into status label: {nodes:#?}"
    );
}

#[gpui::test]
fn status_bar_shows_the_build_name(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    app.state.update(cx, |state, _| {
        state.set_build(BuildInfo {
            name: "eleven-purple".to_owned(),
            commit: None,
            version: None,
        });
    });
    cx.run_until_parked();
    let nodes = nodes(cx);
    let label = "Status: Disconnected, build: eleven-purple";
    assert!(find(&nodes, "Status", label).is_some(), "tree: {nodes:#?}");
    assert!(
        find(&nodes, "Label", "build: eleven-purple").is_some(),
        "tree: {nodes:#?}"
    );
}

/// The pump's own dispatch path (`dispatch_actions`), as used with dev-relay.
#[gpui::test]
fn relay_click_opens_the_settings_menu(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    let button = find(&nodes(cx), "Button", "Settings menu").expect("settings button");
    dispatch_actions(
        app.window,
        &[RelayAction {
            node_id: Some(button.id),
            kind: RelayActionKind::Click,
            key: None,
            key_action: None,
        }],
        cx,
    )
    .expect("dispatch");
    let nodes = nodes(cx);
    assert!(
        find(&nodes, "Button", "Settings menu, open").is_some(),
        "tree: {nodes:#?}"
    );
}

/// Presses a key through the pump's own dispatch path (`dispatch_actions`).
fn press(app: &App, cx: &mut VisualTestContext, key: &str) {
    let action = |key_action| RelayAction {
        node_id: None,
        kind: RelayActionKind::Key,
        key: Some(key.to_owned()),
        key_action: Some(key_action),
    };
    dispatch_actions(
        app.window,
        &[action(KeyAction::Down), action(KeyAction::Up)],
        cx,
    )
    .expect("dispatch");
}

fn has(cx: &mut VisualTestContext, role: &str, label: &str) -> bool {
    find(&nodes(cx), role, label).is_some()
}

#[gpui::test]
fn ctrl_p_opens_the_view_picker_and_escape_closes_it(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    press(&app, cx, "ctrl-p");
    let opened = (
        has(cx, "Group", "view-picker"),
        has(cx, "TextInput", "vp-query"),
        has(cx, "List", "vp-results"),
    );
    assert_eq!(opened, (true, true, true), "tree: {:#?}", nodes(cx));
    press(&app, cx, "escape");
    assert!(!has(cx, "Group", "view-picker"));
}

#[gpui::test]
fn ctrl_t_shows_and_hides_the_tasklist_group(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    press(&app, cx, "ctrl-t");
    assert!(has(cx, "Group", "tasklist"), "tree: {:#?}", nodes(cx));
    press(&app, cx, "ctrl-t");
    assert!(!has(cx, "Group", "tasklist"));
}

#[gpui::test]
fn ctrl_comma_opens_the_settings_menu(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    press(&app, cx, "ctrl-,");
    assert!(has(cx, "Menu", "settings-menu"), "tree: {:#?}", nodes(cx));
}

#[gpui::test]
fn the_sidebar_is_a_named_tree(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    assert!(has(cx, "Tree", "sidebar"), "tree: {:#?}", nodes(cx));
}

#[gpui::test]
fn busy_shows_thinking_and_send_error_shows_an_alert_with_dismiss(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    app.state.update(cx, |state, _| {
        state.apply_update(UiUpdate::Busy(true), &mut || {});
        state.apply_update(
            UiUpdate::Error("Message could not be sent".to_owned()),
            &mut || {},
        );
    });
    cx.run_until_parked();
    let nodes = nodes(cx);
    let found = (
        find(&nodes, "Label", "Thinking").is_some(),
        find(&nodes, "Alert", "Message could not be sent").is_some(),
        find(&nodes, "Button", "Dismiss").is_some(),
    );
    assert_eq!(found, (true, true, true), "tree: {nodes:#?}");
}

#[gpui::test]
fn relay_key_presses_type_into_the_composer_and_send(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    for key in ["h", "i", "enter"] {
        press(&app, cx, key);
    }
    assert_eq!(*app.sent.borrow(), vec!["hi".to_owned()]);
}

fn connect(app: &App, cx: &mut VisualTestContext) {
    app.state.update(cx, |state, _| {
        state.set_status(ConnectionStatus::Connected {
            session: "test-session".to_owned(),
        });
    });
}

#[gpui::test]
fn enter_without_a_session_sends_nothing_and_reports_an_error(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    for key in ["h", "i", "enter"] {
        press(&app, cx, key);
    }
    assert!(app.sent.borrow().is_empty());
    let (rows, error) = app.state.read_with(cx, |state, _| {
        (
            state.transcript().to_vec(),
            state.send_error().map(str::to_owned),
        )
    });
    assert_eq!(rows, vec![]);
    assert_eq!(
        error.as_deref(),
        Some("Not connected to a session yet; message not sent.")
    );
}

/// A stub daemon (`pa-merida-stubd`) playing one script, with the real wiring
/// connected to it. Still no display and no relay.
struct Stub {
    child: std::process::Child,
    log: std::path::PathBuf,
    ui: tokio::sync::mpsc::UnboundedReceiver<UiUpdate>,
    _runtime: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
}

impl Drop for Stub {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Stub {
    fn frames(&self, direction: &str) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|record| record["direction"] == direction)
            .map(|record| record["frame"].clone())
            .collect()
    }

    fn received_prompts(&self) -> usize {
        self.frames("received")
            .iter()
            .filter(|frame| frame["command"]["type"] == "prompt")
            .count()
    }

    fn sent_event_types(&self) -> Vec<String> {
        self.frames("sent")
            .iter()
            .filter_map(|frame| frame["event"]["type"].as_str().map(str::to_owned))
            .collect()
    }
}

fn open_with_stub<'a>(
    cx: &'a mut TestAppContext,
    script: &str,
) -> (App, Stub, &'a mut VisualTestContext) {
    use std::io::BufRead;
    let dir = tempfile::tempdir().expect("tempdir");
    let socket = dir.path().join("daemon.sock");
    let log = dir.path().join("events.jsonl");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_pa-merida-stubd"))
        .args(["--script"])
        .arg(format!(
            "{}/fixtures/stubd/{script}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .args(["--socket"])
        .arg(&socket)
        .args(["--log"])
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

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (devforge_seam, _notices, _commands) = dead_seam();
    let (sink, ui) = pa_merida::wiring::launch(runtime.handle(), socket, devforge_seam);
    let (app, cx) = open_with_sink(cx, Box::new(sink));
    (
        app,
        Stub {
            child,
            log,
            ui,
            _runtime: runtime,
            _dir: dir,
        },
        cx,
    )
}

/// Applies daemon updates to the state until `done` holds (5 s cap).
fn wait_for(
    app: &App,
    stub: &mut Stub,
    cx: &mut VisualTestContext,
    what: &str,
    done: impl Fn(&Stub, &mut VisualTestContext) -> bool,
) {
    for _ in 0..100 {
        while let Ok(update) = stub.ui.try_recv() {
            app.state
                .update(cx, |state, _| state.apply_update(update, &mut || {}));
        }
        cx.run_until_parked();
        if done(stub, cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}; tree: {:#?}", nodes(cx));
}

fn attach(app: &App, stub: &mut Stub, cx: &mut VisualTestContext) {
    wait_for(app, stub, cx, "attach", |stub, _| {
        stub.frames("received")
            .iter()
            .any(|frame| frame["command"]["type"] == "get_rlm_children")
    });
}

fn send(app: &App, cx: &mut VisualTestContext) {
    for key in ["g", "o", "enter"] {
        press(app, cx, key);
    }
}

fn dismiss(cx: &mut VisualTestContext) {
    let button = find(&nodes(cx), "Button", "Dismiss").expect("Dismiss button");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&button, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn stub_busy_reject_shows_the_could_not_be_sent_alert(cx: &mut TestAppContext) {
    let (app, mut stub, cx) = open_with_stub(cx, "busy-reject");
    attach(&app, &mut stub, cx);
    send(&app, cx);
    wait_for(&app, &mut stub, cx, "rejection alert", |_, cx| {
        has(cx, "Alert", "Message could not be sent")
    });
    assert_eq!(
        (stub.received_prompts(), stub.sent_event_types()),
        (1, vec![])
    );
}

#[gpui::test]
fn stub_turn_error_shows_an_error_alert_that_dismisses(cx: &mut TestAppContext) {
    let (app, mut stub, cx) = open_with_stub(cx, "turn-error");
    attach(&app, &mut stub, cx);
    send(&app, cx);
    wait_for(&app, &mut stub, cx, "error alert", |_, cx| {
        has(cx, "Alert", "Error")
    });
    assert_eq!(stub.sent_event_types(), vec!["turn_started", "turn_end"]);
    dismiss(cx);
    assert!(!has(cx, "Alert", "Error"));
    assert!(has(cx, "TextInput", "Message"));
}

#[gpui::test]
fn stub_error_then_ok_lets_the_user_retry(cx: &mut TestAppContext) {
    let (app, mut stub, cx) = open_with_stub(cx, "error-then-ok");
    attach(&app, &mut stub, cx);
    send(&app, cx);
    wait_for(&app, &mut stub, cx, "first send alert", |_, cx| {
        has(cx, "Alert", "Message could not be sent")
    });
    dismiss(cx);
    send(&app, cx);
    wait_for(&app, &mut stub, cx, "second turn end", |stub, _| {
        stub.sent_event_types().contains(&"turn_end".to_owned())
    });
    assert_eq!(
        (
            stub.received_prompts(),
            has(cx, "Alert", "Message could not be sent")
        ),
        (2, false)
    );
}

#[gpui::test]
fn alt_m_requests_models_and_enter_on_a_found_model_selects_it(cx: &mut TestAppContext) {
    let sink = ModelSink::default();
    let calls = sink.0.clone();
    let (app, cx) = open_with_sink(cx, Box::new(sink));
    cx.simulate_keystrokes("alt-m");
    assert!(has(cx, "Group", "model-chooser"), "tree: {:#?}", nodes(cx));
    assert!(has(cx, "ListItem", "loading models…"));
    assert_eq!(*calls.borrow(), ["request_models"]);

    let models = serde_json::json!({ "models": [
        { "provider": "anthropic", "id": "claude-sonnet-5-5", "name": "Claude Sonnet 5.5",
          "reasoning": true, "contextWindow": 200000 },
        { "provider": "local", "id": "llama-3-8b", "name": "Llama 3 8B",
          "reasoning": false, "contextWindow": 8192 },
    ] });
    app.state.update(cx, |state, _| {
        state.apply_update(
            UiUpdate::Models(pa_merida::model_chooser::ModelEntry::from_reply(&models)),
            &mut || {},
        );
    });
    cx.run_until_parked();
    assert!(
        has(cx, "ListItem", "local, 1 model"),
        "tree: {:#?}",
        nodes(cx)
    );

    cx.simulate_input("llama");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        *calls.borrow(),
        ["request_models", "select_model local/llama-3-8b"]
    );
    assert!(!has(cx, "Group", "model-chooser"));
}

#[gpui::test]
fn alt_m_again_closes_the_chooser(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    cx.simulate_keystrokes("alt-m");
    assert!(has(cx, "Group", "model-chooser"));
    cx.simulate_keystrokes("alt-m");
    assert!(!has(cx, "Group", "model-chooser"));
}

#[gpui::test]
fn tasklist_mode_ignores_draft_editing_keys(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    let composer = find(&nodes(cx), "TextInput", "Message").expect("composer node");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&composer, RelayActionKind::Click), app);
    });
    cx.simulate_input("abc");
    cx.simulate_keystrokes("ctrl-t backspace backspace left");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("enter");

    assert_eq!(*app.sent.borrow(), vec!["abc".to_owned()]);
}

/// A motion key changes the draft cursor, so the composer must notify or the
/// drawn caret stays where it was.
#[gpui::test]
fn cursor_motion_keys_notify_the_composer(cx: &mut TestAppContext) {
    let notified = Rc::new(std::cell::Cell::new(0_usize));
    let seen = notified.clone();
    cx.update(|app| {
        app.observe_new(move |_: &mut Composer, _, cx| {
            let seen = seen.clone();
            cx.observe(&cx.entity(), move |_, _, _| seen.set(seen.get() + 1))
                .detach();
        })
        .detach();
    });
    let (_app, cx) = open(cx);
    cx.simulate_input("abc def");
    let mut silent = Vec::new();
    for key in [
        "left",
        "right",
        "up",
        "down",
        "home",
        "end",
        "ctrl-a",
        "ctrl-e",
        "alt-b",
        "alt-f",
        "ctrl-left",
        "ctrl-right",
        "shift-left",
    ] {
        let before = notified.get();
        cx.update(|window, app| {
            window.dispatch_keystroke(Keystroke::parse(key).expect("keystroke"), app)
        });
        if notified.get() == before {
            silent.push(key);
        }
    }
    assert!(
        silent.is_empty(),
        "keys that left the caret undrawn: {silent:?}"
    );
}

/// Closing the settings menu with the mouse must give typing back to the
/// composer (the caret and the keys both live there).
#[gpui::test]
fn closing_the_menu_with_the_mouse_returns_typing_to_the_composer(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    cx.simulate_keystrokes("ctrl-,");
    let button = find(&nodes(cx), "Button", "Settings menu, open").expect("open menu button");
    dispatch_actions(
        app.window,
        &[RelayAction {
            node_id: Some(button.id),
            kind: RelayActionKind::Click,
            key: None,
            key_action: None,
        }],
        cx,
    )
    .expect("dispatch");
    assert!(has(cx, "Button", "Settings menu"), "menu should be closed");
    for key in ["h", "i", "enter"] {
        press(&app, cx, key);
    }
    assert_eq!(*app.sent.borrow(), vec!["hi".to_owned()]);
}

/// gpui hides the mouse pointer on every typed key by default; the app keeps it.
#[gpui::test]
fn typing_does_not_hide_the_mouse_pointer(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    let mode = cx.update(|_, app| app.cursor_hide_mode());
    assert_eq!(mode, gpui::CursorHideMode::Never);
}

/// The empty focused field paints a 1px bar caret.
#[gpui::test]
fn empty_field_caret_bar_is_one_px_wide(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    cx.run_until_parked();
    let widths: Vec<f32> = cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .filter(|quad| quad.background == gpui::rgb(0xd8_d8_df).into())
            .map(|quad| quad.bounds.size.width.0 / window.scale_factor())
            .collect()
    });
    assert_eq!(widths, vec![1.0], "one caret bar, 1 logical px wide");
}

/// What is actually painted: the block caret quad follows the draft cursor.
#[gpui::test]
fn painted_caret_moves_with_the_cursor_and_hides_when_unfocused(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    let caret: gpui::Background = gpui::rgb(0xd8_d8_df).into();
    let caret_xs = |cx: &mut VisualTestContext| -> Vec<f32> {
        cx.run_until_parked();
        cx.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background == caret)
                .map(|quad| quad.bounds.origin.x.0)
                .collect()
        })
    };
    cx.simulate_input("hello world");
    let at_end = caret_xs(cx);
    cx.simulate_keystrokes("left left left");
    let after_left = caret_xs(cx);
    cx.simulate_keystrokes("ctrl-a");
    let at_start = caret_xs(cx);
    assert_eq!(at_end.len(), 1, "one caret at the end: {at_end:?}");
    assert_eq!(
        after_left.len(),
        1,
        "one caret after left x3: {after_left:?}"
    );
    assert_eq!(at_start.len(), 1, "one caret at start: {at_start:?}");
    assert!(
        at_start[0] < after_left[0] && after_left[0] < at_end[0],
        "caret x should move: start {at_start:?} < mid {after_left:?} < end {at_end:?}"
    );
    cx.simulate_keystrokes("ctrl-,");
    assert!(
        caret_xs(cx).is_empty(),
        "no caret while the menu holds focus"
    );
}

// ---- demo screen (ctrl-alt-d, hosts the demo the bar picked, text-only) ----

fn tree_path(app: &App, cx: &mut VisualTestContext) -> String {
    app.window
        .read_with(cx, |a, cx| {
            let demo = a.demo().expect("demo").read(cx);
            demo.active_tree(cx).read(cx).model().reference().path
        })
        .unwrap()
}

fn load_tree(app: &App, cx: &mut VisualTestContext, value: Value) {
    app.window
        .update(cx, |a, window, cx| {
            a.load_tree("test tree", value, window, cx)
        })
        .expect("load_tree");
    cx.run_until_parked();
}

#[gpui::test]
fn ctrl_alt_d_opens_the_demo_and_escape_closes_it_keeping_the_draft(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    let composer = find(&nodes(cx), "TextInput", "Message").expect("composer node");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&composer, RelayActionKind::Click), app);
    });
    cx.simulate_input("abc");
    cx.simulate_keystrokes("ctrl-alt-d");
    assert!(has(cx, "Group", "demo"), "tree: {:#?}", nodes(cx));
    assert!(
        find(&nodes(cx), "TextInput", "Message").is_none(),
        "composer not rendered in demo mode"
    );
    assert!(has(cx, "TreeItem", "project"), "tree: {:#?}", nodes(cx));
    cx.simulate_keystrokes("escape");
    assert!(!has(cx, "Group", "demo"));
    cx.simulate_keystrokes("enter");
    assert_eq!(*app.sent.borrow(), vec!["abc".to_owned()], "draft survived");
    // ctrl-alt-d toggles from anywhere
    cx.simulate_keystrokes("ctrl-alt-d");
    assert!(has(cx, "Group", "demo"));
    cx.simulate_keystrokes("ctrl-alt-d");
    assert!(!has(cx, "Group", "demo"));
}

#[gpui::test]
fn tree_keys_move_selection_expand_collapse_and_follow_links(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    load_tree(
        &app,
        cx,
        serde_json::json!({"a": {"b": 1, "c": [2, 3]}, "d": "x", "l": "#/a/c"}),
    );
    assert!(has(cx, "TreeItem", "a"), "tree: {:#?}", nodes(cx));
    assert!(has(cx, "TreeItem", "d: \"x\""));
    assert!(!has(cx, "TreeItem", "b: 1"), "a is collapsed");
    cx.simulate_keystrokes("down");
    assert_eq!(tree_path(&app, cx), "/a");
    cx.simulate_keystrokes("right");
    assert!(has(cx, "TreeItem", "b: 1"), "right expands");
    cx.simulate_keystrokes("down down");
    assert_eq!(tree_path(&app, cx), "/a/c");
    cx.simulate_keystrokes("up up");
    assert_eq!(tree_path(&app, cx), "/a");
    cx.simulate_keystrokes("enter");
    assert!(!has(cx, "TreeItem", "b: 1"), "enter collapses an open node");
    cx.simulate_keystrokes("enter");
    assert!(has(cx, "TreeItem", "b: 1"), "enter expands");
    cx.simulate_keystrokes("end");
    assert_eq!(tree_path(&app, cx), "/l");
    cx.simulate_keystrokes("enter");
    assert_eq!(tree_path(&app, cx), "/a/c", "enter on a link jumps");
    cx.simulate_keystrokes("home");
    assert_eq!(tree_path(&app, cx), "/");
}

#[gpui::test]
fn clicking_a_row_toggles_containers_and_selects_leaves(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    load_tree(&app, cx, serde_json::json!({"a": {"b": 1}, "d": "x"}));
    let row_a = find(&nodes(cx), "TreeItem", "a").expect("row a");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&row_a, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
    assert!(has(cx, "TreeItem", "b: 1"), "click expands a collapsed row");
    let row_d = find(&nodes(cx), "TreeItem", "d: \"x\"").expect("row d");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&row_d, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
    assert_eq!(tree_path(&app, cx), "/d", "click selects a leaf");
}

#[gpui::test]
fn clicking_a_link_row_follows_the_link(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    load_tree(
        &app,
        cx,
        serde_json::json!({"a": {"c": [2, 3]}, "l": "#/a/c"}),
    );
    let row_l = nodes(cx)
        .into_iter()
        .find(|n| n.role == "TreeItem" && n.label.contains("(links: /a/c)"))
        .expect("link row");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&row_l, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
    assert_eq!(
        tree_path(&app, cx),
        "/a/c",
        "click follows the link like enter"
    );
}

#[gpui::test]
fn a_million_element_array_stays_responsive(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    let big: Vec<u32> = (0..1_000_000).collect();
    load_tree(&app, cx, serde_json::json!({"big": big}));
    let start = std::time::Instant::now();
    cx.simulate_keystrokes("down right end");
    assert_eq!(tree_path(&app, cx), "/big/999999");
    let drawn = nodes(cx).iter().filter(|n| n.role == "TreeItem").count();
    assert!(drawn > 0 && drawn < 200, "drawn rows: {drawn}");
    assert!(
        start.elapsed() < std::time::Duration::from_secs(3),
        "slow: {:?}",
        start.elapsed()
    );
}

// ---- spring graph demo (2D: spring graph, text tree stays the keyboard surface) ----

fn spring_label(cx: &mut VisualTestContext) -> String {
    nodes(cx)
        .into_iter()
        .find(|n| n.role == "Image" && n.label.starts_with("spring graph:"))
        .expect("spring graph node")
        .label
}

#[gpui::test]
fn spring_graph_follows_the_text_tree_selection_and_keeps_the_draft(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    let composer = find(&nodes(cx), "TextInput", "Message").expect("composer node");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&composer, RelayActionKind::Click), app);
    });
    cx.simulate_input("abc");
    app.window
        .update(cx, |a, window, cx| {
            a.load_tree("t", serde_json::json!({"a": {"b": 1}, "c": 2}), window, cx)
        })
        .expect("load_tree");
    click(cx, "Button", "2D");
    click(cx, "Button", "spring graph");
    assert_eq!(
        spring_label(cx),
        "spring graph: 4 nodes, 3 edges, selected $"
    );
    cx.simulate_keystrokes("down");
    assert_eq!(tree_path(&app, cx), "/a");
    assert_eq!(
        spring_label(cx),
        "spring graph: 4 nodes, 3 edges, selected a"
    );
    cx.simulate_keystrokes("right down");
    assert_eq!(
        spring_label(cx),
        "spring graph: 4 nodes, 3 edges, selected b: 1"
    );
    cx.simulate_keystrokes("escape enter");
    assert_eq!(*app.sent.borrow(), vec!["abc".to_owned()], "draft survived");
}

#[gpui::test]
fn spring_graph_collapses_a_big_array_to_300_nodes(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    let big: Vec<u32> = (0..1000).collect();
    app.window
        .update(cx, |a, window, cx| {
            a.load_tree("t", serde_json::json!({"big": big}), window, cx)
        })
        .expect("load_tree");
    click(cx, "Button", "2D");
    click(cx, "Button", "spring graph");
    cx.simulate_keystrokes("down");
    assert_eq!(
        spring_label(cx),
        "spring graph: 300 nodes, 299 edges, selected big"
    );
}

// ---- demo bar (shown with the demo screen by ctrl-alt-d) ----

fn click(cx: &mut VisualTestContext, role: &str, label: &str) {
    let node = find(&nodes(cx), role, label).unwrap_or_else(|| panic!("no {role} {label}"));
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&node, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
}

fn open_demo(app: &App, cx: &mut VisualTestContext) -> Option<DemoId> {
    app.window
        .read_with(cx, |a, cx| a.demo().map(|d| d.read(cx).open()))
        .unwrap()
}

fn type_draft(cx: &mut VisualTestContext, text: &str) {
    click(cx, "TextInput", "Message");
    cx.simulate_input(text);
}

#[gpui::test]
fn the_bar_shows_text_2d_and_a_named_3d_when_ctrl_alt_d_opens_the_demo(cx: &mut TestAppContext) {
    let (_app, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-alt-d");
    for label in ["Text", "2D", "3D (soon)"] {
        assert!(has(cx, "Button", label), "{label}: {:#?}", nodes(cx));
    }
    assert!(
        !has(cx, "Button", "spring graph"),
        "2D types hidden until 2D is open"
    );
}

/// What is painted, not just in the a11y tree: three 24px button quads in the top row.
fn painted_bar_buttons(cx: &mut VisualTestContext) -> usize {
    cx.run_until_parked();
    cx.update(|window, _| {
        let scale = window.scale_factor();
        window
            .painted_quads()
            .iter()
            .filter(|quad| {
                quad.bounds.size.height.0 == 24.0 * scale && quad.bounds.origin.y.0 < 30.0 * scale
            })
            .map(|quad| quad.bounds.origin.x.0 as i32)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    })
}

#[gpui::test]
fn the_bar_is_hidden_until_ctrl_alt_d_which_toggles_bar_and_screen_and_esc_hides_both(
    cx: &mut TestAppContext,
) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    assert!(
        !has(cx, "Button", "Text") && !has(cx, "Group", "demo bar"),
        "hidden at start"
    );
    assert_eq!(painted_bar_buttons(cx), 0);
    type_draft(cx, "abc");
    cx.simulate_keystrokes("ctrl-alt-b");
    assert!(
        !has(cx, "Button", "Text"),
        "ctrl-alt-b does nothing while hidden"
    );
    cx.simulate_keystrokes("ctrl-alt-d");
    assert!(
        has(cx, "Button", "Text") && has(cx, "Group", "demo"),
        "ctrl-alt-d shows bar and screen"
    );
    assert_eq!(painted_bar_buttons(cx), 3);
    cx.simulate_keystrokes("ctrl-alt-d");
    assert!(
        !has(cx, "Button", "Text") && !has(cx, "Group", "demo"),
        "again hides both"
    );
    cx.simulate_keystrokes("ctrl-alt-d escape");
    assert!(
        !has(cx, "Button", "Text") && !has(cx, "Group", "demo"),
        "esc hides both"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(
        *app.sent.borrow(),
        vec!["abc".to_owned()],
        "composer kept focus; draft survived"
    );
}

#[gpui::test]
fn clicking_text_closes_the_open_demo_and_hides_the_bar_keeping_the_draft(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    type_draft(cx, "abc");
    cx.simulate_keystrokes("ctrl-alt-d");
    assert_eq!(open_demo(&app, cx), Some(DemoId::Text));
    assert!(nodes(cx)
        .iter()
        .any(|n| n.role == "TreeItem" && n.label == "project"));
    click(cx, "Button", "Text");
    assert!(!has(cx, "Group", "demo") && !has(cx, "Button", "Text"));
    cx.simulate_keystrokes("enter");
    assert_eq!(*app.sent.borrow(), vec!["abc".to_owned()], "draft survived");
}

#[gpui::test]
fn two_d_opens_types_remembers_the_last_one_and_3d_does_nothing(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-alt-d");
    click(cx, "Button", "3D (soon)");
    assert_eq!(open_demo(&app, cx), Some(DemoId::Text), "3D is disabled");
    click(cx, "Button", "2D");
    assert_eq!(open_demo(&app, cx), Some(DemoId::Tree));
    for label in ["tree", "spring graph", "treemap", "others"] {
        assert!(has(cx, "Button", label), "{label}");
    }
    click(cx, "Button", "spring graph");
    assert_eq!(open_demo(&app, cx), Some(DemoId::Spring));
    click(cx, "Button", "2D");
    assert!(!has(cx, "Group", "demo"), "second click closes");
    cx.simulate_keystrokes("ctrl-alt-d");
    assert_eq!(
        open_demo(&app, cx),
        Some(DemoId::Spring),
        "last 2D type remembered"
    );
    click(cx, "Button", "others");
    assert_eq!(open_demo(&app, cx), Some(DemoId::Others));
    click(cx, "Button", "Text");
    cx.simulate_keystrokes("ctrl-alt-d");
    assert_eq!(
        open_demo(&app, cx),
        Some(DemoId::Text),
        "one demo open at a time"
    );
    assert!(
        !has(cx, "Button", "spring graph"),
        "types hide when 2D is not active"
    );
}

#[gpui::test]
fn the_bar_is_reachable_by_keyboard(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    connect(&app, cx);
    type_draft(cx, "abc");
    cx.simulate_keystrokes("ctrl-alt-d ctrl-alt-b right enter");
    assert_eq!(
        open_demo(&app, cx),
        Some(DemoId::Tree),
        "2D opens its remembered type (tree)"
    );
    cx.simulate_keystrokes("ctrl-alt-b escape escape enter");
    assert_eq!(
        *app.sent.borrow(),
        vec!["abc".to_owned()],
        "esc on the bar returns to the screen, esc closes"
    );
}

// ---- treemap section (2D: treemap, text tree stays the keyboard surface) ----

fn treemap_group(cx: &mut VisualTestContext) -> String {
    nodes(cx)
        .into_iter()
        .find(|n| n.role == "Group" && n.label.starts_with("treemap "))
        .expect("treemap group node")
        .label
}

fn has_cell(cx: &mut VisualTestContext, name: &str) -> bool {
    nodes(cx)
        .iter()
        .any(|n| n.role == "ListItem" && n.label.starts_with(&format!("{name}, size ")))
}

#[gpui::test]
fn treemap_cells_are_named_nodes_and_enter_drills_in_and_escape_zooms_out(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-alt-d");
    click(cx, "Button", "2D");
    click(cx, "Button", "treemap");
    assert_eq!(open_demo(&app, cx), Some(DemoId::Treemap));
    assert!(
        treemap_group(cx).starts_with("treemap /: "),
        "{}",
        treemap_group(cx)
    );
    assert!(
        has_cell(cx, "src") && has_cell(cx, "tests"),
        "{:#?}",
        nodes(cx)
    );
    cx.simulate_keystrokes("end enter");
    assert!(
        treemap_group(cx).starts_with("treemap /tests: "),
        "{}",
        treemap_group(cx)
    );
    assert_eq!(tree_path(&app, cx), "/tests/a11y_headless.rs");
    assert!(has_cell(cx, "a11y_headless.rs") && !has_cell(cx, "src"));
    cx.simulate_keystrokes("s");
    assert!(
        treemap_group(cx).ends_with("slice-dice"),
        "{}",
        treemap_group(cx)
    );
    cx.simulate_keystrokes("escape");
    assert!(treemap_group(cx).starts_with("treemap /: "));
    assert_eq!(
        tree_path(&app, cx),
        "/tests",
        "zooming out selects the cell we came from"
    );
    assert!(
        has(cx, "Group", "demo"),
        "esc zoomed out; the demo stays open"
    );
}

#[gpui::test]
fn clicking_a_treemap_cell_selects_its_tree_item_and_a_second_click_drills_in(
    cx: &mut TestAppContext,
) {
    let (app, cx) = open(cx);
    cx.simulate_keystrokes("ctrl-alt-d");
    click(cx, "Button", "2D");
    click(cx, "Button", "treemap");
    let cell = nodes(cx)
        .into_iter()
        .find(|n| n.role == "ListItem" && n.label.starts_with("src, size "))
        .expect("src cell");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&cell, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
    assert_eq!(tree_path(&app, cx), "/src");
    let cell = nodes(cx)
        .into_iter()
        .find(|n| n.role == "ListItem" && n.label.starts_with("src, size "))
        .expect("src cell");
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&cell, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
    assert!(
        treemap_group(cx).starts_with("treemap /src: "),
        "{}",
        treemap_group(cx)
    );
}

#[gpui::test]
fn the_treemap_lays_out_into_the_real_plot_and_relayouts_on_resize(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    assert!(!has(cx, "Button", "2D"), "the bar is hidden at start");
    cx.simulate_keystrokes("ctrl-alt-d");
    click(cx, "Button", "2D");
    click(cx, "Button", "treemap");
    assert_eq!(
        open_demo(&app, cx),
        Some(DemoId::Treemap),
        "treemap is a registry entry under 2D"
    );
    let view = |app: &App, cx: &mut VisualTestContext| {
        app.window
            .read_with(cx, |a, cx| {
                let demo = a.demo().expect("demo").read(cx);
                demo.treemap().expect("treemap").read(cx).state()
            })
            .unwrap()
    };
    for (w, h) in [(640.0, 480.0), (500.0, 700.0), (1400.0, 500.0)] {
        cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
        cx.run_until_parked();
        nodes(cx);
        let (plot, extent) = view(&app, cx);
        assert!(
            plot.0 > 40.0 && plot.0 <= w && plot.1 <= h,
            "plot {plot:?} in {w}x{h}"
        );
        assert!(
            extent.0 <= plot.0 + 0.01 && extent.1 <= plot.1 + 0.01,
            "cells {extent:?} exceed plot {plot:?}"
        );
        assert!(
            extent.0 > plot.0 - 1.0 && extent.1 > plot.1 - 1.0,
            "cells {extent:?} do not fill plot {plot:?}"
        );
    }
}

// ---- facets S0: session tree, synopsis, facet cycling ----

#[gpui::test]
fn ctrl_shift_s_opens_the_session_tree_and_escape_closes_it(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    press(&app, cx, "ctrl-shift-s");
    assert!(has(cx, "Group", "session tree"), "tree: {:#?}", nodes(cx));
    // The mock tree shows the two top-level sessions and their (expanded) children.
    assert!(has(cx, "TreeItem", "main session (sess-main)"));
    assert!(has(cx, "TreeItem", "scratch session (sess-scratch)"));
    press(&app, cx, "escape");
    assert!(
        !has(cx, "Group", "session tree"),
        "escape closes the session tree"
    );
    // The composer is back and can still send.
    connect(&app, cx);
    for key in ["h", "i", "enter"] {
        press(&app, cx, key);
    }
    assert_eq!(*app.sent.borrow(), vec!["hi".to_owned()]);
}

#[gpui::test]
fn session_tree_navigates_expands_and_collapses(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    press(&app, cx, "ctrl-shift-s");
    // Default: both sessions expanded, research worker collapsed -> 5 visible rows,
    // "cargo test" hidden under the collapsed research worker.
    assert_eq!(
        app.state.read_with(cx, |s, _| s.session_tree_rows().len()),
        5
    );
    assert!(!has(cx, "TreeItem", "cargo test (bash-test)"));
    assert_eq!(app.state.read_with(cx, |s, _| s.session_tree_selected()), 0);
    // Move down to research worker (row 1).
    press(&app, cx, "down");
    assert_eq!(app.state.read_with(cx, |s, _| s.session_tree_selected()), 1);
    // Expand it: cargo test appears.
    press(&app, cx, "enter");
    assert_eq!(
        app.state.read_with(cx, |s, _| s.session_tree_rows().len()),
        6
    );
    assert!(has(cx, "TreeItem", "cargo test (bash-test)"));
    // Collapse it back.
    press(&app, cx, "left");
    assert_eq!(
        app.state.read_with(cx, |s, _| s.session_tree_rows().len()),
        5
    );
    assert!(!has(cx, "TreeItem", "cargo test (bash-test)"));
    // Move up clamps at 0.
    press(&app, cx, "up");
    assert_eq!(app.state.read_with(cx, |s, _| s.session_tree_selected()), 0);
}

#[gpui::test]
fn ctrl_shift_y_opens_the_synopsis_from_the_beginning_and_escape_closes_it(
    cx: &mut TestAppContext,
) {
    let (app, cx) = open(cx);
    press(&app, cx, "ctrl-shift-y");
    assert!(has(cx, "Group", "synopsis"), "tree: {:#?}", nodes(cx));
    // The mock transcript loads from the beginning: the first user row is visible.
    assert!(has(
        cx,
        "ListItem",
        "user at 00:00: hello, can you help me with the facets project?"
    ));
    // Scrolling down hides the first row.
    press(&app, cx, "down");
    press(&app, cx, "down");
    assert_eq!(app.state.read_with(cx, |s, _| s.synopsis_scroll()), 2);
    assert!(!has(
        cx,
        "ListItem",
        "user at 00:00: hello, can you help me with the facets project?"
    ));
    press(&app, cx, "escape");
    assert!(!has(cx, "Group", "synopsis"), "escape closes the synopsis");
}

#[gpui::test]
fn ctrl_shift_right_cycles_facets_and_left_cycles_back(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    // Facet order: Chat -> SessionTree -> Synopsis -> Chat (wrap).
    assert_eq!(app.state.read_with(cx, |s, _| s.mode()), AppMode::Chat);
    press(&app, cx, "ctrl-shift-right");
    assert_eq!(
        app.state.read_with(cx, |s, _| s.mode()),
        AppMode::SessionTree
    );
    press(&app, cx, "ctrl-shift-right");
    assert_eq!(app.state.read_with(cx, |s, _| s.mode()), AppMode::Synopsis);
    press(&app, cx, "ctrl-shift-right");
    assert_eq!(
        app.state.read_with(cx, |s, _| s.mode()),
        AppMode::Chat,
        "wraps to chat"
    );
    press(&app, cx, "ctrl-shift-left");
    assert_eq!(
        app.state.read_with(cx, |s, _| s.mode()),
        AppMode::Synopsis,
        "prev wraps backward"
    );
    press(&app, cx, "ctrl-shift-left");
    assert_eq!(
        app.state.read_with(cx, |s, _| s.mode()),
        AppMode::SessionTree
    );
}

#[gpui::test]
fn facet_indicator_shows_three_segments_and_highlights_the_active(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    // Chat mode: the strip is visible with chat active.
    assert!(has(cx, "Group", "facets"), "tree: {:#?}", nodes(cx));
    assert!(has(cx, "Label", "facet: chat (active)"));
    assert!(has(cx, "Label", "facet: session tree"));
    assert!(has(cx, "Label", "facet: synopsis"));
    // Cycle to session tree: the active highlight moves.
    press(&app, cx, "ctrl-shift-right");
    assert!(has(cx, "Label", "facet: session tree (active)"));
    assert!(!has(cx, "Label", "facet: chat (active)"));
}

#[gpui::test]
fn facet_keys_are_queued_during_loading(cx: &mut TestAppContext) {
    // A state that is NOT ready: facet keys must queue, not switch.
    let sink = RecordingSink::default();
    let (seam, _notices, _commands) = dead_seam();
    cx.update(|app| {
        gpui_kit::init(app);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, app);
    });
    let state = cx.new(|_| AppState::new("/test/daemon.sock"));
    // NOTE: no UiUpdate::Ready — the UI is still loading.
    let window = cx.add_window({
        let state = state.clone();
        move |window, cx| {
            let devforge = cx.new(|_| DevforgePanel::new(seam.handle.clone()));
            let sidebar = cx.new(|cx| SidebarView::from_forest(&[], cx));
            MeridaApp::new(state, devforge, sidebar, Box::new(sink), window, cx)
        }
    });
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.run_until_parked();

    assert!(!state.read_with(cx, |s, _| s.ui_ready()));
    // ctrl-shift-s during loading: queued, mode stays Chat.
    cx.simulate_keystrokes("ctrl-shift-s");
    assert_eq!(state.read_with(cx, |s, _| s.mode()), AppMode::Chat);
    assert_eq!(
        state.read_with(cx, |s, _| s.loading_hint()),
        Some("loading, session tree queued")
    );
    // Ready drains the queue into SessionTree.
    state.update(cx, |s, _| {
        s.apply_update(UiUpdate::Ready, &mut || {});
    });
    cx.run_until_parked();
    assert_eq!(state.read_with(cx, |s, _| s.mode()), AppMode::SessionTree);
}

// ---- devforge panel lifecycle (stories: docs/interaction-stories/stories/devforge_lifecycle.feature.md)

/// The app with a devforge panel the test can feed events and a view of the
/// commands the panel's buttons queue.
struct Forge {
    panel: Entity<DevforgePanel>,
    commands: UnboundedReceiver<DevforgeCmd>,
}

fn open_forge(cx: &mut TestAppContext) -> (Forge, &mut VisualTestContext) {
    let (seam, _notices, commands) = dead_seam();
    cx.update(|app| {
        gpui_kit::init(app);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, app);
    });
    let state = cx.new(|_| AppState::new("/test/daemon.sock"));
    state.update(cx, |state, _| {
        state.apply_update(UiUpdate::Ready, &mut || {});
    });
    let panel = cx.new(|_| DevforgePanel::new(seam.handle.clone()));
    let window = cx.add_window({
        let panel = panel.clone();
        move |window, cx| {
            let sidebar = cx.new(|cx| SidebarView::from_forest(&[], cx));
            MeridaApp::new(
                state,
                panel,
                sidebar,
                Box::new(RecordingSink::default()),
                window,
                cx,
            )
        }
    });
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.run_until_parked();
    (Forge { panel, commands }, cx)
}

/// A status snapshot as the daemon sends it: profile "run", job "build", services build and api.
fn snapshot(build_state: &str) -> ScenarioStatus {
    serde_json::from_value(json!({
        "name": "demo",
        "profile": null,
        "profiles": ["run"],
        "jobs": [{ "name": "build" }],
        "services": [
            { "name": "build", "state": build_state },
            { "name": "api", "state": "idle" }
        ]
    }))
    .expect("status fixture")
}

fn feed(forge: &Forge, cx: &mut VisualTestContext, event: DevforgeEvent) {
    forge.panel.update(cx, |panel, _| panel.apply(event));
    cx.run_until_parked();
}

fn click_node(cx: &mut VisualTestContext, role: &str, label: &str) {
    let node = find(&nodes(cx), role, label).unwrap_or_else(|| panic!("no {role} {label:?}"));
    cx.update(|window, app| {
        window.dispatch_a11y_action(relay_action(&node, RelayActionKind::Click), app);
    });
    cx.run_until_parked();
}

/// Role and label of the nodes a devforge panel can produce.
fn panel_nodes(cx: &mut VisualTestContext) -> Vec<(String, String)> {
    let panel_labels = [
        "run",
        "stop",
        "reload",
        "build",
        "service build",
        "service api",
    ];
    nodes(cx)
        .into_iter()
        .filter(|node| {
            panel_labels.contains(&node.label.as_str()) || node.label == "daemon stream closed"
        })
        .map(|node| (node.role, node.label))
        .collect()
}

fn pair(role: &str, label: &str) -> (String, String) {
    (role.to_owned(), label.to_owned())
}

/// Every devforge control a connected `snapshot` produces, in tree order.
fn connected_controls() -> Vec<(String, String)> {
    vec![
        pair("Button", "run"),
        pair("Button", "stop"),
        pair("Button", "reload"),
        pair("Button", "build"),
        pair("Group", "service build"),
        pair("Group", "service api"),
    ]
}

// DF-03 and DF-12: a connected snapshot shows named buttons and service cards.
#[gpui::test]
fn devforge_connected_snapshot_names_its_buttons_and_cards(cx: &mut TestAppContext) {
    let (forge, cx) = open_forge(cx);
    feed(&forge, cx, DevforgeEvent::Connected(snapshot("idle")));
    let mut shown = panel_nodes(cx);
    shown.sort();
    let mut expected = connected_controls();
    expected.sort();
    assert_eq!(shown, expected);
}

// DF-06: a stream transition updates the card's state.
#[gpui::test]
fn devforge_transition_updates_the_card_state(cx: &mut TestAppContext) {
    let (forge, cx) = open_forge(cx);
    feed(&forge, cx, DevforgeEvent::Connected(snapshot("idle")));
    let transition = serde_json::from_value(json!({
        "kind": "transition",
        "data": {
            "service": "build",
            "from": "idle",
            "to": "compiling",
            "cause": "user_request",
            "at_unix_ms": 1
        }
    }))
    .expect("transition fixture");
    feed(&forge, cx, DevforgeEvent::Stream(transition));
    let card = find(&nodes(cx), "Group", "service build").expect("card node");
    assert_eq!(card.description, "compiling");
}

// DF-07: after Gone the panel keeps stale cards and live-looking buttons.
#[gpui::test]
#[ignore = "known bug B5/B7: Gone leaves stale service cards and job/profile buttons in the panel"]
fn devforge_gone_clears_cards_and_job_and_profile_buttons(cx: &mut TestAppContext) {
    let (forge, cx) = open_forge(cx);
    feed(&forge, cx, DevforgeEvent::Connected(snapshot("idle")));
    feed(
        &forge,
        cx,
        DevforgeEvent::Gone("daemon stream closed".to_owned()),
    );
    assert_eq!(
        panel_nodes(cx),
        vec![pair("Status", "daemon stream closed")]
    );
}

// DF-08: a click after Gone queues a command into a dead loop and says nothing.
#[gpui::test]
#[ignore = "known bug B8: a click after Gone queues a command nobody reads and shows no not-connected notice"]
fn devforge_click_after_gone_sends_nothing_and_says_not_connected(cx: &mut TestAppContext) {
    let (mut forge, cx) = open_forge(cx);
    feed(&forge, cx, DevforgeEvent::Connected(snapshot("idle")));
    feed(
        &forge,
        cx,
        DevforgeEvent::Gone("daemon stream closed".to_owned()),
    );
    click_node(cx, "Button", "build");
    let mut queued = Vec::new();
    while let Ok(cmd) = forge.commands.try_recv() {
        queued.push(cmd);
    }
    let notice = find(&nodes(cx), "Status", "not connected");
    assert_eq!((queued, notice.is_some()), (Vec::new(), true));
}

// DF-10: stop queues StopAll; a new Connected snapshot replaces the old states.
#[gpui::test]
fn devforge_stop_queues_stop_all_and_a_new_snapshot_replaces_states(cx: &mut TestAppContext) {
    let (mut forge, cx) = open_forge(cx);
    feed(&forge, cx, DevforgeEvent::Connected(snapshot("up")));
    click_node(cx, "Button", "stop");
    assert_eq!(forge.commands.try_recv().ok(), Some(DevforgeCmd::StopAll));
    feed(&forge, cx, DevforgeEvent::Connected(snapshot("idle")));
    let card = find(&nodes(cx), "Group", "service build").expect("card node");
    assert_eq!(card.description, "idle");
}
