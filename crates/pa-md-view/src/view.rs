//! gpui view over the model. Every block carries an a11y role; links are
//! keyboard-focusable and activate on Enter.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    div, point, px, rgb, AnyElement, ClickEvent, Context, EventEmitter, FocusHandle, Focusable,
    FontWeight, IntoElement, KeyDownEvent, Render, Role, ScrollHandle, SharedString, Window,
};

use crate::model::{self, Block, Doc, Inline};

/// Called with the href of an activated link.
pub type LinkHandler = Arc<dyn Fn(&str) + Send + Sync>;

/// Emitted when the user activates a link (Enter or click).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdEvent {
    Link(String),
}

const BG: u32 = 0x10_10_14;
const TEXT: u32 = 0xe0_e0_e8;
const MUTED: u32 = 0x90_90_a0;
const LINK: u32 = 0x6c_b6_ff;
const CODE_BG: u32 = 0x1c_1c_24;
const RULE: u32 = 0x38_38_44;
const FOCUS_RING: u32 = 0xff_c8_57;
const SCROLL_STEP: f32 = 40.0;
const PAGE_STEP: f32 = 400.0;

/// Scrollable markdown document with keyboard link focus.
pub struct MdView {
    id: SharedString,
    source: SharedString,
    doc: Doc,
    links: Vec<String>,
    /// Index into `links` of the focused link.
    focused_link: Option<usize>,
    on_link: Option<LinkHandler>,
    focus_handle: Option<FocusHandle>,
    scroll: ScrollHandle,
}

/// Style flags carried down while flattening inlines.
#[derive(Clone, Copy, Default)]
struct Marks {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
}

impl MdView {
    /// View over markdown `source`; `id` must be unique among live views.
    #[must_use]
    pub fn new(id: impl Into<SharedString>, source: impl Into<SharedString>) -> Self {
        let source = source.into();
        let doc = model::parse(&source);
        let links = doc.links().into_iter().map(str::to_owned).collect();
        Self {
            id: id.into(),
            source,
            doc,
            links,
            focused_link: None,
            on_link: None,
            focus_handle: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// View over the markdown file at `path`, with the path as id.
    ///
    /// # Errors
    /// Fails when the file cannot be read as UTF-8 text.
    pub fn from_file(path: &std::path::Path) -> std::io::Result<Self> {
        let source = std::fs::read_to_string(path)?;
        Ok(Self::new(path.display().to_string(), source))
    }

    /// Route link activation to `handler` as well as emitting [`MdEvent::Link`].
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

    /// Href of the link that has keyboard focus.
    #[must_use]
    pub fn focused_href(&self) -> Option<&str> {
        self.focused_link
            .and_then(|ix| self.links.get(ix))
            .map(String::as_str)
    }

    fn activate(&mut self, href: String, cx: &mut Context<Self>) {
        if let Some(handler) = &self.on_link {
            handler(&href);
        }
        cx.emit(MdEvent::Link(href));
    }

    fn move_focus(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let count = self.links.len();
        if count == 0 {
            return;
        }
        self.focused_link = Some(match (self.focused_link, backwards) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(ix), false) => (ix + 1) % count,
            (Some(ix), true) => (ix + count - 1) % count,
        });
        cx.notify();
    }

