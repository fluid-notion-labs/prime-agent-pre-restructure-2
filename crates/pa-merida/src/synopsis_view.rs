//! Synopsis facet: drills into one session and shows its transcript from
//! the beginning. S0 ships a mock transcript — the real session load is not
//! wired yet. Read-only; up/down scroll the view.

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Entity, Render, Role, SharedString, Window};

use crate::app_state::AppState;

// ── palette ──────────────────────────────────────────────────────────────────
const BG: u32 = 0x10_10_14;
const HEADER_BG: u32 = 0x16_16_1b;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
const USER_COLOR: u32 = 0x4a_9a_df;
const ASSISTANT_COLOR: u32 = 0x3f_bf_6f;
const TOOL_COLOR: u32 = 0xd9_a2_4a;
const MUTED: u32 = 0x6a_6a_75;

/// One row of the mock synopsis transcript.
#[derive(Debug, Clone, Copy)]
pub struct SynopsisRow {
    pub timestamp: &'static str,
    pub speaker: Speaker,
    pub text: &'static str,
}

/// Who said a synopsis row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    User,
    Assistant,
    Tool,
}

/// Mock transcript for S0 — a short session loaded from the beginning.
pub const MOCK_TRANSCRIPT: &[SynopsisRow] = &[
    SynopsisRow {
        timestamp: "00:00",
        speaker: Speaker::User,
        text: "hello, can you help me with the facets project?",
    },
    SynopsisRow {
        timestamp: "00:01",
        speaker: Speaker::Assistant,
        text: "Of course. I would be happy to help with facets. What would you like to know?",
    },
    SynopsisRow {
        timestamp: "00:02",
        speaker: Speaker::User,
        text: "I want to build a session tree view.",
    },
    SynopsisRow {
        timestamp: "00:03",
        speaker: Speaker::Assistant,
        text: "Good idea. Let me start by exploring the current codebase structure.",
    },
    SynopsisRow {
        timestamp: "00:04",
        speaker: Speaker::Tool,
        text: "bash: ls crates/pa-merida/src/",
    },
    SynopsisRow {
        timestamp: "00:05",
        speaker: Speaker::Assistant,
        text: "I can see the current layout. Let me plan the implementation step by step.",
    },
];

/// Full-screen synopsis view. Renders the mock transcript read-only.
pub struct SynopsisView {
    state: Entity<AppState>,
}

impl SynopsisView {
    /// New view over the shared state entity.
    #[must_use]
    pub fn new(state: Entity<AppState>) -> Self {
        Self { state }
    }
}

impl Render for SynopsisView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scroll = self.state.read(cx).synopsis_scroll();

        let mut list = div()
            .id("synopsis")
            .role(Role::List)
            .aria_label("synopsis transcript")
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .bg(rgb(BG));

        // Header
        list = list.child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .bg(rgb(HEADER_BG))
                .text_color(rgb(TEXT_DIM))
                .child(format!(
                    "synopsis — {} (from start, {} rows)",
                    self.state.read(cx).synopsis_session_label(),
                    MOCK_TRANSCRIPT.len()
                )),
        );

        for (idx, row) in MOCK_TRANSCRIPT.iter().enumerate() {
            let visible = idx >= scroll;
            if !visible {
                continue;
            }
            let (speaker_label, color) = match row.speaker {
                Speaker::User => ("user", USER_COLOR),
                Speaker::Assistant => ("assistant", ASSISTANT_COLOR),
                Speaker::Tool => ("tool", TOOL_COLOR),
            };
            let ts: SharedString = row.timestamp.into();
            let text: SharedString = row.text.into();
            let spk: SharedString = speaker_label.into();
            let aria = format!("{} at {}: {}", spk, ts, row.text);

            list = list.child(
                div()
                    .id(format!("synopsis-row-{idx}"))
                    .role(Role::ListItem)
                    .aria_label(aria)
                    .flex()
                    .items_start()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(5.0))
                    .child(div().text_color(rgb(MUTED)).child(ts))
                    .child(div().text_color(rgb(color)).child(spk))
                    .child(div().flex_1().min_w_0().text_color(rgb(TEXT)).child(text)),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .id("synopsis-view")
            .role(Role::Group)
            .aria_label("synopsis")
            .child(list)
    }
}
