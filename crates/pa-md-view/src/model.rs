//! Renderer-neutral markdown model: what [`parse`] returns. No pixels, no gpui.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// A parsed document: top-level blocks in source order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Doc {
    pub blocks: Vec<Block>,
}

/// Byte range of a node in the markdown source.
pub type Span = Range<usize>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        inlines: Vec<Inline>,
        span: Span,
    },
    Paragraph {
        inlines: Vec<Inline>,
        span: Span,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
        span: Span,
    },
    Quote {
        blocks: Vec<Block>,
        span: Span,
    },
    Code {
        lang: Option<String>,
        text: String,
        span: Span,
    },
    Rule {
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// `Some(checked)` for a task list item.
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Code(String),
    Emph(Vec<Inline>),
    Strong(Vec<Inline>),
    Strike(Vec<Inline>),
    Link { href: String, children: Vec<Inline> },
    SoftBreak,
    HardBreak,
}

impl Doc {
    /// Every link href in document order.
    #[must_use]
    pub fn links(&self) -> Vec<&str> {
        let mut out = Vec::new();
        collect_block_links(&self.blocks, &mut out);
        out
    }
}

fn collect_block_links<'a>(blocks: &'a [Block], out: &mut Vec<&'a str>) {
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. } => {
                collect_inline_links(inlines, out);
            }
            Block::List { items, .. } => {
                for item in items {
                    collect_block_links(&item.blocks, out);
                }
            }
            Block::Quote { blocks, .. } => collect_block_links(blocks, out),
            Block::Code { .. } | Block::Rule { .. } => {}
        }
    }
}

fn collect_inline_links<'a>(inlines: &'a [Inline], out: &mut Vec<&'a str>) {
    for inline in inlines {
        match inline {
            Inline::Link { href, children } => {
                out.push(href);
                collect_inline_links(children, out);
            }
            Inline::Emph(children) | Inline::Strong(children) | Inline::Strike(children) => {
                collect_inline_links(children, out);
            }
            Inline::Text(_) | Inline::Code(_) | Inline::SoftBreak | Inline::HardBreak => {}
        }
    }
}

/// Plain text of inlines: what a reader hears, no markup.
#[must_use]
pub fn plain_inlines(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(text) | Inline::Code(text) => out.push_str(text),
            Inline::Emph(children)
            | Inline::Strong(children)
            | Inline::Strike(children)
            | Inline::Link { children, .. } => out.push_str(&plain_inlines(children)),
            Inline::SoftBreak | Inline::HardBreak => out.push(' '),
        }
    }
    out
}

/// Plain text of blocks, joined by spaces.
#[must_use]
pub fn plain_blocks(blocks: &[Block]) -> String {
    let parts: Vec<String> = blocks
        .iter()
        .map(|block| match block {
            Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. } => {
                plain_inlines(inlines)
            }
            Block::List { items, .. } => items
                .iter()
                .map(|item| plain_blocks(&item.blocks))
                .collect::<Vec<_>>()
                .join(" "),
            Block::Quote { blocks, .. } => plain_blocks(blocks),
            Block::Code { text, .. } => text.trim_end().to_owned(),
            Block::Rule { .. } => String::new(),
        })
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(" ")
}

/// A container being built while events stream in.
enum Frame {
    Blocks(Vec<Block>),
    Inlines(Vec<Inline>),
    Items(Vec<ListItem>),
    Code(String),
}

/// What a closed frame was opened for.
enum Open {
    Heading(u8),
    Paragraph,
    List { ordered: bool, start: u64 },
    Item,
    Quote,
    Code(Option<String>),
    Emph,
    Strong,
    Strike,
    Link(String),
}

struct Builder {
    stack: Vec<(Open, Frame, usize)>,
    root: Vec<Block>,
    /// Inlines of a tight list item, waiting to be wrapped in a paragraph.
    loose: Vec<Inline>,
    loose_start: usize,
    task: Option<bool>,
}

/// Parse markdown into the model. Tables and images are not modelled yet.
#[must_use]
pub fn parse(source: &str) -> Doc {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut builder = Builder {
        stack: Vec::new(),
        root: Vec::new(),
        loose: Vec::new(),
        loose_start: 0,
        task: None,
    };
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        builder.event(event, range);
    }
    builder.flush_loose(source.len());
    Doc {
        blocks: builder.root,
    }
}

