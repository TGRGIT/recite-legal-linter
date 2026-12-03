//! Document model.
//!
//! Every input format is reduced to an ordered list of [`Block`]s: paragraphs, footnotes,
//! endnotes, table cells. Each block carries normalised text plus, where the format
//! supplies it, character formatting. Typeface rules (case names in italics, italicised
//! signals) only run where formatting is actually known, so a `.txt` file never produces
//! a spurious "not italicised" finding.

mod block;
mod document;
pub mod docx;
pub mod markdown;
pub mod plain;
mod segment;
mod style;
mod utf8;

pub use block::{Block, BlockKind};
pub use document::{line_starts, Columns, Document, SourceFormat};
pub(crate) use segment::push_folded;
pub use segment::{folds_to_space, Segment};
pub use style::{Emphasis, Style, StyleSpan};
pub use utf8::{ceil_char_boundary, floor_char_boundary};
