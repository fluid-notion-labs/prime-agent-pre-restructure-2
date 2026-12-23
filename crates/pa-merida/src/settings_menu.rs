//! Top-right hamburger button with a small inert dropdown.

use gpui::prelude::*;
use gpui::{
    div, px, rgb, App, ClickEvent, Context, FocusHandle, Focusable, KeyDownEvent, Render, Role,
    Stateful, Window,
};

/// Palette: dark surfaces and menu items.
const BG: u32 = 0x1e_1e_24;
const ITEM_HOVER: u32 = 0x2a_2a_33;
const TEXT: u32 = 0xd8_d8_df;
const ICON: u32 = 0x9a_9a_a5;
const FOCUS_RING: u32 = 0x3a_6a_a0;
const ROW_SEL: u32 = 0x2a_2a_38;

/// Menu entries, inert for now — real actions land with the daemon client.
const ITEMS: [&str; 3] = ["Settings", "Model", "About"];

/// Hamburger button opening a small dropdown with inert items.
pub struct SettingsMenu {
    open: bool,
    focus_handle: FocusHandle,
    /// Keyboard selection index while the menu is open and focused.
    selected: usize,
    /// Focus to restore when the menu closes via keyboard (set after construction).
    return_focus: Option<FocusHandle>,
}

impl SettingsMenu {
    /// New menu, closed.
    #[must_use]
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: false,
            focus_handle: cx.focus_handle(),
            selected: 0,
            return_focus: None,
        }
    }

    /// Set the focus handle to restore when the menu is dismissed by keyboard.
    /// Call once after both Composer and SettingsMenu are created.
    pub fn set_return_focus(&mut self, handle: FocusHandle) {
        self.return_focus = Some(handle);
    }

    /// Whether the menu is currently open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Return a clone of this menu's focus handle (used by the composer
    /// to transfer keyboard focus into the menu on open).
    pub fn menu_focus(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Toggle open/closed state and reset keyboard selection.
    pub fn toggle_open_state(&mut self) {
        self.open = !self.open;
        self.selected = 0;
    }

    fn close_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        if let Some(ref h) = self.return_focus {
            window.focus(h, cx);
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let key = event.keystroke.key.as_str();
        match key {
            "escape" => self.close_keyboard(window, cx),
            "enter" => self.close_keyboard(window, cx),
            "up" => {
                self.selected = self.selected.saturating_sub(1);
                cx.notify();
            }
            "down" => {
                self.selected = (self.selected + 1).min(ITEMS.len() - 1);
                cx.notify();
            }
            _ => {}
        }
    }

    /// One dropdown row; `kb_sel` indicates keyboard selection.
    fn item(label: &'static str, kb_sel: bool, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        div()
            .id(format!("menu-item-{label}"))
            .role(Role::MenuItem)
            .aria_label(label)
            .px_3()
            .py_1()
            .text_size(px(12.0))
            .text_color(rgb(TEXT))
            .cursor_pointer()
            .when(kb_sel, |d| {
                d.border_l_2()
                    .border_color(rgb(FOCUS_RING))
                    .bg(rgb(ROW_SEL))
            })
            .when(!kb_sel, |d| d.border_l_2().border_color(rgb(0_u32)))
            .hover(|style| style.bg(rgb(ITEM_HOVER)))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_keyboard(window, cx);
            }))
            .child(label)
    }

    /// The three-bar hamburger glyph.
    fn hamburger() -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .children((0..3).map(|_| div().w(px(14.0)).h(px(2.0)).rounded_full().bg(rgb(ICON))))
    }
}

impl Focusable for SettingsMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected;
        div()
            .relative()
            // Outer container tracks focus so on_key_down fires for button + dropdown.
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .id("menu-button")
                    .role(Role::Button)
                    .aria_label(if self.open {
                        "Settings menu, open"
                    } else {
                        "Settings menu"
                    })
                    .tab_stop(true)
                    .h(px(28.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(BG)))
                    .focus_visible(|style| style.border_color(rgb(FOCUS_RING)))
                    .border_1()
                    .border_color(rgb(0))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        if this.open {
                            this.close_keyboard(window, cx);
                        } else {
                            this.open = true;
                            this.selected = 0;
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    }))
                    .child(Self::hamburger()),
            )
            .when(self.open, |menu| {
                menu.child(
                    div()
                        .absolute()
                        .top(px(30.0))
                        .right(px(0.0))
                        .w(px(160.0))
                        .flex()
                        .flex_col()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(0x2a_2a_33))
                        .bg(rgb(BG))
                        .py_1()
                        .shadow_lg()
                        .id("settings-menu")
                        .role(Role::Menu)
                        .aria_label("settings-menu")
                        .children(
                            ITEMS
                                .iter()
                                .enumerate()
                                .map(|(i, &label)| Self::item(label, i == selected, cx)),
                        ),
                )
            })
    }
}
