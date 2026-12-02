//! A paragraph, footnote, endnote or table cell: the unit every rule reads.

use std::ops::Range;

use serde::Serialize;

use super::segment::Segment;
use super::style::{Emphasis, Style, StyleSpan};
use super::utf8;

/// Which part of a document a block is, and so how a finding in it is labelled (see
/// [`BlockKind::label`]).
///
/// Plain text and Markdown produce only body paragraphs, and a PDF only body paragraphs
/// and footnotes; the other kinds come from a `.docx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum BlockKind {
    /// A paragraph of the main text.
    Body {
        /// The paragraph's number in the body, from 1. A `.docx` counts every paragraph
        /// outside a table, empty ones included, so that the number is the one the writer
        /// counts in Word; the other readers count the paragraphs they produce.
        paragraph: usize,
    },
    /// A footnote.
    Footnote {
        /// The note's number as the reader sees it. A `.docx` numbers its notes in the
        /// order the text refers to them, not by the ids in the file, and labels one that
        /// nothing refers to by its id instead: `id 7`.
        number: String,
    },
    /// An endnote.
    Endnote {
        /// Numbered as a footnote is, in a sequence of its own.
        number: String,
    },
    /// A page header of a `.docx`, read when `[docx] include_headers` is on.
    Header,
    /// A page footer of a `.docx`, read when `[docx] include_footers` is on.
    Footer,
    /// A paragraph in a table cell of a `.docx`.
    TableCell {
        /// The cell's row, from 1, in the innermost table that holds it.
        row: usize,
        /// The cell's column, from 1, in its row.
        column: usize,
    },
    /// A comment in a `.docx`, read when `[docx] include_comments` is on.
    Comment {
        /// Who wrote it. The `.docx` reader does not take the author from the file, and
        /// gives every comment `unknown`.
        author: String,
    },
}

impl BlockKind {
    /// How a finding names the block: `paragraph 4`, `footnote 12`, `table cell r2c3`,
    /// `comment by unknown`. It is the location printed with every diagnostic, and what
    /// the table of authorities lists as the places an authority is cited.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            BlockKind::Body { paragraph } => format!("paragraph {paragraph}"),
            BlockKind::Footnote { number } => format!("footnote {number}"),
            BlockKind::Endnote { number } => format!("endnote {number}"),
            BlockKind::Header => "header".into(),
            BlockKind::Footer => "footer".into(),
            BlockKind::TableCell { row, column } => format!("table cell r{row}c{column}"),
            BlockKind::Comment { author } => format!("comment by {author}"),
        }
    }
}

/// One block of a document — a paragraph, a note, a table cell, a header or footer, or a
/// comment — with what its format says about how it is set and where it came from.
///
/// Its text is normalised by the reader that built it, and every offset into a block — a
/// [`StyleSpan`]'s, a [`Segment`]'s `clean_start`, a finding's — is a byte offset into
/// that text, not into the file. [`Block::orig_offset`] and [`Block::orig_end`] map one
/// back to the file, in the formats that keep a map.
#[derive(Debug, Clone)]
pub struct Block {
    /// The block's position among its document's blocks, from 0: the `block` a finding's
    /// location names.
    pub index: usize,
    /// Which part of the document it is.
    pub kind: BlockKind,
    /// The text every rule reads, as its reader normalised it: markup left out, the lines
    /// of a paragraph joined with spaces, and the wider spaces
    /// [`folds_to_space`](crate::source::folds_to_space) names made ordinary ones.
    pub text: String,
    /// Sorted, non-overlapping. Empty when the format carries no formatting.
    pub spans: Vec<StyleSpan>,
    /// Whether the format says how the text is set. Without it the typeface rules do not
    /// run: [`Block::emphasis`] answers [`Emphasis::Unknown`] and
    /// [`Block::styled_throughout`] answers `false`, so a plain-text block never draws a
    /// "not italicised" finding.
    pub has_style_info: bool,
    /// Empty when offsets into the original file are meaningless.
    pub segments: Vec<Segment>,
    /// The format marks this block as a block quotation: a Markdown `>` paragraph, or a
    /// `.docx` paragraph in a quotation style or indented on both sides. Plain text has
    /// no way to say so, and its blocks never are.
    pub quotation: bool,
}