impl Builder {
    fn push_block(&mut self, block: Block) {
        match self.stack.last_mut() {
            Some((_, Frame::Blocks(blocks), _)) => blocks.push(block),
            Some((_, Frame::Items(_) | Frame::Inlines(_) | Frame::Code(_), _)) => {}
            None => self.root.push(block),
        }
    }

    fn push_inline(&mut self, inline: Inline) {
        if let Some((_, Frame::Inlines(inlines), _)) = self.stack.last_mut() {
            inlines.push(inline);
        } else {
            self.loose.push(inline);
        }
    }

    fn flush_loose(&mut self, end: usize) {
        if self.loose.is_empty() {
            return;
        }
        let inlines = std::mem::take(&mut self.loose);
        let span = self.loose_start..end;
        self.push_block(Block::Paragraph { inlines, span });
    }

    fn open(&mut self, open: Open, frame: Frame, start: usize) {
        self.stack.push((open, frame, start));
    }

    fn event(&mut self, event: Event<'_>, range: Span) {
        match event {
            Event::Start(tag) => self.start(tag, range.start),
            Event::End(tag) => self.end(tag, range.end),
            Event::Text(text) => {
                if let Some((_, Frame::Code(code), _)) = self.stack.last_mut() {
                    code.push_str(&text);
                } else {
                    if self.loose.is_empty() {
                        self.loose_start = range.start;
                    }
                    self.push_inline(Inline::Text(text.into_string()));
                }
            }
            Event::Code(text) => {
                if self.loose.is_empty() {
                    self.loose_start = range.start;
                }
                self.push_inline(Inline::Code(text.into_string()));
            }
            Event::SoftBreak => self.push_inline(Inline::SoftBreak),
            Event::HardBreak => self.push_inline(Inline::HardBreak),
            Event::Rule => self.push_block(Block::Rule { span: range }),
            Event::TaskListMarker(checked) => self.task = Some(checked),
            Event::Html(_)
            | Event::InlineHtml(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::FootnoteReference(_) => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>, start: usize) {
        if matches!(
            tag,
            Tag::Heading { .. }
                | Tag::Paragraph
                | Tag::List(_)
                | Tag::BlockQuote(_)
                | Tag::CodeBlock(_)
        ) {
            self.flush_loose(start);
        }
        match tag {
            Tag::Heading { level, .. } => {
                self.open(
                    Open::Heading(heading_number(level)),
                    Frame::Inlines(Vec::new()),
                    start,
                );
            }
            Tag::Paragraph => self.open(Open::Paragraph, Frame::Inlines(Vec::new()), start),
            Tag::List(first) => self.open(
                Open::List {
                    ordered: first.is_some(),
                    start: first.unwrap_or(1),
                },
                Frame::Items(Vec::new()),
                start,
            ),
            Tag::Item => {
                self.task = None;
                self.open(Open::Item, Frame::Blocks(Vec::new()), start);
            }
            Tag::BlockQuote(_) => self.open(Open::Quote, Frame::Blocks(Vec::new()), start),
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().map(str::to_owned)
                    }
                    CodeBlockKind::Indented => None,
                };
                self.open(Open::Code(lang), Frame::Code(String::new()), start);
            }
            Tag::Emphasis => self.open(Open::Emph, Frame::Inlines(Vec::new()), start),
            Tag::Strong => self.open(Open::Strong, Frame::Inlines(Vec::new()), start),
            Tag::Strikethrough => self.open(Open::Strike, Frame::Inlines(Vec::new()), start),
            Tag::Link { dest_url, .. } => {
                self.open(
                    Open::Link(dest_url.into_string()),
                    Frame::Inlines(Vec::new()),
                    start,
                );
            }
            Tag::Image { .. }
            | Tag::HtmlBlock
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Table(_)
            | Tag::TableHead
            | Tag::TableRow
            | Tag::TableCell
            | Tag::MetadataBlock(_)
            | Tag::Superscript
            | Tag::Subscript => {}
        }
    }

    fn end(&mut self, tag: TagEnd, end: usize) {
        match tag {
            TagEnd::Heading(_)
            | TagEnd::Paragraph
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Link => {}
            TagEnd::Image
            | TagEnd::HtmlBlock
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::MetadataBlock(_)
            | TagEnd::Superscript
            | TagEnd::Subscript => return,
        }
        // Tight-item text sits loose inside the item or quote that is closing.
        self.flush_loose(end);
        let Some((open, frame, start)) = self.stack.pop() else {
            return;
        };
        let span = start..end;
        match (open, frame) {
            (Open::Heading(level), Frame::Inlines(inlines)) => {
                self.push_block(Block::Heading {
                    level,
                    inlines,
                    span,
                });
            }
            (Open::Paragraph, Frame::Inlines(inlines)) => {
                self.push_block(Block::Paragraph { inlines, span });
            }
            (Open::List { ordered, start }, Frame::Items(items)) => {
                self.push_block(Block::List {
                    ordered,
                    start,
                    items,
                    span,
                });
            }
            (Open::Item, Frame::Blocks(blocks)) => {
                let task = self.task.take();
                if let Some((_, Frame::Items(items), _)) = self.stack.last_mut() {
                    items.push(ListItem { task, blocks, span });
                }
            }
            (Open::Quote, Frame::Blocks(blocks)) => self.push_block(Block::Quote { blocks, span }),
            (Open::Code(lang), Frame::Code(text)) => {
                self.push_block(Block::Code { lang, text, span });
            }
            (Open::Emph, Frame::Inlines(children)) => self.push_inline(Inline::Emph(children)),
            (Open::Strong, Frame::Inlines(children)) => self.push_inline(Inline::Strong(children)),
            (Open::Strike, Frame::Inlines(children)) => self.push_inline(Inline::Strike(children)),
            (Open::Link(href), Frame::Inlines(children)) => {
                self.push_inline(Inline::Link { href, children });
            }
            (_, _) => {}
        }
    }
}

