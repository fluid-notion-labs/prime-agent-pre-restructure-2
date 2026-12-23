//! Demo screen (ctrl-alt-d, provisional): an accordion of sections, one open
//! at a time. "2D" and "Others" hold tree views; "3D" is blanked for now.
//! The screen owns the single focus handle and forwards keys to the open tree.

use gpui::accesskit::Role;
use gpui::prelude::*;
use gpui::{
    div, px, rgb, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
    SharedString, Window,
};
use serde_json::Value;

use crate::spring_view::SpringView;
use crate::tree_view::{demo_2d, demo_others, demo_sample, TreeView};

const BG: u32 = 0x10_10_14;
const TEXT: u32 = 0xd8_d8_df;
const DIM: u32 = 0x9a_9a_a5;
const GREY: u32 = 0x55_55_60;
const SEL: u32 = 0x2a_2a_36;
const ACCENT: u32 = 0x5a_8a_f0;

/// Emitted on esc at the section headers; the app closes the screen.
pub struct CloseDemo;

struct Section {
    title: SharedString,
    tree: Option<Entity<TreeView>>,
    /// Set for the spring graph section: it wraps `tree` as its text fallback.
    spring: Option<Entity<SpringView>>,
}

pub struct DemoScreen {
    sections: Vec<Section>,
    /// Index of the open section (one at a time).
    open: Option<usize>,
    /// Header cursor.
    sel: usize,
    /// Keys go to the open section's tree.
    in_body: bool,
    focus: FocusHandle,
}

impl EventEmitter<CloseDemo> for DemoScreen {}

impl DemoScreen {
    /// `file`: a JSON value from `--tree`, shown in place of the 2D demos.
    pub fn new(file: Option<(String, Value)>, cx: &mut Context<Self>) -> Self {
        let spring_value = file.as_ref().map_or_else(demo_sample, |(_, value)| value.clone());
        let (two_d_title, two_d) = match file {
            Some((path, value)) => (path, value),
            None => ("2D".to_owned(), demo_2d()),
        };
                let two_d = cx.new(|cx| TreeView::new(&two_d_title, two_d, cx));
        let spring = cx.new(|cx| SpringView::new("spring graph", spring_value, cx));
        let others = cx.new(|cx| TreeView::new("Others", demo_others(), cx));
        let mut screen = Self {
            sections: vec![
                Section { title: "Tree demos".into(), tree: Some(two_d), spring: None },
                Section { title: "3D".into(), tree: None, spring: None },
                Section { title: "Others".into(), tree: Some(others), spring: None },
                Section {
                    title: "2D: spring graph".into(),
                    tree: Some(spring.read(cx).tree().clone()),
                    spring: Some(spring),
                },
            ],
            open: None,
            sel: 0,
            in_body: false,
            focus: cx.focus_handle(),
        };
        screen.toggle(0);
        screen
    }

    pub fn open_section(&self) -> Option<usize> {
        self.open
    }

    pub fn in_body(&self) -> bool {
        self.in_body
    }

    /// Tree of the open section.
    pub fn active_tree(&self) -> Option<&Entity<TreeView>> {
        self.open.and_then(|i| self.sections[i].tree.as_ref())
    }

    /// Open section `i` and move into its body (used by the demo bar).
    pub fn show_section(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.sections[i].tree.is_some() {
            self.open = Some(i);
            self.sel = i;
            self.in_body = true;
            cx.notify();
        }
    }

    fn toggle(&mut self, i: usize) {
        if self.sections[i].tree.is_none() {
            return; // blanked section
        }
        if self.open == Some(i) {
            self.open = None;
            self.in_body = false;
        } else {
            self.open = Some(i);
            self.in_body = true;
        }
    }

    pub fn press(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.in_body {
            if key == "escape" {
                self.in_body = false;
            } else if let Some(tree) = self.active_tree().cloned() {
                tree.update(cx, |t, cx| {
                    t.press(key, cx);
                });
            }
        } else {
            match key {
                "up" => self.sel = self.sel.saturating_sub(1),
                "down" => self.sel = (self.sel + 1).min(self.sections.len() - 1),
                "enter" | "space" => self.toggle(self.sel),
                "right" if self.open == Some(self.sel) => self.in_body = true,
                "escape" => cx.emit(CloseDemo),
                _ => {}
            }
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if !ev.keystroke.modifiers.modified() {
            self.press(ev.keystroke.key.as_str(), cx);
            cx.stop_propagation();
        }
    }
}

impl Focusable for DemoScreen {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DemoScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex_1().min_h_0().flex().flex_col();
        for (i, s) in self.sections.iter().enumerate() {
            let blank = s.tree.is_none();
            let open = self.open == Some(i);
            let cursor = self.sel == i && !self.in_body;
            let label: SharedString = if blank {
                format!("3D - coming later").into()
            } else {
                s.title.clone()
            };
            let marker = if blank { "  " } else if open { "▾ " } else { "▸ " };
            let header = div()
                .id(SharedString::from(format!("demo-section-{i}")))
                .role(Role::Button)
                .aria_label(label.clone())
                .when(!blank, |d| d.aria_expanded(open))
                .h(px(26.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .border_l_2()
                .border_color(rgb(if cursor { ACCENT } else { BG }))
                .bg(rgb(if cursor { SEL } else { BG }))
                .text_color(rgb(if blank { GREY } else { TEXT }))
                .child(SharedString::from(marker))
                .child(label);
            body = body.child(header);
            if open {
                let content = div().flex_1().min_h_0().pl(px(12.0));
                body = match (&s.spring, &s.tree) {
                    (Some(spring), _) => body.child(content.child(spring.clone())),
                    (None, Some(tree)) => body.child(content.child(tree.clone())),
                    (None, None) => body,
                };
            }
        }
        let status: SharedString = match self.active_tree() {
            Some(t) if self.in_body => {
                let p = t.read(cx).model().reference().path;
                if p.is_empty() { "/".to_owned() } else { p }.into()
            }
            _ => "".into(),
        };
        let hint = if self.in_body {
            "up/down/left/right/home/end move - enter open or follow link - esc: back to sections - ctrl-alt-d closes"
        } else {
            "up/down sections - enter/space open or close - right: into tree - esc closes"
        };
        div()
            .id("demo-screen")
            .role(Role::Group)
            .aria_label("demo")
            .key_context("DemoScreen")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(13.0))
            .child(div().px(px(12.0)).py(px(6.0)).text_color(rgb(DIM)).child(hint))
            .child(body)
            .child(
                div()
                    .id("demo-status")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .px(px(12.0))
                    .py(px(4.0))
                    .text_color(rgb(DIM))
                    .child(status),
            )
    }
}
