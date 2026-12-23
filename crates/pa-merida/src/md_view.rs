//! Markdown viewer: a thin wrapper over gpui-kit's `TextView::markdown`.
//!
//! Callers depend only on [`MdView`], so the engine can be swapped for our
//! own parser later without touching them. Needs `gpui_kit::init` and a
//! component `Theme` to be set before the first render.

use std::path::Path;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{div, px, rgb, Context, Render, SharedString, Window};
use gpui_kit::component::text::TextView;

/// Called with the href of a clicked link.
pub type LinkHandler = Arc<dyn Fn(&str) + Send + Sync>;

const BG: u32 = 0x10_10_14;

/// Scrollable, selectable markdown document.
pub struct MdView {
    id: SharedString,
    source: SharedString,
    on_link: Option<LinkHandler>,
}

impl MdView {
    /// View over markdown `source`; `id` must be unique among live views.
    #[must_use]
    pub fn new(id: impl Into<SharedString>, source: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            source: source.into(),
            on_link: None,
        }
    }

    /// View over the markdown file at `path`, with the path as id.
    ///
    /// # Errors
    /// Fails when the file cannot be read as UTF-8 text.
    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        let source = std::fs::read_to_string(path)?;
        Ok(Self::new(path.display().to_string(), source))
    }

    /// Route link clicks to `handler` instead of the default open.
    #[must_use]
    pub fn on_link(mut self, handler: LinkHandler) -> Self {
        self.on_link = Some(handler);
        self
    }

    /// The markdown source shown.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}

impl Render for MdView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = TextView::markdown(self.id.clone(), self.source.clone())
            .selectable(true)
            .scrollable(true);
        if let Some(handler) = self.on_link.clone() {
            view = view.on_link_click(move |href, _, _, _| handler(href));
        }
        div()
            .size_full()
            .bg(rgb(BG))
            .p(px(16.0))
            .child(view)
    }
}