impl Block {
    /// A block whose style spans came from somewhere else.
    ///
    /// The readers in this module build their own spans and maintain the invariants as
    /// they go. A block built from a *foreign* reading — the PDF module, which is a
    /// separate WebAssembly binary — has offsets that are a claim, not a guarantee, and a
    /// span running past the end of its text or stopping inside a character is a slice
    /// that panics somewhere else entirely, in a rule that did nothing wrong.
    ///
    /// So the check is here, once, with the type it protects, rather than reimplemented
    /// by each host that builds one. Bad spans are dropped rather than rejected: a
    /// mis-measured italic should cost a typeface finding, not the whole document.
    pub fn from_foreign_spans(
        index: usize,
        kind: BlockKind,
        text: String,
        spans: impl IntoIterator<Item = (usize, usize, Style)>,
    ) -> Block {
        let mut spans: Vec<StyleSpan> = spans
            .into_iter()
            .filter(|&(start, end, _)| {
                start < end
                    && end <= text.len()
                    && text.is_char_boundary(start)
                    && text.is_char_boundary(end)
            })
            .map(|(start, end, style)| StyleSpan { start, end, style })
            .collect();
        // `Block::emphasis` walks these and `orig_offset` binary-searches its segments;
        // both assume sorted input, and a reader that emits them out of order would
        // otherwise produce quietly wrong answers rather than a crash.
        spans.sort_by_key(|s| (s.start, s.end));
        // And non-overlapping, which sorting alone does not give. `emphasis` sums the
        // bytes each span covers, so two spans over the same text count it twice and a
        // citation a fifth italic reports as wholly so. A span that begins inside the one
        // before it is clipped to what remains, and dropped if nothing does: the earlier
        // span keeps the text both claimed.
        let mut kept: Vec<StyleSpan> = Vec::with_capacity(spans.len());
        for mut s in spans {
            if let Some(prev) = kept.last() {
                s.start = s.start.max(prev.end);
            }
            if s.start < s.end {
                kept.push(s);
            }
        }
        Block {
            index,
            kind,
            text,
            spans: kept,
            // The whole point of reading the fonts: four rules are about typeface, and
            // they only run where the typeface is known.
            has_style_info: true,
            // A byte offset into a foreign reading means nothing to anybody, so — as
            // with `.docx` — line and column reporting stays off.
            segments: Vec::new(),
            quotation: false,
        }
    }

    /// A block of `text` with no formatting and no map back to the file, not marked as a
    /// quotation. The text readers start from one and fill in what their format adds:
    /// plain text its segments, and Markdown its segments, its spans and whether it is a
    /// quotation.
    #[must_use]
    pub fn new(index: usize, kind: BlockKind, text: String) -> Block {
        Block {
            index,
            kind,
            text,
            spans: Vec::new(),
            has_style_info: false,
            segments: Vec::new(),
            quotation: false,
        }
    }

    /// Is `range` emphasised (italic or underlined)?
    #[must_use]
    pub fn emphasis(&self, range: Range<usize>) -> Emphasis {
        if !self.has_style_info {
            return Emphasis::Unknown;
        }
        if range.start >= range.end {
            return Emphasis::Unknown;
        }
        let mut covered_emph = 0usize;
        let mut covered_any = 0usize;
        for s in &self.spans {
            if s.end <= range.start || s.start >= range.end {
                continue;
            }
            let lo = s.start.max(range.start);
            let hi = s.end.min(range.end);
            let n = hi.saturating_sub(lo);
            covered_any += n;
            if s.style.emphasised() {
                covered_emph += n;
            }
        }
        if covered_any == 0 {
            return Emphasis::Unknown;
        }
        // Ignore trailing whitespace when deciding "all": a run boundary often falls
        // just before the space after a case name.
        let significant = range.len();
        if covered_emph == 0 {
            Emphasis::None
        } else if covered_emph * 100 >= significant * 90 {
            Emphasis::All
        } else {
            Emphasis::Partial
        }
    }

    /// Does `pred` hold for the style of every non-whitespace character in `range`?
    ///
    /// Strict where [`Self::emphasis`] is lenient. That answers "is this case name
    /// italicised?", where nine-tenths will do because a run boundary often falls beside a
    /// space; this answers "is this text set apart by its typeface?", where the answer is
    /// used to decide what the text *is*, and one character the other way is a no. So is a
    /// character no span covers: a style that was never read does not hold.
    ///
    /// Whitespace is skipped, because whether the space after a bold word is bold too is
    /// an accident of where the writer's cursor was. And a range with nothing else in it,
    /// or a block with no formatting at all, answers `false`: absence is never evidence.
    pub fn styled_throughout(&self, range: Range<usize>, pred: impl Fn(Style) -> bool) -> bool {
        if !self.has_style_info || range.start >= range.end || range.end > self.text.len() {
            return false;
        }
        // A slice that is not on a character boundary is counted as ink, so a bad offset
        // can only ever make the answer `false`.
        let inked = |lo: usize, hi: usize| {
            lo < hi
                && self
                    .text
                    .get(lo..hi)
                    .is_none_or(|t| t.contains(|c: char| !c.is_whitespace()))
        };
        // Binary search, not a walk from the front: the spans are sorted and
        // non-overlapping, so the first one ending after `range.start` is where coverage
        // begins and only the spans that reach into the range are looked at after it. A
        // scan from the start would cost every case name the length of its paragraph.
        let first = self.spans.partition_point(|s| s.end <= range.start);
        let mut pos = range.start;
        let mut seen = false;
        for s in &self.spans[first..] {
            if pos >= range.end {
                break;
            }
            // Text between the last span and this one is text no span covers.
            let lo = s.start.clamp(pos, range.end);
            if inked(pos, lo) {
                return false;
            }
            let hi = s.end.min(range.end);
            if inked(lo, hi) {
                if !pred(s.style) {
                    return false;
                }
                seen = true;
            }
            pos = hi;
        }
        // And so is whatever lies past the last span.
        if inked(pos, range.end) {
            return false;
        }
        seen
    }

