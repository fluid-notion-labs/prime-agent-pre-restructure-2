//! Model chooser overlay (alt-m): a floating card with a query box and the
//! rows from [`crate::model_chooser::ChooserState`]. A pure view; the
//! composer's key handler drives the state.

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Entity, Render, Role, Window};

use crate::app_state::AppState;
use crate::model_chooser::{ChooserRow, ChooserStep};

const CARD_BG: u32 = 0x1e_1e_26;
const BORDER: u32 = 0x3a_3a_46;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
const SEL_BG: u32 = 0x2a_4a_6a;
const ACTIVE_MARK: u32 = 0x4a_9a_df;
const QUERY_BG: u32 = 0x16_16_1e;

const CARD_W: f32 = 440.0;
/// Maximum rows shown at once.
const MAX_VISIBLE: usize = 12;

/// Keyboard-first provider and model chooser rendered as a floating card.
pub struct ModelChooserView {
    state: Entity<AppState>,
}

impl ModelChooserView {
    /// New chooser reading shared app state.
    #[must_use]
    pub fn new(state: Entity<AppState>) -> Self {
        Self { state }
    }
}

/// First visible row so that `selected` stays in a window of `max` rows.
fn window_start(selected: usize, max: usize) -> usize {
    (selected + 1).saturating_sub(max)
}

impl Render for ModelChooserView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let chooser = state.chooser();
        let current = state.model().cloned();
        let rows = chooser.rows();
        let selected = chooser.selected();
        let query = chooser.query().to_owned();
        let title = match chooser.step() {
            ChooserStep::Provider => "Provider".to_owned(),
            ChooserStep::Model => format!("Model · {}", chooser.provider()),
        };
        let start = window_start(selected, MAX_VISIBLE);

        let list_rows =
            rows.iter()
                .enumerate()
                .skip(start)
                .take(MAX_VISIBLE)
                .map(|(index, row)| {
                    let is_sel = index == selected;
                    let (label, detail, aria, is_current) = match row {
                        ChooserRow::Provider { name, models } => {
                            let is_current = current
                                .as_ref()
                                .is_some_and(|model| model.provider == *name);
                            let count = format!(
                                "{models} {}",
                                if *models == 1 { "model" } else { "models" }
                            );
                            (
                                name.clone(),
                                count.clone(),
                                format!(
                                    "{name}, {count}{}",
                                    if is_current { ", current" } else { "" }
                                ),
                                is_current,
                            )
                        }
                        ChooserRow::Model(model) => {
                            let is_current = current
                                .as_ref()
                                .is_some_and(|c| c.provider == model.provider && c.id == model.id);
                            let mut detail = format!("{}/{}", model.provider, model.id);
                            let context = model.context_label();
                            if !context.is_empty() {
                                detail = format!("{detail} · {context}");
                            }
                            if model.reasoning {
                                detail = format!("{detail} · reasoning");
                            }
                            (
                                model.name.clone(),
                                detail.clone(),
                                format!(
                                    "{}, {detail}{}",
                                    model.name,
                                    if is_current { ", current" } else { "" }
                                ),
                                is_current,
                            )
                        }
                    };
                    div()
                        .id(format!("mc-row-{index}"))
                        .role(Role::ListItem)
                        .aria_label(aria)
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(12.0))
                        .py(px(5.0))
                        .bg(rgb(if is_sel { SEL_BG } else { CARD_BG }))
                        .border_l_2()
                        .border_color(rgb(if is_sel { ACTIVE_MARK } else { CARD_BG }))
                        .child(
                            div()
                                .w(px(14.0))
                                .text_size(px(12.0))
                                .text_color(rgb(ACTIVE_MARK))
                                .child(if is_current { "●" } else { "" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(rgb(TEXT))
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .text_color(rgb(TEXT_DIM))
                                .child(detail),
                        )
                        .into_any_element()
                });

        let note = if !chooser.is_loaded() {
            Some("loading models…")
        } else if rows.is_empty() {
            Some("No matching models")
        } else {
            None
        };
        let note_row = note.map(|note| {
            div()
                .id("mc-note")
                .role(Role::ListItem)
                .aria_label(note)
                .px(px(12.0))
                .py(px(10.0))
                .text_size(px(13.0))
                .text_color(rgb(TEXT_DIM))
                .child(note)
        });

        let current_text = current
            .as_ref()
            .map_or_else(|| "no model reported yet".to_owned(), |model| model.label());
        let query_text = if query.is_empty() {
            "type to search all models…".to_owned()
        } else {
            query.clone()
        };

        let card = div()
            .w(px(CARD_W))
            .bg(rgb(CARD_BG))
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_lg()
            .shadow_xl()
            .overflow_hidden()
            .flex()
            .flex_col()
            .id("mc-group")
            .role(Role::Group)
            .aria_label("model-chooser")
            .child(
                div()
                    .id("mc-title")
                    .role(Role::Label)
                    .aria_label(title.clone())
                    .px(px(12.0))
                    .py(px(6.0))
                    .text_size(px(11.0))
                    .text_color(rgb(TEXT_DIM))
                    .child(title),
            )
            .child(
                div()
                    .id("mc-query")
                    .role(Role::TextInput)
                    .aria_label("mc-query")
                    .px(px(12.0))
                    .py(px(8.0))
                    .bg(rgb(QUERY_BG))
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .text_size(px(13.0))
                    .text_color(rgb(if query.is_empty() { TEXT_DIM } else { TEXT }))
                    .child(query_text),
            )
            .child(
                div()
                    .id("mc-results")
                    .role(Role::List)
                    .aria_label("mc-results")
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .children(list_rows)
                    .children(note_row),
            )
            .child(
                div()
                    .id("mc-footer")
                    .px(px(12.0))
                    .py(px(5.0))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .text_size(px(11.0))
                    .text_color(rgb(TEXT_DIM))
                    .aria_label(format!("current: {current_text}"))
                    .child(format!(
                        "now {current_text} · signed-in providers only · ↑↓ Enter Esc"
                    )),
            );

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.0))
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_follows_the_selection() {
        assert_eq!(window_start(0, 12), 0);
        assert_eq!(window_start(11, 12), 0);
        assert_eq!(window_start(12, 12), 1);
        assert_eq!(window_start(30, 12), 19);
    }
}