fn heading_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Inline {
        Inline::Text(s.to_owned())
    }

    #[test]
    fn heading_paragraph_and_inline_marks() {
        let doc = parse("## Title\n\nA *b* **c** `d` [e](http://x)\n");
        assert_eq!(
            doc,
            Doc {
                blocks: vec![
                    Block::Heading {
                        level: 2,
                        inlines: vec![text("Title")],
                        span: 0..9
                    },
                    Block::Paragraph {
                        inlines: vec![
                            text("A "),
                            Inline::Emph(vec![text("b")]),
                            text(" "),
                            Inline::Strong(vec![text("c")]),
                            text(" "),
                            Inline::Code("d".to_owned()),
                            text(" "),
                            Inline::Link {
                                href: "http://x".to_owned(),
                                children: vec![text("e")]
                            },
                        ],
                        span: 10..40,
                    },
                ]
            }
        );
    }

    #[test]
    fn tight_ordered_and_task_lists() {
        let doc = parse("1. one\n2. two\n\n- [x] done\n- [ ] todo\n");
        let Block::List {
            ordered,
            start,
            items,
            ..
        } = &doc.blocks[0]
        else {
            panic!("first block is a list: {doc:?}");
        };
        assert_eq!((*ordered, *start, items.len()), (true, 1, 2));
        assert_eq!(plain_blocks(&items[1].blocks), "two");
        let Block::List {
            items: tasks,
            ordered,
            ..
        } = &doc.blocks[1]
        else {
            panic!("second block is a list: {doc:?}");
        };
        assert!(!ordered);
        assert_eq!(
            tasks
                .iter()
                .map(|i| (i.task, plain_blocks(&i.blocks)))
                .collect::<Vec<_>>(),
            vec![
                (Some(true), "done".to_owned()),
                (Some(false), "todo".to_owned())
            ]
        );
    }

    #[test]
    fn code_quote_rule_and_nested_list() {
        let doc = parse("```rust\nfn main() {}\n```\n\n> quoted\n\n---\n\n- a\n  - b\n");
        assert_eq!(
            doc.blocks[..3],
            [
                Block::Code {
                    lang: Some("rust".to_owned()),
                    text: "fn main() {}\n".to_owned(),
                    span: 0..24
                },
                Block::Quote {
                    blocks: vec![Block::Paragraph {
                        inlines: vec![text("quoted")],
                        span: 28..35
                    }],
                    span: 26..35,
                },
                Block::Rule { span: 36..40 },
            ]
        );
        let Block::List { items, .. } = &doc.blocks[3] else {
            panic!("fourth block is a list: {doc:?}");
        };
        assert!(matches!(items[0].blocks[1], Block::List { .. }));
    }

    #[test]
    fn links_in_order() {
        let doc = parse("[a](1) and *[b](2)*\n\n- [c](3)\n");
        assert_eq!(doc.links(), vec!["1", "2", "3"]);
    }
}
