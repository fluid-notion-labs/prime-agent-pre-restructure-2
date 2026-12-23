//! Styled text tree view over [`TreeModel`]/[`JsonProvider`]: a virtualised
//! list of rows with indentation guides, kind glyphs, hover and click
//! support. Keyboard driven; owns its own focus handle, the app gives it
//! focus while the tree is open (see `MeridaApp`).
//!
//! Clicking a row does what pressing Enter does (a container toggles, a link
//! follows its target); clicking a leaf selects it, which is the one thing
//! Enter does not do.

use gpui::prelude::*;
use gpui::{
    div, px, rgb, uniform_list, ClickEvent, Context, Keystroke, Render, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window,
};
use gpui::accesskit::Role;
use serde_json::Value;

use crate::theme;
use crate::tree_model::{JsonProvider, Key, NodeId, NodeKind, TreeModel};

const ROW_H: f32 = 22.0;
/// Width of one indentation level (and one guide-line slot).
const INDENT: f32 = 16.0;
/// Width of the collapse chevron column.
const CHEVRON: f32 = 16.0;
/// Width of the kind glyph column.
const GLYPH: f32 = 20.0;

pub enum ExperimentalAction {
    ToggleTree,
    FocusDemoBar,
}

/// PROVISIONAL: ctrl-alt-* is the experimental key area, not decided yet.
/// All ctrl-alt bindings live here so they are easy to move later.
pub fn experimental_key(ks: &Keystroke) -> Option<ExperimentalAction> {
    let m = &ks.modifiers;
    if m.control && m.alt && !m.shift && !m.platform {
        return match ks.key.as_str() {
            "d" => Some(ExperimentalAction::ToggleTree),
            "b" => Some(ExperimentalAction::FocusDemoBar),
            _ => None,
        };
    }
    None
}

/// Glyph and color for a node kind's icon column. Scalars get no glyph; their
/// value text carries the color instead. A link whose target is gone renders
/// as a plain string.
fn kind_glyph(kind: NodeKind, has_links: bool) -> Option<(&'static str, u32)> {
    match (kind, has_links) {
        (NodeKind::Object, _) => Some(("{ }", theme::KIND_OBJECT)),
        (NodeKind::Array, _) => Some(("[ ]", theme::KIND_ARRAY)),
        (NodeKind::Link, true) => Some(("→", theme::LINK)),
        (NodeKind::Link, false)
        | (NodeKind::String, _)
        | (NodeKind::Number, _)
        | (NodeKind::Boolean, _)
        | (NodeKind::Null, _) => None,
    }
}

/// Color of the value text on scalar rows.
fn kind_color(kind: NodeKind) -> u32 {
    match kind {
        NodeKind::Object | NodeKind::Array => theme::DIM,
        NodeKind::String => theme::KIND_STRING,
        NodeKind::Number => theme::KIND_NUMBER,
        NodeKind::Boolean => theme::KIND_BOOLEAN,
        NodeKind::Null => theme::KIND_NULL,
        NodeKind::Link => theme::LINK,
    }
}

pub struct TreeView {
    title: SharedString,
    model: TreeModel<JsonProvider>,
    scroll: UniformListScrollHandle,
}

impl TreeView {
    pub fn new(title: &str, value: Value, cx: &mut Context<Self>) -> Self {
        Self::with_provider(title, JsonProvider::new(value), cx)
    }

