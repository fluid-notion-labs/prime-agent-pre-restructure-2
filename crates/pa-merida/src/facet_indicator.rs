//! Facet indicator strip: a segmented x-axis below the status bar. Each
//! facet (chat, session tree, synopsis) gets a portion of the width; the
//! active facet is highlighted. S0 ships static segments — the pulsing
//! activity dot is not animated yet.

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Entity, Render, Role, Window};

use crate::app_state::{AppMode, AppState};

const STRIP_BG: u32 = 0x10_10_14;
const SEGMENT_DIM: u32 = 0x26_26_2e;
const SEGMENT_ACTIVE: u32 = 0x4a_9a_df;

/// Height of the strip in pixels.
const STRIP_H: f32 = 6.0;

/// Segment label for a facet mode.
fn facet_label(mode: AppMode) -> &'static str {
    match mode {
        AppMode::Chat => "chat",
        AppMode::SessionTree => "session tree",
        AppMode::Synopsis => "synopsis",
        // Overlays never appear in the strip.
        AppMode::Tasklist | AppMode::ViewPicker | AppMode::ModelChooser => "",
    }
}

/// The segmented facet strip. Reads the active mode from [`AppState`].
pub struct FacetIndicator {
    state: Entity<AppState>,
}

impl FacetIndicator {
    /// New strip over the shared state entity.
    #[must_use]
    pub fn new(state: Entity<AppState>) -> Self {
        Self { state }
    }
}

impl Render for FacetIndicator {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.state.read(cx).mode();

        let mut strip = div()
            .id("facet-indicator")
            .role(Role::Group)
            .aria_label("facets")
            .flex()
            .w_full()
            .h(px(STRIP_H))
            .bg(rgb(STRIP_BG))
            .gap(px(2.0));

        for facet in AppMode::FACETS {
            let is_active = *facet == active;
            let label = facet_label(*facet);
            let seg_bg = if is_active {
                SEGMENT_ACTIVE
            } else {
                SEGMENT_DIM
            };
            let aria = if is_active {
                format!("facet: {label} (active)")
            } else {
                format!("facet: {label}")
            };
            strip = strip.child(
                div()
                    .id(format!("facet-seg-{label}"))
                    .role(Role::Label)
                    .aria_label(aria)
                    .flex_1()
                    .h(px(STRIP_H))
                    .bg(rgb(seg_bg)),
            );
        }

        strip
    }
}

/// Whether the strip should be shown for the current mode. It is shown for
/// facets (chat, session tree, synopsis) but not for transient overlays.
#[must_use]
pub fn strip_visible(mode: AppMode) -> bool {
    mode.is_facet()
}
