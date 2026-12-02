//! The numbers the layout inference turns on.
//!
//! Fractions of the type size unless stated otherwise, so that they hold for an 8 pt
//! footnote and a 14 pt heading alike.

/// Two runs are on the same line while their baselines are within this much of each
/// other. Generous on purpose: it has to keep a superscript marker with the line it
/// belongs to, and even single spacing rarely leaves less than 1.15 between baselines.
pub(crate) const SAME_LINE: f64 = 0.55;
/// A run smaller than this fraction of its line, and raised, is a superscript.
pub(crate) const SUPERSCRIPT_SIZE: f64 = 0.85;
/// …raised by at least this much.
pub(crate) const SUPERSCRIPT_RISE: f64 = 0.12;
/// A horizontal gap wider than this between two runs is a word space.
pub(crate) const WORD_GAP: f64 = 0.18;
/// Text sitting at most this far above a thin rule is underlined by it.
pub(crate) const UNDERLINE_BELOW: f64 = 0.32;
/// An underline may sit fractionally above the baseline, but not far.
pub(crate) const UNDERLINE_ABOVE: f64 = 0.06;
/// A rectangle thinner than this many points, and longer than it is thick, is a rule.
pub(crate) const RULE_THICKNESS: f64 = 2.5;
/// Type at most this fraction of the body size is a footnote.
pub(crate) const FOOTNOTE_SIZE: f64 = 0.94;
/// Footnotes live below this fraction of the page height.
pub(crate) const FOOTNOTE_REGION: f64 = 0.45;
/// The smallest gap that can end a paragraph, whatever the next word measures.
pub(crate) const RAGGED_END: f64 = 0.6;
/// A line starting this far right of its paragraph's left edge begins a new one.
pub(crate) const INDENT: f64 = 0.015;
/// A vertical gap this much larger than the page's usual leading breaks a paragraph.
/// Baselines inside a paragraph are exactly evenly spaced, so this can be tight.
pub(crate) const PARAGRAPH_GAP: f64 = 1.25;
/// Furniture lives within this fraction of the page height of the top or bottom edge.
/// Without the band, `(2010).` — a citation's year, alone on the last line of a
/// footnote — reads as a page number.
pub(crate) const MARGIN_BAND: f64 = 0.12;
/// A gap this many times the type size, inside a line, could be a gutter between two
/// columns. Justified prose stretches its word spaces; it does not stretch them by this.
pub(crate) const GUTTER_GAP: f64 = 1.2;
/// Two lines' second columns begin in the same place when their left edges are within
/// this many points. Points rather than ems: this is an alignment, and a typesetter's
/// is exact — the slack is for the arithmetic, not for the design.
pub(crate) const COLUMN_ALIGN: f64 = 3.0;
/// Characters either side of a gap, before it is taken to divide columns rather than to
/// follow a tab stop. A court caption is `JANE ROE, )` on most of its lines and
/// `) Case No. #:##-cv-#####` on a few; neither side of either is a column of type.
pub(crate) const COLUMN_MIN_CHARS: usize = 12;
/// The share of a page's lines that must cross one gutter before the page is in columns.
pub(crate) const COLUMN_LINES: f64 = 0.6;
/// The share of pages that must be, before the document is. A brief has a caption page
/// and a signature block, and this is what keeps them from speaking for the whole file.
pub(crate) const COLUMN_PAGES: f64 = 0.34;
/// Fewer lines than this on a page and there is nothing to tell either way.
pub(crate) const COLUMN_MIN_LINES: usize = 6;
/// How deep form XObjects drawing form XObjects may go.
pub(crate) const MAX_FORM_DEPTH: u32 = 6;
/// Operators a single page may spend.
///
/// Depth alone does not bound the work: six levels of form XObject, each drawing the
/// next a hundred times, is a trillion operators out of a file a few kilobytes long. A
/// page of dense text spends tens of thousands, so this is generous by three orders of
/// magnitude and still turns that file into a page that comes back short rather than a
/// tab that never answers again.
pub(crate) const MAX_OPERATORS: u32 = 2_000_000;
/// Thin rectangles kept per page, for the underline test. A page with more than this is
/// a chart or a table, not underlined prose.
pub(crate) const MAX_RULES: usize = 4096;
