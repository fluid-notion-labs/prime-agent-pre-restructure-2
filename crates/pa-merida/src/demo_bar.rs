//! Demo bar: a slim row of buttons along the top of the window. Always visible.
//! `Text` opens the text tree demo, `2D` opens a sub-row of the 2D demos from
//! the `demos` registry, `3D` is a placeholder until it is built. The bar owns
//! which demo is open and only emits [`BarEvent`]s; the app owns the demo
//! screen and its focus.

use gpui::accesskit::Role;
use gpui::prelude::*;
use gpui::{
    div, px, rgb, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
    SharedString, Window,
};

use crate::demos::{two_d, DemoId, Kind};
use crate::theme;

const BG: u32 = theme::BAR;
const TEXT: u32 = theme::TEXT;
const GREY: u32 = 0x55_55_60;
const ON: u32 = theme::SEL;
const ACCENT: u32 = theme::ACCENT;

const TOPS: [(Kind, &str); 3] = [(Kind::Text, "Text"), (Kind::TwoD, "2D"), (Kind::ThreeD, "3D (soon)")];

pub enum BarEvent {
    /// Show this demo (opens the screen if closed).
    Show(DemoId),
    /// Close the demo screen.
    Hide,
    /// Esc on the bar: give focus back to the app's default target.
    Leave,
}

impl EventEmitter<BarEvent> for DemoBar {}

pub struct DemoBar {
    active: Option<Kind>,
    /// The last chosen 2D demo.
    last_2d: DemoId,
    /// One handle per button: the tops, then the 2D demos.
    focus: Vec<FocusHandle>,
}

impl DemoBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let first_2d = two_d().next().expect("a 2D demo exists").id;
        Self {
            active: None,
            last_2d: first_2d,
            focus: (0..TOPS.len() + two_d().count()).map(|_| cx.focus_handle()).collect(),
        }
    }

    /// Follow the demo screen (it can also be changed by its own keys).
    pub fn sync(&mut self, demo_open: bool, open: Option<DemoId>, cx: &mut Context<Self>) {
        let was = (self.active, self.last_2d);
        self.active = match (demo_open, open) {
            (true, Some(id)) => {
                let kind = id.def().kind;
                if kind == Kind::TwoD {
                    self.last_2d = id;
                }
                Some(kind)
            }
            (true, None) | (false, _) => None,
        };
        if was != (self.active, self.last_2d) {
            cx.notify();
        }
    }

    fn pick_top(&mut self, top: Kind, cx: &mut Context<Self>) {
        if top == Kind::ThreeD {
            return;
        }
        if self.active == Some(top) {
            self.active = None;
            cx.emit(BarEvent::Hide);
        } else {
            self.active = Some(top);
            let id = match top {
                Kind::TwoD => self.last_2d,
                Kind::Text | Kind::ThreeD => DemoId::Text,
            };
            cx.emit(BarEvent::Show(id));
        }
        cx.notify();
    }

    fn pick_type(&mut self, id: DemoId, cx: &mut Context<Self>) {
        self.last_2d = id;
        self.active = Some(Kind::TwoD);
        cx.emit(BarEvent::Show(id));
        cx.notify();
    }

    /// Activate button `i` in the flat list (tops, then 2D demos).
    fn activate(&mut self, i: usize, cx: &mut Context<Self>) {
        match TOPS.get(i) {
            Some((top, _)) => self.pick_top(*top, cx),
            None => {
                let id = two_d().nth(i - TOPS.len()).expect("button index is in range").id;
                self.pick_type(id, cx);
            }
        }
    }

    /// Number of buttons on screen: the 2D demos show only while 2D is active.
    fn visible(&self) -> usize {
        if self.active == Some(Kind::TwoD) { self.focus.len() } else { TOPS.len() }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        let n = self.visible();
        let Some(at) = self.focus[..n].iter().position(|h| h.is_focused(window)) else {
            return;
        };
        let key = ev.keystroke.key.as_str();
        let to = match (key, m.shift) {
            ("right", _) | ("tab", false) => (at + 1) % n,
            ("left", _) | ("tab", true) => (at + n - 1) % n,
            ("escape", _) => {
                cx.emit(BarEvent::Leave);
                cx.stop_propagation();
                return;
            }
            ("home", _) => 0,
            ("end", _) => n - 1,
            ("enter" | "space", _) => {
                self.activate(at, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        window.focus(&self.focus[to], cx);
        cx.stop_propagation();
        cx.notify();
    }

    fn button(
        &self,
        i: usize,
        label: &str,
        on: bool,
        expandable: bool,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let label: SharedString = label.to_owned().into();
        div()
            .id(SharedString::from(format!("demo-bar-{i}")))
            .role(Role::Button)
            .aria_label(label.clone())
            .when(expandable, |d| d.aria_expanded(on))
            .when(disabled, |d| d.aria_description("not available yet"))
            .track_focus(&self.focus[i])
            .tab_stop(!disabled)
            .h(px(24.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(rgb(if on { ACCENT } else { GREY }))
            .bg(rgb(if on { ON } else { BG }))
            .text_color(rgb(if disabled { GREY } else { TEXT }))
            .when(!disabled, |d| {
                d.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus[i], cx);
                    this.activate(i, cx);
                }))
            })
            .focus_visible(|s| s.border_color(rgb(ACCENT)))
            .child(label)
    }
}

impl Focusable for DemoBar {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus[0].clone()
    }
}

impl Render for DemoBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = || div().flex().items_center().gap(px(6.0)).px(px(8.0)).py(px(3.0));
        let mut tops = row();
        for (i, (top, label)) in TOPS.iter().enumerate() {
            let on = self.active == Some(*top);
            let button = self.button(i, label, on, *top != Kind::ThreeD, *top == Kind::ThreeD, cx);
            tops = tops.child(button);
        }
        let mut bar = div()
            .id("demo-bar")
            .role(Role::Group)
            .aria_label("demo bar")
            .on_key_down(cx.listener(Self::on_key_down))
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_size(px(12.0))
            .child(tops);
        if self.active == Some(Kind::TwoD) {
            let mut types = row();
            for (j, demo) in two_d().enumerate() {
                let button = self.button(TOPS.len() + j, demo.label, self.last_2d == demo.id, false, false, cx);
                types = types.child(button);
            }
            bar = bar.child(types);
        }
        bar
    }
}