    fn scroll_by(&self, delta: f32) {
        let offset = self.scroll.offset();
        let max = self.scroll.max_offset().y;
        let y = (offset.y - px(delta)).clamp(-max, px(0.0));
        self.scroll.set_offset(point(offset.x, y));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let handled = match keystroke.key.as_str() {
            "down" => {
                self.scroll_by(SCROLL_STEP);
                true
            }
            "up" => {
                self.scroll_by(-SCROLL_STEP);
                true
            }
            "pagedown" => {
                self.scroll_by(PAGE_STEP);
                true
            }
            "pageup" => {
                self.scroll_by(-PAGE_STEP);
                true
            }
            "home" => {
                self.scroll_by(-1.0e9);
                true
            }
            "end" => {
                self.scroll_by(1.0e9);
                true
            }
            "tab" => {
                self.move_focus(keystroke.modifiers.shift, cx);
                true
            }
            "enter" => {
                if let Some(href) = self.focused_href().map(str::to_owned) {
                    self.activate(href, cx);
                }
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn render_blocks(
        &self,
        blocks: &[Block],
        next_link: &mut usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        blocks
            .iter()
            .enumerate()
            .map(|(ix, block)| self.render_block(ix, block, next_link, cx))
            .collect()
    }

    fn render_block(
        &self,
        ix: usize,
        block: &Block,
        next_link: &mut usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = format!("{}-b{}-{}", self.id, next_link, ix);
        match block {
            Block::Heading { level, inlines, .. } => {
                let size = match level {
                    1 => 26.0,
                    2 => 22.0,
                    3 => 18.0,
                    4 => 16.0,
                    _ => 14.0,
                };
                div()
                    .id(SharedString::from(base))
                    .role(Role::Heading)
                    .aria_level(usize::from(*level))
                    .aria_label(model::plain_inlines(inlines))
                    .mt(px(10.0))
                    .text_size(px(size))
                    .font_weight(FontWeight::BOLD)
                    .child(self.render_inlines(inlines, Marks::default(), next_link, cx))
                    .into_any_element()
            }
            Block::Paragraph { inlines, .. } => div()
                .id(SharedString::from(base))
                .role(Role::Paragraph)
                .aria_label(model::plain_inlines(inlines))
                .child(self.render_inlines(inlines, Marks::default(), next_link, cx))
                .into_any_element(),
            Block::List {
                ordered,
                start,
                items,
                ..
            } => {
                let rows: Vec<AnyElement> = items
                    .iter()
                    .enumerate()
                    .map(|(item_ix, item)| {
                        let marker = match (item.task, *ordered) {
                            (Some(true), _) => "☑".to_owned(),
                            (Some(false), _) => "☐".to_owned(),
                            (None, true) => format!("{}.", start + item_ix as u64),
                            (None, false) => "•".to_owned(),
                        };
                        let children = self.render_blocks(&item.blocks, next_link, cx);
                        div()
                            .id(SharedString::from(format!("{base}-i{item_ix}")))
                            .role(Role::ListItem)
                            .aria_label(model::plain_blocks(&item.blocks))
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w(px(22.0))
                                    .flex_shrink_0()
                                    .text_color(rgb(MUTED))
                                    .child(marker),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .children(children),
                            )
                            .into_any_element()
                    })
                    .collect();
                div()
                    .id(SharedString::from(base))
                    .role(Role::List)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows)
                    .into_any_element()
            }
            Block::Quote { blocks, .. } => {
                let children = self.render_blocks(blocks, next_link, cx);
                div()
                    .id(SharedString::from(base))
                    .role(Role::Blockquote)
                    .pl(px(12.0))
                    .border_l_2()
                    .border_color(rgb(RULE))
                    .text_color(rgb(MUTED))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(children)
                    .into_any_element()
            }
            Block::Code { text, .. } => {
                let lines: Vec<AnyElement> = text
                    .trim_end_matches('\n')
                    .split('\n')
                    .map(|line| {
                        div()
                            .min_h(px(16.0))
                            .child(line.to_owned())
                            .into_any_element()
                    })
                    .collect();
                div()
                    .id(SharedString::from(base))
                    .role(Role::Code)
                    .aria_label(text.trim_end().to_owned())
                    .p(px(8.0))
                    .rounded_md()
                    .bg(rgb(CODE_BG))
                    .font_family("monospace")
                    .text_size(px(12.0))
                    .flex()
                    .flex_col()
                    .children(lines)
                    .into_any_element()
            }
            Block::Rule { .. } => div()
                .h(px(1.0))
                .my(px(6.0))
                .bg(rgb(RULE))
                .into_any_element(),
        }
    }

    /// Inlines as a wrapping row of word-sized pieces; a link is one focusable group.
    fn render_inlines(
        &self,
        inlines: &[Inline],
        marks: Marks,
        next_link: &mut usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut pieces: Vec<AnyElement> = Vec::new();
        self.push_inlines(inlines, marks, next_link, cx, &mut pieces);
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .children(pieces)
            .into_any_element()
    }

    fn push_inlines(
        &self,
        inlines: &[Inline],
        marks: Marks,
        next_link: &mut usize,
        cx: &mut Context<Self>,
        out: &mut Vec<AnyElement>,
    ) {
        for inline in inlines {
            match inline {
                Inline::Text(text) => push_words(text, marks, out),
                Inline::Code(text) => push_words(
                    text,
                    Marks {
                        code: true,
                        ..marks
                    },
                    out,
                ),
                Inline::Emph(children) => {
                    self.push_inlines(
                        children,
                        Marks {
                            italic: true,
                            ..marks
                        },
                        next_link,
                        cx,
                        out,
                    );
                }
                Inline::Strong(children) => {
                    self.push_inlines(
                        children,
                        Marks {
                            bold: true,
                            ..marks
                        },
                        next_link,
                        cx,
                        out,
                    );
                }
                Inline::Strike(children) => {
                    self.push_inlines(
                        children,
                        Marks {
                            strike: true,
                            ..marks
                        },
                        next_link,
                        cx,
                        out,
                    );
                }
                Inline::SoftBreak => out.push(div().child(" ").into_any_element()),
                Inline::HardBreak => out.push(div().w_full().h(px(0.0)).into_any_element()),
                Inline::Link { href, children } => {
                    let link_ix = *next_link;
                    *next_link += 1;
                    let focused = self.focused_link == Some(link_ix);
                    let mut words = Vec::new();
                    self.push_inlines(children, marks, next_link, cx, &mut words);
                    let target = href.clone();
                    out.push(
                        div()
                            .id(SharedString::from(format!("{}-link{link_ix}", self.id)))
                            .role(Role::Link)
                            .aria_label(model::plain_inlines(children))
                            .aria_value(href.clone())
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .text_color(rgb(LINK))
                            .underline()
                            .cursor_pointer()
                            .when(focused, |el| el.border_1().border_color(rgb(FOCUS_RING)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.focused_link = Some(link_ix);
                                this.activate(target.clone(), cx);
                            }))
                            .children(words)
                            .into_any_element(),
                    );
                }
            }
        }
    }
}

