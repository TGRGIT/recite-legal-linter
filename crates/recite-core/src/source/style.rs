//! Character formatting: what a run of text looks like, and whether a range of it
//! is emphasised.

use serde::Serialize;

/// Character formatting for a run of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Style {
    /// Set in italics.
    pub italic: bool,
    /// Set in bold. Not emphasis to the typeface rules, but what tells a bold label in
    /// front of a case name from the name itself: `**Citation** *Roe v. Wade*`.
    pub bold: bool,
    /// Underlined, which counts as emphasis: see [`Style::emphasised`].
    pub underline: bool,
    /// Set in small capitals.
    pub small_caps: bool,
    /// Hidden text (`w:vanish`), whether applied directly or through a style. Never
    /// printed, so never linted.
    pub hidden: bool,
}

impl Style {
    /// Italics or underlining. ALWD 8.3(a) lets underlining stand in for italics ("you may
    /// substitute underlining"), though it adds "Never use underlining in academic
    /// footnotes." recite does not enforce that sentence: underlining counts as emphasis in
    /// every document type, so an underlined academic footnote is not reported.
    #[must_use]
    pub fn emphasised(&self) -> bool {
        self.italic || self.underline
    }
}

/// A run of a block's text in one style.
///
/// A block's spans are sorted and do not overlap. Text that no span covers is text whose
/// style was never read, which is not the same as text in no style at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleSpan {
    /// Where the run starts, as a byte offset into the block's text.
    pub start: usize,
    /// Where it ends, exclusive, as a byte offset into the same text.
    pub end: usize,
    /// How the run is set.
    pub style: Style,
}

/// Result of asking whether a range is emphasised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// The whole range is italic or underlined.
    All,
    /// Part of the range is emphasised.
    Partial,
    /// None of it is.
    None,
    /// The input format carries no formatting, so the question is unanswerable.
    Unknown,
}
