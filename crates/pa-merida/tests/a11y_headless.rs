//! Headless a11y checks: the real views inside gpui's test platform, driven
//! through the same window entry points dev-relay uses. No display, relay or
//! daemon. Debug-only because `dev_relay` is.
#![cfg(debug_assertions)]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    accesskit, AppContext, Entity, Keystroke, TestAppContext, VisualTestContext, WindowHandle,
};
use pa_merida::app_state::{AppMode, AppState, MessageSink, TranscriptRow, UiUpdate};
use pa_merida::dev_relay::{
    dispatch_actions, relay_action_to_request, RelayAction, RelayActionKind,
};
use pa_merida::devforge::dead_seam;
use pa_merida::devforge_panel::DevforgePanel;
use pa_merida::merida_app::MeridaApp;
use pa_merida::sidebar::SidebarView;
use serde_json::Value;

#[derive(Clone, Default)]
struct RecordingSink(Rc<RefCell<Vec<String>>>);

impl MessageSink for RecordingSink {
    fn send_message(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }
}

/// One node of the debug a11y tree, as dev-relay would ship it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    id: u64,
    role: String,
    label: String,
}

struct App {
    window: WindowHandle<MeridaApp>,
    state: Entity<AppState>,
    sent: Rc<RefCell<Vec<String>>>,
}

fn open(cx: &mut TestAppContext) -> (App, &mut VisualTestContext) {
    let sink = RecordingSink::default();
    let sent = sink.0.clone();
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
            MeridaApp::new(state, devforge, sidebar, Box::new(sink), window, cx)
        }
    });
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.run_until_parked();
    (
        App {
            window,
            state,
            sent,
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
        node_id: node.id,
        kind,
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
    let label = "Status: Disconnected, socket: /test/daemon.sock";
    assert!(find(&nodes, "Status", label).is_some(), "tree: {nodes:#?}");
}

/// The pump's own dispatch path (`dispatch_actions`), as used with dev-relay.
#[gpui::test]
fn relay_click_opens_the_settings_menu(cx: &mut TestAppContext) {
    let (app, cx) = open(cx);
    let button = find(&nodes(cx), "Button", "Settings menu").expect("settings button");
    dispatch_actions(
        app.window,
        &[RelayAction {
            node_id: button.id,
            kind: RelayActionKind::Click,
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
