//! Headless checks for `MdView`: renders a sample doc inside gpui's test
//! platform and reads the a11y tree.
#![cfg(debug_assertions)]

use gpui::{AppContext, TestAppContext, VisualTestContext};
use pa_merida::md_view::MdView;
use serde_json::Value;

const SAMPLE: &str = "# Title heading\n\nA paragraph with a [link](https://example.com) and `code`.\n\n- first item\n- second item\n\n```rust\nfn main() {}\n```\n";

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|app| {
        gpui_kit::init(app);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, app);
    });
    let window = cx.add_window(|_, _| MdView::new("sample", SAMPLE));
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.run_until_parked();
    cx
}

/// (role, label) of every node in the debug a11y tree.
fn nodes(cx: &mut VisualTestContext) -> Vec<(String, String)> {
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
        .map(|node| {
            (
                node["aria"]["role"].as_str().unwrap_or_default().to_owned(),
                node["aria"]["label"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[gpui::test]
fn sample_doc_renders_and_its_text_reaches_the_a11y_tree(cx: &mut TestAppContext) {
    let cx = open(cx);
    let nodes = nodes(cx);
    let all: String = nodes
        .iter()
        .map(|(_, label)| label.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    println!("md a11y nodes: {nodes:#?}");
    assert!(!nodes.is_empty(), "tree: {nodes:#?}");
    assert!(all.contains("Title heading"), "tree: {nodes:#?}");
}

/// Known gap: TextView exposes only generic containers, no Heading, List or
/// Link roles. Un-ignore when we swap in our own parser (plan step 2).
#[gpui::test]
#[ignore = "known gap: gpui-kit TextView has no heading/list/link a11y roles"]
fn structure_has_heading_list_and_link_roles(cx: &mut TestAppContext) {
    let cx = open(cx);
    let roles: Vec<String> = nodes(cx).into_iter().map(|(role, _)| role).collect();
    let found = ["Heading", "List", "Link"].map(|r| roles.iter().any(|x| x == r));
    assert_eq!(found, [true, true, true], "roles: {roles:?}");
}
