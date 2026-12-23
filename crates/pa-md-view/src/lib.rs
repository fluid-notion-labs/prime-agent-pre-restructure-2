//! Markdown model and parser.

pub mod model;

pub use model::{parse, Block, Doc, Inline, ListItem, Span};