    /// Same as [`TreeView::new`] over a provider you built (e.g. one with number weights).
    pub fn with_provider(title: &str, provider: JsonProvider, _cx: &mut Context<Self>) -> Self {
        let mut model = TreeModel::new(provider);
        model.expand(&[]);
        Self {
            title: title.to_owned().into(),
            model,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn model(&self) -> &TreeModel<JsonProvider> {
        &self.model
    }

    /// Display title of this tree (the demo header shows it).
    pub fn title(&self) -> &str {
        self.title.as_ref()
    }

    /// Select `id` (expanding its ancestors) and scroll it into view.
    pub fn select(&mut self, id: NodeId, cx: &mut Context<Self>) -> bool {
        let found = self.model.jump(id);
        if found {
            let row = self.model.row_index(self.model.selection());
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
            cx.notify();
        }
        found
    }

    /// Click on a row: the same action as pressing Enter on it, except a leaf
    /// gets selected (Enter does nothing on a leaf).
    fn click_row(
        &mut self,
        id: NodeId,
        path: &[usize],
        has_children: bool,
        link: Option<NodeId>,
        cx: &mut Context<Self>,
    ) {
        match link {
            Some(target) => {
                if self.model.jump(target) {
                    let row = self.model.row_index(self.model.selection());
                    self.scroll.scroll_to_item(row, ScrollStrategy::Center);
                    cx.notify();
                }
            }
            None if has_children => {
                if self.model.is_expanded(path) {
                    self.model.collapse(path);
                } else {
                    self.model.expand(path);
                }
                cx.notify();
            }
            None => {
                self.model.jump(id);
                cx.notify();
            }
        }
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
}

impl Render for TreeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.model.row_count();
        let list = uniform_list(
            "tree-rows",
            count,
            cx.processor(move |this: &mut Self, range, _w, cx| {
                let sel = this.model.selection().to_vec();
                this.model
                    .flatten(range)
                    .into_iter()
                    .map(|row| {
                        let selected = row.index_path == sel;
                        let depth = row.depth;
                        let expanded = row.expanded;
                        let has_children = row.has_children;
                        let count = row.count;
                        let row_id = row.id;
                        let path = row.index_path;
                        let links = row.links;
                        let has_links = !links.is_empty();
                        // A link whose target is gone renders as a plain string.
                        let kind = match (row.kind, links.is_empty()) {
                            (NodeKind::Link, true) => NodeKind::String,
                            (kind, _) => kind,
                        };
                        let label = row.label;
                        let flat_id: String = path.iter().map(|i| format!("{i}.")).collect();
                        let aria: SharedString = if !has_links {
                            label.clone().into()
                        } else {
                            let targets: Vec<&str> =
                                links.iter().map(|l| l.label.trim_start_matches("-> ")).collect();
                            format!("{} (links: {})", label, targets.join(", ")).into()
                        };
                        // Containers show just their key; scalars and links split at the first ':'.
                        let key_text = match kind {
                            NodeKind::Object | NodeKind::Array => label.clone(),
                            _ => label
                                .split_once(':')
                                .map_or_else(|| label.clone(), |(k, _)| k.to_string()),
                        };
                        // Scalar value text carries the kind color; links show a chip instead.
                        let value_text = match kind {
                            NodeKind::Object | NodeKind::Array | NodeKind::Link => None,
                            _ => label.split_once(':').map(|(_, rest)| rest.to_string()),
                        };
                        let mut guides = div().flex().h(px(ROW_H));
                        for _ in 0..depth {
                            guides = guides.child(
                                div()
                                    .w(px(INDENT))
                                    .h_full()
                                    .flex()
                                    .justify_center()
                                    .child(div().w(px(1.0)).h_full().bg(rgb(theme::GUIDE))),
                            );
                        }
                        let chevron = div()
                            .w(px(CHEVRON))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(theme::DIM))
                            .text_size(px(11.0))
                            .child(match (has_children, expanded) {
                                (false, _) => "",
                                (true, true) => "▾",
                                (true, false) => "▸",
                            });
                        let mut glyph = div()
                            .w(px(GLYPH))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center();
                        if let Some((text, color)) = kind_glyph(kind, has_links) {
                            glyph = glyph
                                .text_size(px(11.0))
                                .text_color(rgb(color))
                                .child(SharedString::from(text));
                        }
                        let mut chips = div().flex().items_center();
                        if has_links {
                            chips = chips.ml(px(8.0));
                            for link in &links {
                                let target = link.label.trim_start_matches("-> ");
                                chips = chips.child(
                                    div()
                                        .ml(px(4.0))
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(theme::LINK_BG))
                                        .text_color(rgb(theme::LINK))
                                        .text_size(px(11.0))
                                        .child(SharedString::from(format!("→ {target}"))),
                                );
                            }
                        }
                        let click = cx.listener(
                            move |this: &mut TreeView, _: &ClickEvent, _w: &mut Window, cx: &mut Context<TreeView>| {
                                this.click_row(row_id, &path, has_children, links.first().map(|l| l.to), cx);
                            },
                        );
                        let mut row_el = div()
                            .id(SharedString::from(format!("tree-row-{flat_id}")))
                            .role(Role::TreeItem)
                            .aria_label(aria)
                            .aria_level(depth + 1)
                            .when(has_children, |d| d.aria_expanded(expanded))
                            .aria_selected(selected)
                            .h(px(ROW_H))
                            .w_full()
                            .pl(px(4.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .when(!selected, |d| d.hover(|s| s.bg(rgb(theme::HOVER))))
                            .bg(rgb(if selected { theme::SEL } else { theme::BG }))
                            .border_l_2()
                            .border_color(rgb(if selected { theme::ACCENT } else { theme::BG }))
                            .text_size(px(13.0))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .on_click(click)
                            .child(guides)
                            .child(chevron)
                            .child(glyph)
                            .child(div().text_color(rgb(theme::TEXT)).child(SharedString::from(key_text)));
                        if let Some(value) = value_text {
                            row_el = row_el
                                .child(div().text_color(rgb(kind_color(kind))).child(SharedString::from(value)));
                        }
                        if matches!(kind, NodeKind::Object | NodeKind::Array) && count > 0 {
                            row_el = row_el.child(
                                div()
                                    .ml(px(6.0))
                                    .px(px(5.0))
                                    .rounded(px(7.0))
                                    .bg(rgb(theme::BADGE))
                                    .text_color(rgb(theme::DIM))
                                    .text_size(px(10.0))
                                    .child(SharedString::from(count.to_string())),
                            );
                        }
                        if has_links {
                            row_el = row_el.child(chips);
                        }
                        row_el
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
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::BG))
            .text_color(rgb(theme::TEXT))
            .child(list)
    }
}