    /// Byte offset in the original file corresponding to `clean_offset`, if known.
    #[must_use]
    pub fn orig_offset(&self, clean_offset: usize) -> Option<usize> {
        if self.segments.is_empty() {
            return None;
        }
        // Binary search, not a walk. Segments are built in order and every finding maps
        // its offset back through here, so a linear scan would be quadratic in the number
        // of lines a block holds — a whole paragraph, since a blank line inside a citation
        // joins two of them. On a 4 MB document of joined lines that is seconds, not
        // milliseconds.
        let i = match self
            .segments
            .binary_search_by_key(&clean_offset, |s| s.clean_start)
        {
            Ok(i) => i,
            // `Err(i)` is where it would be inserted, so the segment that may contain it
            // is the one before.
            Err(0) => return self.segments.first().map(|s| s.orig_start),
            Err(i) => i - 1,
        };
        let seg = &self.segments[i];
        if clean_offset < seg.clean_start + seg.len {
            // A folded space is one byte; its start is the start of what it replaced.
            if seg.is_fold() {
                return Some(seg.orig_start);
            }
            return Some(seg.orig_start + (clean_offset - seg.clean_start));
        }
        self.segments.last().map(|s| s.orig_start + s.orig_len)
    }

    /// Byte offset in the original file for an **exclusive** end at `clean_offset`.
    ///
    /// Not the same question as [`Self::orig_offset`], and the difference is a real bug where
    /// markers are stripped. In Markdown, `*Roe v. Wade*` becomes the block text
    /// `Roe v. Wade`, and the closing `*` is a gap between two segments. Asking
    /// `orig_offset` where clean offset 11 is gives the start of the next kept run —
    /// past the marker — so a range mapped that way covers `Roe v. Wade*` and splicing
    /// over it deletes the emphasis that four typeface rules exist to check.
    ///
    /// So this maps through the segment holding the *last character of the range*, and
    /// ends where that character ends.
    #[must_use]
    pub fn orig_end(&self, clean_offset: usize) -> Option<usize> {
        if self.segments.is_empty() {
            return None;
        }
        if clean_offset == 0 {
            return self.segments.first().map(|s| s.orig_start);
        }
        let probe = clean_offset - 1;
        let i = match self
            .segments
            .binary_search_by_key(&probe, |s| s.clean_start)
        {
            Ok(i) => i,
            Err(0) => return self.segments.first().map(|s| s.orig_start),
            Err(i) => i - 1,
        };
        let seg = &self.segments[i];
        if probe < seg.clean_start + seg.len && !seg.is_fold() {
            Some(seg.orig_start + (clean_offset - seg.clean_start))
        } else {
            // Past the end of the segment, or the end of a folded space: either way, where
            // the bytes of the file it covers end.
            Some(seg.orig_start + seg.orig_len)
        }
    }

