//! Demo screen (ctrl-alt-d, provisional): hosts the one demo the bar has open.
//! The bar picks the demo; this owns the focus handle and forwards keys to the
//! open demo's text tree. Esc closes the screen.

use gpui::accesskit::Role;
use gpui::prelude::*;
use gpui::{
    div, px, rgb, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
    SharedString, Window,
};

use crate::demos::{DemoId, DemoView, TreeFile};
use crate::theme;
use crate::tree_view::TreeView;
use crate::treemap_view::TreemapView;

/// Emitted on esc; the app closes the screen.
pub struct CloseDemo;

pub struct DemoScreen {
    file: TreeFile,
    /// Demos built so far; each is built on first show.
    built: Vec<(DemoId, DemoView)>,
    open: DemoId,
    focus: FocusHandle,
}

impl EventEmitter<CloseDemo> for DemoScreen {}

impl DemoScreen {
    /// `file`: a JSON value from `--tree`, shown in place of the sample data.
    pub fn new(file: TreeFile, cx: &mut Context<Self>) -> Self {
        let mut screen = Self { file, built: Vec::new(), open: DemoId::Text, focus: cx.focus_handle() };
        screen.show(DemoId::Text, cx);
        screen
    }

    pub fn open(&self) -> DemoId {
        self.open
    }

    pub fn treemap(&self) -> Option<&Entity<TreemapView>> {
        self.built.iter().find_map(|(_, view)| match view {
            DemoView::Treemap(treemap) => Some(treemap),
            _ => None,
        })
    }

    /// Tree of the open demo.
    pub fn active_tree(&self, cx: &gpui::App) -> Entity<TreeView> {
        self.view(self.open).expect("the open demo is built").tree(cx)
    }

    pub fn show(&mut self, id: DemoId, cx: &mut Context<Self>) {
        if self.view(id).is_none() {
            let view = id.build(&self.file, cx);
            self.built.push((id, view));
        }
        self.open = id;
        cx.notify();
    }

    fn view(&self, id: DemoId) -> Option<&DemoView> {
        self.built.iter().find(|(built, _)| *built == id).map(|(_, view)| view)
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _w: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.modifiers.modified() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        let treemap = match self.view(self.open) {
            Some(DemoView::Treemap(treemap)) => Some(treemap.clone()),
            _ => None,
        };
        // a zoomed treemap keeps esc for zooming out
        if treemap.is_some_and(|tm| tm.update(cx, |t, cx| t.press(key, cx))) {
        } else if key == "escape" {
            cx.emit(CloseDemo);
        } else {
            self.active_tree(cx).update(cx, |tree, cx| {
                tree.press(key, cx);
            });
        }
        cx.stop_propagation();
    }
}

impl Focusable for DemoScreen {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DemoScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: gpui::AnyElement = match self.view(self.open).expect("the open demo is built") {
            DemoView::Tree(tree) => tree.clone().into_any_element(),
            DemoView::Spring(spring) => spring.clone().into_any_element(),
            DemoView::Treemap(treemap) => treemap.clone().into_any_element(),
        };
        let tree = self.active_tree(cx);
        let title: SharedString = tree.read(cx).title().to_owned().into();
        let status: SharedString = {
            let path = tree.read(cx).model().reference().path;
            if path.is_empty() { "/".to_owned() } else { path }.into()
        };
        let header = div()
            .id("demo-header")
            .flex()
            .items_center()
            .justify_between()
            .h(px(30.0))
            .px(px(12.0))
            .bg(rgb(theme::BAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(theme::TEXT))
                    .child(title),
            )
            .child(
                div()
                    .id("demo-status")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .text_size(px(11.0))
                    .text_color(rgb(theme::DIM))
                    .child(status),
            );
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
            .bg(rgb(theme::BG))
            .text_color(rgb(theme::TEXT))
            .text_size(px(13.0))
            .child(header)
            .child(div().flex_1().min_h_0().child(content))
    }
}
