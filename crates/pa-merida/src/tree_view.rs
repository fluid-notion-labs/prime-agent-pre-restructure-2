//! Text-only tree view over [`TreeModel`]/[`JsonProvider`]: a virtualised
//! list of rows, keyboard driven. Owns its own focus handle; the app gives it
//! focus while the tree is open (see `MeridaApp`).

use gpui::prelude::*;
use gpui::{
    div, px, rgb, uniform_list, Context, FocusHandle, Focusable, KeyDownEvent, Keystroke,
    Render, ScrollStrategy, SharedString, UniformListScrollHandle, Window,
};
use gpui::accesskit::Role;
use serde_json::{json, Value};

use crate::tree_model::{JsonProvider, Key, TreeModel};

const BG: u32 = 0x10_10_14;
const TEXT: u32 = 0xd8_d8_df;
const DIM: u32 = 0x9a_9a_a5;
const LINK: u32 = 0x7a_b0_ff;
const SEL: u32 = 0x2a_2a_36;
const ACCENT: u32 = 0x5a_8a_f0;
const ROW_H: f32 = 20.0;

pub enum ExperimentalAction {
    ToggleTree,
}

/// PROVISIONAL: ctrl-alt-* is the experimental key area, not decided yet.
/// All ctrl-alt bindings live here so they are easy to move later.
pub fn experimental_key(ks: &Keystroke) -> Option<ExperimentalAction> {
    let m = &ks.modifiers;
    if m.control && m.alt && !m.shift && !m.platform {
        return match ks.key.as_str() {
            "d" => Some(ExperimentalAction::ToggleTree),
            _ => None,
        };
    }
    None
}

pub struct TreeView {
    title: SharedString,
    model: TreeModel<JsonProvider>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl TreeView {
    pub fn new(title: &str, value: Value, cx: &mut Context<Self>) -> Self {
        let mut model = TreeModel::new(JsonProvider::new(value));
        model.expand(&[]);
        Self {
            title: title.to_owned().into(),
            model,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn model(&self) -> &TreeModel<JsonProvider> {
        &self.model
    }

    /// Apply a key name (gpui key string). Returns whether it was handled.
    pub fn press(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let k = match key {
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "home" => Key::Home,
            "end" => Key::End,
            "enter" => {
                let sel = self.model.selection().to_vec();
                let has_link = self.model.flatten(self.model.row_index(&sel)..self.model.row_index(&sel) + 1)
                    .first()
                    .is_some_and(|r| !r.links.is_empty());
                if has_link {
                    Key::Enter
                } else if self.model.is_expanded(&sel) {
                    self.model.collapse(&sel);
                    cx.notify();
                    return true;
                } else {
                    Key::Right
                }
            }
            _ => return false,
        };
        self.model.key(k);
        let row = self.model.row_index(self.model.selection());
        self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        cx.notify();
        true
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if !ev.keystroke.modifiers.modified() && self.press(ev.keystroke.key.as_str(), cx) {
            cx.stop_propagation();
        }
    }
}

impl Focusable for TreeView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TreeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.model.row_count();
        let status: SharedString = {
            let p = self.model.reference().path;
            if p.is_empty() { "/".to_owned() } else { p }.into()
        };
        let list = uniform_list(
            "tree-rows",
            count,
            cx.processor(move |this: &mut Self, range, _w, _cx| {
                let sel = this.model.selection().to_vec();
                this.model
                    .flatten(range)
                    .into_iter()
                    .map(|row| {
                        let selected = row.index_path == sel;
                        let marker = if !row.has_children {
                            "  "
                        } else if row.expanded {
                            "▾ "
                        } else {
                            "▸ "
                        };
                        let link: String = row.links.iter().map(|l| format!("  -> {}", l.label)).collect();
                        let label: SharedString = row.label.clone().into();
                        let aria = format!("{}{link}", row.label);
                        let flat_id: String = row.index_path.iter().map(|i| format!("{i}.")).collect();
                        div()
                            .id(SharedString::from(format!("tree-row-{flat_id}")))
                            .role(Role::TreeItem)
                            .aria_label(aria)
                            .aria_level(row.depth + 1)
                            .when(row.has_children, |d| d.aria_expanded(row.expanded))
                            .aria_selected(selected)
                            .h(px(ROW_H))
                            .w_full()
                            .flex()
                            .items_center()
                            .pl(px(8.0 + 16.0 * row.depth as f32))
                            .border_l_2()
                            .border_color(rgb(if selected { ACCENT } else { BG }))
                            .bg(rgb(if selected { SEL } else { BG }))
                            .text_size(px(13.0))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(div().text_color(rgb(DIM)).child(marker))
                            .child(div().text_color(rgb(TEXT)).child(label))
                            .when(!link.is_empty(), |d| d.child(div().text_color(rgb(LINK)).child(SharedString::from(link.clone()))))
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();

        div()
            .id("tree-view")
            .role(Role::Tree)
            .aria_label(self.title.clone())
            .key_context("TreeView")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .text_color(rgb(DIM))
                    .child(SharedString::from(format!(
                        "{}  -  up/down/left/right/home/end move, enter open/follow link, ctrl-alt-d or esc closes",
                        self.title
                    ))),
            )
            .child(list)
            .child(
                div()
                    .id("tree-status")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .px(px(12.0))
                    .py(px(4.0))
                    .text_color(rgb(DIM))
                    .child(status),
            )
    }
}

/// Demo list: each top-level child is one small dataset. Built on first open.
pub fn demo_root() -> Value {
    let mut root = serde_json::Map::new();
    root.insert("1 sample.json".into(), demo_sample());
    root.insert("2 big-array".into(), demo_big_array());
    if let Some(git) = demo_git() {
        root.insert("3 git".into(), git);
    }
    Value::Object(root)
}

fn demo_sample() -> Value {
    serde_json::from_str(include_str!("../fixtures/tree/sample.json")).unwrap_or(Value::Null)
}

fn demo_big_array() -> Value {
    json!({
        "10k": (0..10_000).collect::<Vec<u32>>(),
        "1M": (0..1_000_000).collect::<Vec<u32>>(),
    })
}

fn git_lines(args: &[&str]) -> Option<Vec<String>> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect()
    })
}

fn demo_git() -> Option<Value> {
    let branches = git_lines(&["branch", "--format=%(refname:short)"])?;
    let worktrees: Vec<String> = git_lines(&["worktree", "list"])?;
    Some(json!({ "branches": branches, "worktrees": worktrees }))
}
