//! View-picker overlay: a keyboard-first combo-select that lists the
//! 15 available view filters.  Ctrl-p opens it; Enter selects; Esc closes.
//!
//! The picker is a pure view — all mutable state (query, selection) lives
//! in [`AppState`] and is driven by the composer's key handler.

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Entity, Render, Role, Window};

use crate::app_state::{AppState, ViewFilter};

// ── palette ──────────────────────────────────────────────────────────────────
const CARD_BG: u32 = 0x1e_1e_26;
const BORDER: u32 = 0x3a_3a_46;
const TEXT: u32 = 0xd8_d8_df;
const TEXT_DIM: u32 = 0x9a_9a_a5;
const GROUP_COLOR: u32 = 0x6a_6a_75;
const SEL_BG: u32 = 0x2a_4a_6a;
const ACTIVE_MARK: u32 = 0x4a_9a_df;
const QUERY_BG: u32 = 0x16_16_1e;

/// Card width in logical pixels.
const CARD_W: f32 = 440.0;
/// Maximum rows shown at once.
const MAX_VISIBLE: usize = 12;

/// Keyboard-first view-filter picker rendered as a floating card.
pub struct ViewPicker {
    state: Entity<AppState>,
}

impl ViewPicker {
    /// New picker reading shared app state.
    #[must_use]
    pub fn new(state: Entity<AppState>) -> Self {
        Self { state }
    }
}

impl Render for ViewPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let st = self.state.read(cx);
        let query = st.picker_query().to_owned();
        let active = st.view_filter();
        let selected = st.picker_selected();
        let filtered = st.picker_filtered();

        // Clamp visible window around selected.
        let (view_start, visible) = visible_window(&filtered, selected, MAX_VISIBLE);

        let query_text = if query.is_empty() {
            "type to filter…".to_owned()
        } else {
            query.clone()
        };
        let query_dim = query.is_empty();

        // Build row elements.
        let rows = visible.iter().enumerate().map(|(i, &filter)| {
            let abs_idx = view_start + i;
            let is_sel = abs_idx == selected;
            let is_active = filter == active;
            let label = filter.label();
            let group = filter.group();
            let aria = format!(
                "{}{}",
                if is_active { "current, " } else { "" },
                if group.is_empty() {
                    String::new()
                } else {
                    format!("group {group}")
                },
            );
            div()
                .id(format!("vp-row-{abs_idx}"))
                .role(Role::ListItem)
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(12.0))
                .py(px(5.0))
                .bg(rgb(if is_sel { SEL_BG } else { CARD_BG }))
                // Non-colour-only focus indicator: 2 px left accent stripe when selected.
                .when(is_sel, |r| r.border_l_2().border_color(rgb(ACTIVE_MARK)))
                .when(!is_sel, |r| {
                    r.border_l_2().border_color(rgb(0x00_00_00_u32))
                })
                .aria_label(label)
                .aria_description(aria)
                // Group badge
                .child(
                    div()
                        .w(px(90.0))
                        .flex_shrink_0()
                        .text_size(px(10.0))
                        .text_color(rgb(GROUP_COLOR))
                        .child(group),
                )
                // Label
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.0))
                        .text_color(rgb(TEXT))
                        .child(label),
                )
                // Active mark: ✓ when this filter is applied to the transcript.
                .child(
                    div()
                        .w(px(14.0))
                        .text_size(px(12.0))
                        .text_color(rgb(ACTIVE_MARK))
                        .child(if is_active { "✓" } else { "" }),
                )
                .into_any_element()
        });

        let empty_state = filtered.is_empty().then(|| {
            div()
                .id("vp-empty")
                .role(Role::ListItem)
                .px(px(12.0))
                .py(px(10.0))
                .text_size(px(13.0))
                .text_color(rgb(TEXT_DIM))
                .aria_label("No matching filters")
                .child("No matching filters")
        });

        // Card layout: query row → entry list → footer hint.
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
            .id("vp-group")
            .role(Role::Group)
            .aria_label("view-picker")
            // Query row
            .child(
                div()
                    .id("vp-query")
                    .role(Role::TextInput)
                    .aria_label("vp-query")
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .bg(rgb(QUERY_BG))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(TEXT_DIM))
                            .child("⌕"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(13.0))
                            .text_color(if query_dim { rgb(TEXT_DIM) } else { rgb(TEXT) })
                            .child(query_text),
                    ),
            )
            // Entry list
            .child(
                div()
                    .id("vp-results")
                    .role(Role::List)
                    .aria_label("vp-results")
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .children(rows)
                    .children(empty_state),
            )
            // Footer hint
            .child(
                div()
                    .id("vp-footer")
                    .px(px(12.0))
                    .py(px(5.0))
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .text_size(px(11.0))
                    .text_color(rgb(TEXT_DIM))
                    .aria_label("navigation hint: up down navigate, Enter select, Esc close")
                    .child("↑↓ navigate · Enter select · Esc close"),
            );

        // Overlay: floats on top of the right column, centered horizontally.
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

/// Compute the view window start and the visible slice.
fn visible_window(filtered: &[ViewFilter], selected: usize, max: usize) -> (usize, &[ViewFilter]) {
    if filtered.is_empty() {
        return (0, &[]);
    }
    let len = filtered.len();
    let clamped = selected.min(len - 1);
    let start = if clamped < max {
        0
    } else {
        (clamped + 1).saturating_sub(max)
    };
    let end = (start + max).min(len);
    (start, &filtered[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_window_empty() {
        let (start, slice) = visible_window(&[], 0, 12);
        assert_eq!(start, 0);
        assert!(slice.is_empty());
    }

    #[test]
    fn visible_window_small_list() {
        let items = [ViewFilter::All, ViewFilter::Chat, ViewFilter::UserOnly];
        let (start, slice) = visible_window(&items, 1, 12);
        assert_eq!(start, 0);
        assert_eq!(slice.len(), 3);
    }

    #[test]
    fn visible_window_scrolls_down() {
        let items: Vec<ViewFilter> = ViewFilter::ALL.to_vec();
        // All 15 items; max 12; select item 14 (last).
        let (start, slice) = visible_window(&items, 14, 12);
        assert_eq!(slice.len(), 12);
        assert!(start > 0, "should scroll: start={start}");
    }
}