    /// Text at `range`, clamped to char boundaries so a bad range can never panic.
    #[must_use]
    pub fn slice(&self, range: Range<usize>) -> &str {
        let start = utf8::floor_char_boundary(&self.text, range.start);
        let end = utf8::ceil_char_boundary(&self.text, range.end.max(start));
        &self.text[start..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emphasis_unknown_without_style_info() {
        let b = Block::new(0, BlockKind::Body { paragraph: 1 }, "Roe v. Wade".into());
        assert_eq!(b.emphasis(0..11), Emphasis::Unknown);
    }

    fn italic() -> Style {
        Style {
            italic: true,
            bold: false,
            underline: false,
            small_caps: false,
            hidden: false,
        }
    }

    /// A foreign reader's offsets are a claim. Out of range, inside a character, out of
    /// order, repeated and overlapping all arrive; what reaches a rule is sorted,
    /// in bounds and non-overlapping, as the field promises.
    #[test]
    fn foreign_spans_are_checked_rather_than_trusted() {
        // `§` is two bytes, so 1 is inside a character; "Roe v. Wade" is 3..14.
        let text = "§ Roe v. Wade".to_string();
        let b = Block::from_foreign_spans(
            0,
            BlockKind::Body { paragraph: 1 },
            text,
            vec![
                (5, 14, italic()),  // out of order: arrives first
                (1, 8, italic()),   // starts inside `§`
                (3, 8, italic()),   //
                (3, 8, italic()),   // repeated
                (14, 20, italic()), // past the end
                (9, 6, italic()),   // backwards
            ],
        );
        let ranges: Vec<(usize, usize)> = b.spans.iter().map(|s| (s.start, s.end)).collect();
        // The repeat vanishes; the overlap is clipped to the text it alone covers.
        assert_eq!(ranges, vec![(3, 8), (8, 14)]);
        assert!(b.has_style_info);
    }

    /// The reason overlap is checked: `emphasis` sums coverage, so a span repeated five
    /// times over a fifth of the text would otherwise report the whole of it italic.
    #[test]
    fn overlapping_foreign_spans_do_not_count_twice() {
        let b = Block::from_foreign_spans(
            0,
            BlockKind::Body { paragraph: 1 },
            "abcdefghij".to_string(),
            vec![(0, 2, italic()); 5],
        );
        assert_eq!(b.emphasis(0..10), Emphasis::Partial);
    }

    #[test]
    fn emphasis_all_partial_none() {
        let mut b = Block::new(
            0,
            BlockKind::Body { paragraph: 1 },
            "Roe v. Wade, 410".into(),
        );
        b.has_style_info = true;
        b.spans = vec![
            StyleSpan {
                start: 0,
                end: 11,
                style: Style {
                    italic: true,
                    ..Default::default()
                },
            },
            StyleSpan {
                start: 11,
                end: 16,
                style: Style::default(),
            },
        ];
        assert_eq!(b.emphasis(0..11), Emphasis::All);
        assert_eq!(b.emphasis(11..16), Emphasis::None);
        assert_eq!(b.emphasis(0..16), Emphasis::Partial);
    }

    /// The strict question the case-name label test asks: every character but whitespace,
    /// and nothing the spans do not cover.
    #[test]
    fn styled_throughout_is_strict_and_skips_whitespace() {
        let span = |start, end, style| StyleSpan { start, end, style };
        let bold = Style {
            bold: true,
            ..Default::default()
        };
        // "Citation" bold, " " plain, "Roe v. Wade" italic, ", 410" plain, and then
        // " U.S. 113" that no span covers.
        let mut b = Block::new(
            0,
            BlockKind::Body { paragraph: 1 },
            "Citation Roe v. Wade, 410 U.S. 113".into(),
        );
        b.has_style_info = true;
        b.spans = vec![
            span(0, 8, bold),
            span(8, 9, Style::default()),
            span(9, 20, italic()),
            span(20, 25, Style::default()),
        ];
        let is_bold = |s: Style| s.bold;
        assert!(b.styled_throughout(0..8, is_bold));
        // The plain space after the label counts neither way.
        assert!(b.styled_throughout(0..9, is_bold));
        // One character of the name is enough to say no.
        assert!(!b.styled_throughout(0..10, is_bold));
        assert!(b.styled_throughout(9..20, |s| s.italic && !s.bold));
        // A range that starts inside a span.
        assert!(b.styled_throughout(13..20, |s| s.italic));
        assert!(b.styled_throughout(20..25, |s| !s.bold));
        // Text no span covers is styled no way at all, not "not bold".
        assert!(!b.styled_throughout(20..34, |s| !s.bold));
        // Nothing to ask about: whitespace alone, an empty range, a range past the end.
        assert!(!b.styled_throughout(8..9, |_| true));
        assert!(!b.styled_throughout(5..5, |_| true));
        assert!(!b.styled_throughout(30..40, |_| true));

        // A hole between two spans is uncovered text too, unless it is whitespace.
        let mut holed = Block::new(0, BlockKind::Body { paragraph: 1 }, "ab cd ef".into());
        holed.has_style_info = true;
        holed.spans = vec![span(0, 2, italic()), span(6, 8, italic())];
        assert!(!holed.styled_throughout(0..8, |s| s.italic));
        holed.spans = vec![span(0, 5, italic()), span(6, 8, italic())];
        assert!(holed.styled_throughout(0..8, |s| s.italic));

        // And a block that carries no formatting answers no to everything.
        let plain = Block::new(0, BlockKind::Body { paragraph: 1 }, "Citation".into());
        assert!(!plain.styled_throughout(0..8, |_| true));
    }

    #[test]
    fn slice_never_panics_on_bad_ranges() {
        let b = Block::new(0, BlockKind::Body { paragraph: 1 }, "héllo wörld".into());
        assert_eq!(b.slice(0..1), "h");
        let _ = b.slice(1..2); // inside a multi-byte char
        let _ = b.slice(100..200);
        #[expect(
            clippy::reversed_empty_ranges,
            reason = "the test is that an inverted range does not panic"
        )]
        let _ = b.slice(5..1);
    }
}
