//! Markdown viewer: a renderer-neutral model ([`model`]) and a gpui view
//! ([`view`], feature `view`) that exposes real a11y roles.

pub mod model;
#[cfg(feature = "view")]
pub mod view;

pub use model::{parse, Block, Doc, Inline, ListItem, Span};
#[cfg(feature = "view")]
pub use view::{LinkHandler, MdEvent, MdView};
