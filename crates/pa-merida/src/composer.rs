//! Bottom message box: bash/zsh/VSCode-style draft editing (motions,
//! kills, selection via the system clipboard) and the send seam.

use gpui::prelude::*;
use gpui::ScrollHandle;
use gpui::{
    div, px, rgb, App, ClipboardItem, Context, Entity, FocusHandle, Focusable, Font, KeyDownEvent,
    MouseButton, MouseDownEvent, Render, Role, StyledText, TextRun, Window,
};

use crate::app_state::{AppMode, AppState, ConnectionStatus, MessageSink, TranscriptRow, UiUpdate};
use crate::editing::{line_spans, Draft, Span, SpanKind};
use crate::keymap::{lookup, Action, KeyTier};
use crate::model_chooser::ChooserCommit;
use crate::settings_menu::SettingsMenu;

/// True when the held modifiers still allow typing text: shift is fine
/// (it produces capitals and symbols), command modifiers are not.
fn types_text(modifiers: &gpui::Modifiers) -> bool {
    !(modifiers.control || modifiers.alt || modifiers.platform || modifiers.function)
}

/// Palette: dark surfaces, dim placeholder, selection and caret accents.
const BG: u32 = 0x16_16_1b;
const FIELD_BG: u32 = 0x1e_1e_24;
const TEXT: u32 = 0xd8_d8_df;
const PLACEHOLDER: u32 = 0x6a_6a_75;
const CARET_BG: u32 = 0xd8_d8_df;
const CARET_FG: u32 = 0x10_10_14;
/// Width in px of the bar caret in an empty, focused field (was 2.0).
pub(crate) const CARET_BAR_WIDTH: f32 = 1.0;
const SEL_BG: u32 = 0x2a_4a_6a;
const FOCUS_RING: u32 = 0x3a_6a_a0;

/// Bottom message box: edits its own draft model and sends on Enter.
pub struct Composer {
    state: Entity<AppState>,
    /// Outgoing-message seam; the wiring provides [`crate::wiring::DaemonSink`].
    sink: Box<dyn MessageSink>,
    draft: Draft,
    focus_handle: FocusHandle,
    /// Settings menu entity; ctrl-, toggles it and transfers keyboard focus.
    settings: Entity<SettingsMenu>,
}