/// Split `text` into words, each keeping its trailing space, so a row wraps between words.
fn push_words(text: &str, marks: Marks, out: &mut Vec<AnyElement>) {
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(char::is_whitespace).map_or(rest.len(), |ws| {
            ws + rest[ws..]
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len() - ws)
        });
        let (word, tail) = rest.split_at(end);
        rest = tail;
        let mut piece = div().child(word.replace(['\n', '\t'], " "));
        if marks.bold {
            piece = piece.font_weight(FontWeight::BOLD);
        }
        if marks.italic {
            piece = piece.italic();
        }
        if marks.strike {
            piece = piece.line_through();
        }
        if marks.code {
            piece = piece.font_family("monospace").bg(rgb(CODE_BG));
        }
        out.push(piece.into_any_element());
    }
}

impl EventEmitter<MdEvent> for MdView {}

impl Focusable for MdView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle
            .clone()
            .expect("focus handle exists after the first render")
    }
}

impl Render for MdView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self
            .focus_handle
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let doc = std::mem::take(&mut self.doc);
        let mut next_link = 0;
        let blocks = self.render_blocks(&doc.blocks, &mut next_link, cx);
        self.doc = doc;
        let _ = window;
        div()
            .id(self.id.clone())
            .key_context("MdView")
            .track_focus(&focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(14.0))
            .child(
                div()
                    .id(SharedString::from(format!("{}-scroll", self.id)))
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(blocks),
            )
    }
}
