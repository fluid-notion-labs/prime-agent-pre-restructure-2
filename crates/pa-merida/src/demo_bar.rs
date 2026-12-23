//! Demo bar: a slim row of buttons along the top of the window. Always visible.
//! `Text` opens the text tree demos, `2D` opens a sub-row of drawn view types,
//! `3D` is a placeholder until it is built. The bar only emits [`BarEvent`]s;
//! the app owns the demo screen and its focus.

use gpui::accesskit::Role;
use gpui::prelude::*;
use gpui::{
    div, px, rgb, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Render,
    SharedString, Window,
};

const BG: u32 = 0x16_16_1b;
const TEXT: u32 = 0xd8_d8_df;
const GREY: u32 = 0x55_55_60;
const ON: u32 = 0x2a_2a_36;
const ACCENT: u32 = 0x5a_8a_f0;

/// A 2D view type: one registry entry. `section` indexes the demo screen's sections.
pub struct TwoDType {
    pub label: &'static str,
    pub section: usize,
}

/// Add a 2D view type (treemap, circle pack, grid, ...) here; the bar needs no other change.
pub const TWO_D_TYPES: &[TwoDType] = &[
    TwoDType { label: "tree", section: 0 },
    TwoDType { label: "spring graph", section: 3 },
    TwoDType { label: "others", section: 2 },
];

/// Demo screen section opened by the `Text` button.
const TEXT_SECTION: usize = 0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Top {
    Text,
    TwoD,
    ThreeD,
}

const TOPS: [(Top, &str); 3] = [(Top::Text, "Text"), (Top::TwoD, "2D"), (Top::ThreeD, "3D (soon)")];

pub enum BarEvent {
    /// Show this demo screen section (opens the screen if closed).
    Show(usize),
    /// Close the demo screen.
    Hide,
    /// Esc on the bar: give focus back to the app's default target.
    Leave,
}

impl EventEmitter<BarEvent> for DemoBar {}

pub struct DemoBar {
    active: Option<Top>,
    /// Index into [`TWO_D_TYPES`] of the last chosen 2D type.
    last_2d: usize,
    /// One handle per button: the tops, then the 2D types.
    focus: Vec<FocusHandle>,
}

impl DemoBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            active: None,
            last_2d: 0,
            focus: (0..TOPS.len() + TWO_D_TYPES.len()).map(|_| cx.focus_handle()).collect(),
        }
    }

    pub fn active(&self) -> Option<Top> {
        self.active
    }

    pub fn last_2d(&self) -> usize {
        self.last_2d
    }

    /// Follow the demo screen (it can also be changed by its own keys).
    pub fn sync(&mut self, demo_open: bool, section: Option<usize>, cx: &mut Context<Self>) {
        let was = (self.active, self.last_2d);
        self.active = match (demo_open, section) {
            (true, Some(s)) if self.active == Some(Top::TwoD) && TWO_D_TYPES[self.last_2d].section == s => {
                Some(Top::TwoD)
            }
            (true, Some(TEXT_SECTION)) => Some(Top::Text),
            (true, Some(s)) => TWO_D_TYPES.iter().position(|t| t.section == s).map(|i| {
                self.last_2d = i;
                Top::TwoD
            }),
            (true, None) | (false, _) => None,
        };
        if was != (self.active, self.last_2d) {
            cx.notify();
        }
    }

    fn pick_top(&mut self, top: Top, cx: &mut Context<Self>) {
        if top == Top::ThreeD {
            return;
        }
        if self.active == Some(top) {
            self.active = None;
            cx.emit(BarEvent::Hide);
        } else {
            self.active = Some(top);
            let section = match top {
                Top::TwoD => TWO_D_TYPES[self.last_2d].section,
                Top::Text | Top::ThreeD => TEXT_SECTION,
            };
            cx.emit(BarEvent::Show(section));
        }
        cx.notify();
    }

    fn pick_type(&mut self, i: usize, cx: &mut Context<Self>) {
        self.last_2d = i;
        self.active = Some(Top::TwoD);
        cx.emit(BarEvent::Show(TWO_D_TYPES[i].section));
        cx.notify();
    }

    /// Activate button `i` in the flat list (tops, then types).
    fn activate(&mut self, i: usize, cx: &mut Context<Self>) {
        match TOPS.get(i) {
            Some((top, _)) => self.pick_top(*top, cx),
            None => self.pick_type(i - TOPS.len(), cx),
        }
    }

    /// Number of buttons on screen: the types show only while 2D is active.
    fn visible(&self) -> usize {
        if self.active == Some(Top::TwoD) { self.focus.len() } else { TOPS.len() }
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
            let button = self.button(i, label, on, *top != Top::ThreeD, *top == Top::ThreeD, cx);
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
        if self.active == Some(Top::TwoD) {
            let mut types = row();
            for (j, t) in TWO_D_TYPES.iter().enumerate() {
                let button = self.button(TOPS.len() + j, t.label, self.last_2d == j, false, false, cx);
                types = types.child(button);
            }
            bar = bar.child(types);
        }
        bar
    }
}