impl Composer {
    /// New composer over the shared state, sending through `sink`.
    pub fn new(
        state: Entity<AppState>,
        sink: Box<dyn MessageSink>,
        settings: Entity<SettingsMenu>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            state,
            sink,
            draft: Draft::default(),
            focus_handle: cx.focus_handle(),
            settings,
        }
    }

    /// Enter: send the draft through the seam, echo it into the transcript,
    /// and clear the field.
    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.draft.text().to_owned();
        if text.is_empty() {
            return;
        }
        if !matches!(
            self.state.read(cx).status(),
            ConnectionStatus::Connected { .. }
        ) {
            self.state.update(cx, |state, _| {
                state.apply_update(
                    UiUpdate::Error("Not connected to a session yet; message not sent.".to_owned()),
                    &mut || {},
                );
            });
            cx.notify();
            return;
        }
        self.sink.send_message(&text);
        self.state.update(cx, |state, _| {
            state.push_row(TranscriptRow::User { text });
        });
        self.draft.clear();
        cx.notify();
    }

    /// A kill: write the killed text to the clipboard (the kill ring IS the
    /// system clipboard — every kill replaces its contents).
    fn write_kill(&mut self, killed: Option<String>, cx: &mut Context<Self>) {
        if let Some(killed) = killed {
            cx.write_to_clipboard(ClipboardItem::new_string(killed));
        }
    }

    /// Yank: paste the clipboard at the cursor.
    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.draft.insert(&text);
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let modifiers = &keystroke.modifiers;
        let shift = modifiers.shift;
        let ctrl = modifiers.control;
        let alt = modifiers.alt;

        match key {
            // Inner-circle keys: live from first frame, always handled regardless of
            // other modifier combos.
            _ if {
                let b = lookup(ctrl, alt, shift, key);
                b.map(|b| b.tier == KeyTier::InnerCircle).unwrap_or(false)
            } =>
            {
                if let Some(b) = lookup(ctrl, alt, shift, key) {
                    match b.action {
                        Action::ToggleTasklist => {
                            self.state.update(cx, |state, _| {
                                state.toggle_tasklist();
                            });
                            cx.notify();
                        }
                        Action::TogglePalette => {
                            self.state.update(cx, |state, _| {
                                state.toggle_view_picker();
                            });
                            cx.notify();
                        }
                        Action::ToggleModelChooser => {
                            let opened = self.state.update(cx, |state, _| {
                                state.toggle_model_chooser()
                                    && state.mode() == AppMode::ModelChooser
                            });
                            if opened {
                                self.sink.request_models();
                            }
                            cx.notify();
                        }
                        Action::ToggleSessionTree => {
                            self.state.update(cx, |state, _| {
                                state.toggle_session_tree();
                            });
                            cx.notify();
                        }
                        Action::ToggleSynopsis => {
                            self.state.update(cx, |state, _| {
                                state.toggle_synopsis();
                            });
                            cx.notify();
                        }
                        Action::PrevFacet => {
                            self.state.update(cx, |state, _| {
                                state.cycle_facet(-1);
                            });
                            cx.notify();
                        }
                        Action::NextFacet => {
                            self.state.update(cx, |state, _| {
                                state.cycle_facet(1);
                            });
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            }
            // ── view-picker key routing ──────────────────────────────────────────
            _ if self.state.read(cx).mode() == AppMode::ViewPicker => {
                match key {
                    "escape" if !modifiers.modified() => {
                        self.state.update(cx, |state, _| {
                            state.exit_mode();
                        });
                        cx.notify();
                    }
                    "enter" if !modifiers.modified() => {
                        self.state.update(cx, |state, _| {
                            let filter = state.picker_commit();
                            state.set_view_filter(filter);
                            state.exit_mode();
                        });
                        cx.notify();
                    }
                    "backspace" if !modifiers.modified() => {
                        self.state.update(cx, |state, _| {
                            state.picker_backspace();
                        });
                        cx.notify();
                    }
                    "up" | "k" if !modifiers.modified() => {
                        self.state.update(cx, |state, _| {
                            state.picker_move(-1);
                        });
                        cx.notify();
                    }
                    "down" | "j" if !modifiers.modified() => {
                        self.state.update(cx, |state, _| {
                            state.picker_move(1);
                        });
                        cx.notify();
                    }
                    _ => {
                        // Type-to-filter: append printable chars.
                        if types_text(modifiers) {
                            if let Some(ch) = keystroke.key_char.as_ref() {
                                self.state.update(cx, |state, _| {
                                    state.picker_push_char(ch);
                                });
                                cx.notify();
                            }
                        }
                    }
                }
            }
            // ── model-chooser key routing ────────────────────────────────────────
            // Only the arrow keys move: letters (j, k included) are search text.
            _ if self.state.read(cx).mode() == AppMode::ModelChooser => {
                if modifiers.modified() {
                    return;
                }
                match key {
                    "escape" => {
                        self.state.update(cx, |state, _| state.exit_mode());
                    }
                    "enter" => {
                        let commit = self.state.update(cx, |state, _| {
                            let commit = state.chooser_mut().commit();
                            if matches!(commit, ChooserCommit::Select { .. }) {
                                state.exit_mode();
                            }
                            commit
                        });
                        if let ChooserCommit::Select { provider, model_id } = commit {
                            self.sink.select_model(&provider, &model_id);
                        }
                    }
                    "backspace" => {
                        self.state
                            .update(cx, |state, _| state.chooser_mut().backspace());
                    }
                    "up" => {
                        self.state
                            .update(cx, |state, _| state.chooser_mut().move_selection(-1));
                    }
                    "down" => {
                        self.state
                            .update(cx, |state, _| state.chooser_mut().move_selection(1));
                    }
                    _ => {
                        if let Some(text) = keystroke.key_char.as_ref() {
                            self.state
                                .update(cx, |state, _| state.chooser_mut().push_text(text));
                        }
                    }
                }
                cx.notify();
            }
            // ── session-tree key routing ─────────────────────────────────────────
            // Up/down move, enter/right expand, left collapse, esc returns to chat.
            _ if self.state.read(cx).mode() == AppMode::SessionTree => match key {
                "escape" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.exit_mode();
                    });
                    cx.notify();
                }
                "up" | "k" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.session_tree_move_up();
                    });
                    cx.notify();
                }
                "down" | "j" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.session_tree_move_down();
                    });
                    cx.notify();
                }
                "enter" | "right" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.session_tree_expand();
                    });
                    cx.notify();
                }
                "left" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.session_tree_collapse();
                    });
                    cx.notify();
                }
                _ => {}
            },
            // ── synopsis key routing ─────────────────────────────────────────────
            // Up/down scroll the transcript, esc returns to chat.
            _ if self.state.read(cx).mode() == AppMode::Synopsis => match key {
                "escape" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.exit_mode();
                    });
                    cx.notify();
                }
                "up" | "k" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.synopsis_move_up();
                    });
                    cx.notify();
                }
                "down" | "j" if !modifiers.modified() => {
                    self.state.update(cx, |state, _| {
                        state.synopsis_move_down();
                    });
                    cx.notify();
                }
                _ => {}
            },
            // Tasklist keeps the composer focused but hidden: its draft must not
            // move or change. Esc (exit) and page scrolling stay live below.
            _ if self.state.read(cx).mode() == AppMode::Tasklist
                && !matches!(key, "escape" | "pageup" | "pagedown") => {}
            // ── normal chat key routing ───────────────────────────────────────────
            // gap-5: ctrl-, opens/closes the settings menu (Other tier; standard shortcut)
            "," if ctrl => {
                let was_open = self.settings.read(cx).is_open();
                let settings_focus = self.settings.read(cx).menu_focus();
                self.settings.update(cx, |s, cx| {
                    s.toggle_open_state();
                    cx.notify();
                });
                if !was_open {
                    window.focus(&settings_focus, cx);
                }
                cx.notify();
            }
            "enter" if !modifiers.modified() => {
                self.send(cx);
            }
            "backspace" if alt => {
                let killed = self.draft.kill_prev_word();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "backspace" => {
                self.draft.backspace();
                cx.notify();
            }
            "delete" if ctrl => {
                let killed = self.draft.kill_next_word();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "delete" => {
                self.draft.forward_delete();
                cx.notify();
            }
            "left" if ctrl || alt => self.draft.move_prev_word(shift),
            "left" => self.draft.move_left(shift),
            "right" if ctrl || alt => self.draft.move_next_word(shift),
            "right" => self.draft.move_right(shift),
            "up" => self.draft.move_up(shift),
            "down" => self.draft.move_down(shift),
            "home" => {
                if ctrl {
                    let handle: ScrollHandle = self.state.read(cx).transcript_scroll().clone();
                    handle.set_offset(gpui::Point::default());
                    cx.notify();
                } else {
                    self.draft.move_line_start(shift);
                }
            }
            "end" => {
                if ctrl {
                    let handle: ScrollHandle = self.state.read(cx).transcript_scroll().clone();
                    handle.scroll_to_bottom();
                    cx.notify();
                } else {
                    self.draft.move_line_end(shift);
                }
            }
            "a" if ctrl => self.draft.move_line_start(shift),
            "e" if ctrl => self.draft.move_line_end(shift),
            "b" if alt => self.draft.move_prev_word(shift),
            "f" if alt => self.draft.move_next_word(shift),
            "k" if ctrl => {
                let killed = self.draft.kill_to_line_end();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "u" if ctrl => {
                let killed = self.draft.kill_to_line_start();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "w" if ctrl => {
                let killed = self.draft.kill_prev_word();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "d" if alt => {
                let killed = self.draft.kill_next_word();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "y" if ctrl => self.paste(cx),
            "c" if ctrl => {
                if let Some(selected) = self.draft.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected));
                } else {
                    self.draft.kill_all();
                }
                cx.notify();
            }
            "x" if ctrl => {
                let killed = self.draft.cut();
                self.write_kill(killed, cx);
                cx.notify();
            }
            "v" if ctrl => self.paste(cx),
            // ── transcript scroll (gap-4: other tier, never clash existing keymap) ──
            // PageUp/PageDown: scroll by ~1 screen height.
            // ctrl-Home/ctrl-End: jump to top/bottom.
            "pageup" if !alt => {
                let handle: ScrollHandle = self.state.read(cx).transcript_scroll().clone();
                let mut off = handle.offset();
                off.y = (off.y + gpui::px(300.0)).min(gpui::px(0.0));
                handle.set_offset(off);
                cx.notify();
            }
            "pagedown" if !alt => {
                let handle: ScrollHandle = self.state.read(cx).transcript_scroll().clone();
                let max = handle.max_offset();
                let mut off = handle.offset();
                off.y = (off.y - gpui::px(300.0)).max(max.y);
                handle.set_offset(off);
                cx.notify();
            }
            "escape" if !modifiers.modified() => {
                // In tasklist mode: Esc returns to chat.
                let mode_changed = self.state.update(cx, |state, _| state.exit_mode());
                if mode_changed {
                    cx.notify();
                }
                // Do not consume: let it fall through for other escape uses.
            }
            _ if types_text(modifiers) => {
                // Drop all non-character keys while in tasklist or view-picker mode.
                let mode = self.state.read(cx).mode();
                let draft_active = matches!(mode, AppMode::Chat);
                if draft_active {
                    if let Some(typed) = keystroke.key_char.as_ref() {
                        self.draft.insert(typed);
                        cx.notify();
                    }
                }
            }
            _ => {}
        }
        // Motion keys change only the cursor; without this the drawn caret
        // would stay behind while the real one moves.
        cx.notify();
    }

    /// One line of the draft as a flex row of styled slices: the text up
    /// to the caret (with selection highlight), the caret itself, the rest.
    /// `offset` is this line's start as a char offset into the whole draft.
    fn line_element(
        &self,
        index: usize,
        offset: usize,
        line: &str,
        font: &Font,
        focused: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let (sel_start, sel_end) = self.draft.selection_range();
        let (cursor_line, cursor_col) = self.draft.cursor_line_col();
        let line_len = line.chars().count();
        let sel = (
            sel_start.saturating_sub(offset).min(line_len),
            sel_end.saturating_sub(offset).min(line_len),
        );
        let caret = (focused && index == cursor_line).then_some(cursor_col);
        let spans = line_spans(line, sel.0, sel.1, caret);

        // One text flow, so a long line wraps with the caret inside it. At end
        // of line the caret is a highlighted blank.
        let spans = block_caret(spans);

        let mut line = div()
            .id(format!("line-{index}"))
            .flex()
            .flex_row()
            .min_h(px(20.0));
        if let Some((text, runs)) = styled(&spans, font) {
            line = line.child(StyledText::new(text).with_runs(runs));
        }
        line
    }
}

