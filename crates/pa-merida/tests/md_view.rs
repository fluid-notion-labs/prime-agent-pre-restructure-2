//! Headless checks for `MdView`: renders a sample doc inside gpui's test
//! platform and reads the a11y tree.
#![cfg(debug_assertions)]

use std::sync::{Arc, Mutex};

use gpui::{TestAppContext, VisualTestContext};
use pa_merida::md_view::MdView;
use serde_json::Value;

const SAMPLE: &str = "# Title heading\n\nA paragraph with a [first](https://example.com/1) link and `code`.\n\n- first item\n- [second](https://example.com/2) item\n\n```rust\nfn main() {}\n```\n";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    role: String,
    label: String,
    value: String,
    level: Option<u64>,
}

fn node(role: &str, label: &str, value: &str, level: Option<u64>) -> Node {
    Node {
        role: role.to_owned(),
        label: label.to_owned(),
        value: value.to_owned(),
        level,
    }
}

/// Open the sample doc with a link handler that records activated hrefs.
fn open(cx: &mut TestAppContext) -> (&mut VisualTestContext, Arc<Mutex<Vec<String>>>) {
    let clicked = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&clicked);
    let window = cx.add_window(move |_, _| {
        MdView::new("sample", SAMPLE).on_link(Arc::new(move |href| {
            sink.lock().expect("clicked lock").push(href.to_owned());
        }))
    });
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    window
        .update(cx, |view, window, cx| {
            let handle = gpui::Focusable::focus_handle(view, cx);
            window.focus(&handle, cx);
        })
        .expect("focus the view");
    (cx, clicked)
}

/// Every node of the debug a11y tree except the window root, in tree order.
fn nodes(cx: &mut VisualTestContext) -> Vec<Node> {
    cx.update(|window, _| {
        window.force_a11y_active();
        window.refresh();
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree after a drawn frame");
    let tree: Value = serde_json::from_str(&json).expect("tree json");
    let text = |n: &Value, key: &str| n["aria"][key].as_str().unwrap_or_default().to_owned();
    tree["nodes"]
        .as_object()
        .expect("nodes map")
        .values()
        .filter(|n| n["aria"]["role"] != "Window")
        .map(|n| Node {
            role: text(n, "role"),
            label: text(n, "label"),
            value: text(n, "value"),
            level: n["aria"]["level"].as_u64(),
        })
        .collect()
}

#[gpui::test]
fn structure_has_heading_list_link_code_and_paragraph_roles(cx: &mut TestAppContext) {
    let (cx, _) = open(cx);
    let mut found = nodes(cx);
    found.sort_by(|a, b| (&a.role, &a.label).cmp(&(&b.role, &b.label)));
    let expected = vec![
        node("Code", "fn main() {}", "", None),
        node("Heading", "Title heading", "", Some(1)),
        node("Link", "first", "https://example.com/1", None),
        node("Link", "second", "https://example.com/2", None),
        node("List", "", "", None),
        node("ListItem", "first item", "", None),
        node("ListItem", "second item", "", None),
        node(
            "Paragraph",
            "A paragraph with a first link and code.",
            "",
            None,
        ),
        node("Paragraph", "first item", "", None),
        node("Paragraph", "second item", "", None),
    ];
    let lines = |nodes: &[Node]| nodes.iter().map(|n| format!("{n:?}")).collect::<Vec<_>>();
    assert_eq!(lines(&found), lines(&expected));
}

#[gpui::test]
fn tab_walks_links_and_enter_activates_the_focused_one(cx: &mut TestAppContext) {
    let (cx, clicked) = open(cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        *clicked.lock().unwrap(),
        Vec::<String>::new(),
        "no link focused yet"
    );
    cx.simulate_keystrokes("tab enter tab enter tab enter shift-tab enter");
    assert_eq!(
        *clicked.lock().unwrap(),
        [
            "https://example.com/1",
            "https://example.com/2",
            "https://example.com/1",
            "https://example.com/2"
        ]
    );
}
