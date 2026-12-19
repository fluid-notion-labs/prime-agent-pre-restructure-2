//! Scrolling list of transcript rows rendered from the shared state.
//! Rows are filtered by the active [`ViewFilter`] before rendering.

use gpui::prelude::*;
use gpui::{
    div, px, relative, rgb, AnyElement, Context, Entity, Render, Role, ScrollHandle, Window,
};

use crate::app_state::{AppState, TranscriptRow, ViewFilter};

/// Palette: dark surfaces, muted labels, per-variant text tones.
const BG: u32 = 0x10_10_14;
const LABEL: u32 = 0x7c_7c_88;
const TEXT: u32 = 0xd8_d8_df;
const TOOL_TEXT: u32 = 0xa8_c4_e0;

/// One transcript row as a styled line: label plus body.
fn row_element(index: usize, row: &TranscriptRow) -> AnyElement {
    let (speaker, text, body_color) = match row {
        TranscriptRow::User { text } => ("you".to_owned(), text.clone(), TEXT),
        TranscriptRow::Assistant { text } => ("assistant".to_owned(), text.clone(), TEXT),
        TranscriptRow::Tool { name, text } => (name.clone(), text.clone(), TOOL_TEXT),
    };
    // Label is the message text (truncated to stay concise); the speaker is the description.
    let preview: String = text.chars().take(120).collect();
    div()
        .id(format!("row-{index}"))
        .role(Role::ListItem)
        .aria_label(preview)
        .aria_description(speaker.clone())
        .flex()
        .gap_2()
        .text_size(px(13.0))
        .text_color(rgb(body_color))
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .text_color(rgb(LABEL))
                .child(speaker),
        )
        .child(div().flex_1().min_w_0().child(text))
        .into_any_element()
}

/// Empty-state message: different text when a filter is active vs no data yet.
fn empty_message(filter: ViewFilter) -> String {
    match filter {
        ViewFilter::All | ViewFilter::Protocol => "No messages yet".to_owned(),
        other => format!("{}: no messages yet", other.label()),
    }
}

/// Scrolling transcript: rows from app state filtered by the active view filter.
pub struct TranscriptView {
    state: Entity<AppState>,
}

impl TranscriptView {
    /// New transcript view reading the shared state entity.
    #[must_use]
    pub fn new(state: Entity<AppState>) -> Self {
        Self { state }
    }
}

impl Render for TranscriptView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.state.read(cx);
        let filter = st.view_filter();
        let rows: Vec<TranscriptRow> = st
            .transcript()
            .iter()
            .filter(|row| filter.matches(row))
            .cloned()
            .collect();

        let scroll_handle: ScrollHandle = st.transcript_scroll().clone();
        div()
            .id("transcript")
            .role(Role::List)
            .aria_label("Transcript")
            .track_scroll(&scroll_handle)
            .flex_1()
            .w(relative(1.0))
            .overflow_y_scroll()
            .overflow_x_hidden()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(BG))
            .children(rows.is_empty().then(|| {
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(LABEL))
                    .child(empty_message(filter))
            }))
            .children(
                rows.iter()
                    .enumerate()
                    .map(|(index, row)| row_element(index, row)),
            )
    }
}