/// Give the end-of-line caret (an empty span) a blank character to paint.
fn block_caret(mut spans: Vec<Span>) -> Vec<Span> {
    for span in &mut spans {
        if span.kind == SpanKind::Caret && span.text.is_empty() {
            span.text.push(' ');
        }
    }
    spans
}

/// Flatten spans into (text, runs) for `StyledText`; `None` when empty.
fn styled(spans: &[Span], font: &Font) -> Option<(String, Vec<TextRun>)> {
    if spans.is_empty() {
        return None;
    }
    let mut text = String::new();
    let runs = spans
        .iter()
        .map(|span| {
            let (color, background_color) = match span.kind {
                SpanKind::Plain => (TEXT, None),
                SpanKind::Selected => (TEXT, Some(SEL_BG)),
                SpanKind::Caret => (CARET_FG, Some(CARET_BG)),
            };
            text.push_str(&span.text);
            TextRun {
                len: span.text.len(),
                font: font.clone(),
                color: rgb(color).into(),
                background_color: background_color.map(|bg| rgb(bg).into()),
                underline: None,
                strikethrough: None,
            }
        })
        .collect();
    Some((text, runs))
}

impl Focusable for Composer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.draft.is_empty();
        let focused = self.focus_handle.is_focused(window);
        let font = window.text_style().font();
        let lines: Vec<String> = self.draft.text().split('\n').map(str::to_owned).collect();
        let mut offsets = Vec::with_capacity(lines.len());
        let mut offset = 0;
        for line in &lines {
            offsets.push(offset);
            offset += line.chars().count() + 1;
        }

        div().w_full().px_3().py_2().bg(rgb(BG)).child(
            div()
                .id("composer-field")
                .role(Role::TextInput)
                .aria_label("Message")
                .key_context("Composer")
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(Self::on_key_down))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _event: &MouseDownEvent, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }),
                )
                .cursor_text()
                .min_h(px(40.0))
                .w_full()
                .flex()
                .flex_col()
                .justify_center()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(FIELD_BG))
                .text_size(px(13.0))
                .text_color(rgb(TEXT))
                .when(focused, |field| {
                    field.border_1().border_color(rgb(FOCUS_RING))
                })
                .when(empty && !focused, |field| {
                    field
                        .text_color(rgb(PLACEHOLDER))
                        .child("Message prime-agent…")
                })
                .when(empty && focused, |field| {
                    field.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .w(px(CARET_BAR_WIDTH))
                                    .h(px(16.0))
                                    .rounded(px(1.0))
                                    .bg(rgb(CARET_BG)),
                            )
                            .child(
                                div()
                                    .ml(px(4.0))
                                    .text_color(rgb(PLACEHOLDER))
                                    .child("Message prime-agent…"),
                            ),
                    )
                })
                .when(!empty, |field| {
                    field.children(lines.iter().enumerate().map(|(index, line)| {
                        self.line_element(index, offsets[index], line, &font, focused)
                    }))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    #[test]
    fn end_of_line_caret_paints_a_blank_inside_the_text_flow() {
        let spans = block_caret(line_spans("ab", 0, 0, Some(2)));
        let (text, runs) = styled(&spans, &Font::default()).expect("spans");
        assert_eq!(text, "ab ");
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        assert_eq!(spans.last().map(|span| span.kind), Some(SpanKind::Caret));
    }

    #[test]
    fn caret_on_an_empty_line_is_one_blank() {
        let spans = block_caret(line_spans("", 0, 0, Some(0)));
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, " ");
    }

    #[test]
    fn shift_still_types_but_command_modifiers_do_not() {
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        let ctrl = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        assert_eq!(
            [
                types_text(&Modifiers::default()),
                types_text(&shift),
                types_text(&ctrl)
            ],
            [true, true, false]
        );
    }
}
