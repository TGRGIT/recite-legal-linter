//! A whole input file, read into blocks.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::utf8;
use crate::diagnostic::Location;

/// The format a document was read from, and so which reader read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceFormat {
    /// A Word document, read by [`crate::source::docx::parse`]: formatting and notes, but
    /// no line or column.
    Docx,
    /// Markdown, read by [`crate::source::markdown::parse`]: emphasis markers as
    /// formatting, and every offset mapped back to the file.
    Markdown,
    /// Plain text, read by [`crate::source::plain::parse`]: no formatting, but every
    /// offset mapped back to the file. No rule branches on the format, only on what the
    /// blocks carry, so a document built from another module's reading, such as a PDF's,
    /// is labelled this too.
    PlainText,
}

impl SourceFormat {
    /// The format a file's extension names, in any case: `.docx` and `.docm` are
    /// [`SourceFormat::Docx`], `.md` and `.markdown` [`SourceFormat::Markdown`], and any
    /// other extension, or none, [`SourceFormat::PlainText`]. Only the name is read; the
    /// file is never opened.
    #[must_use]
    pub fn from_path(path: &Path) -> SourceFormat {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("docx") | Some("docm") => SourceFormat::Docx,
            Some("md") | Some("markdown") => SourceFormat::Markdown,
            _ => SourceFormat::PlainText,
        }
    }
}

/// A whole input, read into [`Block`]s, with what is needed to report a finding's line
/// and column and to rebuild the file around a correction.
#[derive(Debug, Clone)]
pub struct Document {
    /// The file it was read from, as the host named it; `None` for standard input, or text
    /// handed over without a name.
    pub path: Option<PathBuf>,
    /// The format it was read as.
    pub format: SourceFormat,
    /// Its blocks in reading order. In a `.docx` that is each body paragraph followed by
    /// the notes it refers to, then any notes nothing refers to, then the headers, footers
    /// and comments asked for. Each block's `index` is its place here.
    pub blocks: Vec<Block>,
    /// Line start offsets in the original file, for line/column reporting.
    pub line_starts: Vec<usize>,
    /// The original text, kept for text-like formats so that columns can be counted in
    /// characters rather than bytes. `None` for `.docx`, which has no line structure.
    pub source: Option<String>,
    /// Non-fatal problems noticed while reading the file (e.g. an unreadable footnote part).
    pub warnings: Vec<String>,
    /// What [`Document::line_col`] needs to count a column without reading the line again
    /// from its start, built from `source` the first time a column is asked for.
    /// [`Columns::default`] is all a reader has to give it.
    pub columns: Columns,
}

/// How far apart [`Columns`] keeps its running counts, in bytes: the most of a line that
/// one column costs to read.
const COLUMN_STRIDE: usize = 1024;

/// A running count over a document's source that makes a column cheap to find.
///
/// A column is a count of characters, and the source is UTF-8, so a column is the bytes
/// since the line began less the continuation bytes among them. Counting those from the
/// start of the line for every finding is quadratic in the length of the line, and a
/// line is as long as its author made it: text pasted out of a PDF, or exported from a
/// database, is often one line of a megabyte or more, and thirty thousand citations on
/// it took four seconds to locate where reading them took four tenths of one. So the
/// count is kept at every kilobyte, once, and a column reads at most that much of the
/// line.
#[derive(Debug, Clone, Default)]
pub struct Columns(OnceLock<Vec<usize>>);

impl Columns {
    /// How many UTF-8 continuation bytes `src` holds before `offset`, which must not be
    /// past its end.
    fn continuations_before(&self, src: &str, offset: usize) -> usize {
        let bytes = src.as_bytes();
        let marks = self.0.get_or_init(|| {
            let mut marks = Vec::with_capacity(bytes.len() / COLUMN_STRIDE + 1);
            let mut seen = 0usize;
            marks.push(seen);
            for chunk in bytes.chunks_exact(COLUMN_STRIDE) {
                seen += continuations(chunk);
                marks.push(seen);
            }
            marks
        });
        let mark = offset / COLUMN_STRIDE;
        marks[mark] + continuations(&bytes[mark * COLUMN_STRIDE..offset])
    }
}

/// How many of `bytes` are UTF-8 continuation bytes: the second and later bytes of a
/// character that takes more than one.
fn continuations(bytes: &[u8]) -> usize {
    bytes.iter().filter(|b| (**b & 0xc0) == 0x80).count()
}

impl Document {
    /// The path to print for this document: the one it was read from, or `<stdin>`.
    #[must_use]
    pub fn display_path(&self) -> String {
        self.path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<stdin>".to_string())
    }

    /// 1-based line and column for an original-file byte offset.
    ///
    /// The column counts characters, not bytes: a line containing a section symbol, an
    /// em dash or a curly quotation mark — all routine in legal writing — would otherwise
    /// report a column that no editor agrees with.
    #[must_use]
    pub fn line_col(&self, offset: usize) -> Option<(usize, usize)> {
        if self.line_starts.is_empty() {
            return None;
        }
        let idx = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        };
        let line_start = self.line_starts[idx];
        let column = match self.source.as_deref() {
            // The characters between two character boundaries are the bytes between
            // them that do not continue a character.
            Some(src) if offset <= src.len() && src.is_char_boundary(offset) => {
                let continued = self.columns.continuations_before(src, offset)
                    - self.columns.continuations_before(src, line_start);
                offset - line_start - continued + 1
            }
            _ => offset - line_start + 1,
        };
        Some((idx + 1, column))
    }

    /// The length of all its blocks' text together, in bytes: the size of what the rules
    /// read, which is not the size of the file.
    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.blocks.iter().map(|b| b.text.len()).sum()
    }

    /// The [`Location`] of a byte range in a block: clamped to the block, snapped to
    /// character boundaries, with the original line and column when the source has
    /// them. `None` when there is no such block.
    #[must_use]
    pub fn locate(&self, block: usize, range: Range<usize>) -> Option<Location> {
        let b = self.blocks.get(block)?;
        let start = utf8::floor_char_boundary(&b.text, range.start);
        let end = utf8::ceil_char_boundary(&b.text, range.end.max(start));
        let (line, column) = b
            .orig_offset(start)
            .and_then(|o| self.line_col(o))
            .map(|(l, c)| (Some(l), Some(c)))
            .unwrap_or((None, None));
        Some(Location {
            block,
            block_label: b.kind.label(),
            start,
            end,
            line,
            column,
        })
    }
}

/// The byte offset at which each line of `s` starts, beginning with 0: the
/// [`Document::line_starts`] of a text format. Only `\n` ends a line.
#[must_use]
pub fn line_starts(s: &str) -> Vec<usize> {
    let mut v = vec![0usize];
    for (i, b) in s.bytes().enumerate() {
        if b == b'\n' {
            v.push(i + 1);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_characters_not_bytes() {
        let text = "the fee is \u{a7} 12 \u{2014} see 400 F.2d 100";
        let doc = Document {
            path: None,
            format: SourceFormat::PlainText,
            blocks: vec![],
            line_starts: line_starts(text),
            source: Some(text.to_string()),
            warnings: vec![],
            columns: Columns::default(),
        };
        let byte = text.find("400").unwrap();
        let (line, col) = doc.line_col(byte).unwrap();
        assert_eq!(line, 1);
        assert_eq!(
            col,
            text.chars().take_while(|_| true).count() - "400 F.2d 100".chars().count() + 1
        );
        assert!(
            col < byte,
            "the column must be smaller than the byte offset here"
        );
    }

    #[test]
    fn line_col_maps_offsets() {
        let text = "one\ntwo\nthree";
        let doc = Document {
            path: None,
            format: SourceFormat::PlainText,
            blocks: vec![],
            line_starts: line_starts(text),
            source: Some(text.to_string()),
            warnings: vec![],
            columns: Columns::default(),
        };
        assert_eq!(doc.line_col(0), Some((1, 1)));
        assert_eq!(doc.line_col(4), Some((2, 1)));
        assert_eq!(doc.line_col(9), Some((3, 2)));
    }

    /// The column at every character boundary, counted the slow way: the characters since
    /// the line began.
    fn columns_the_slow_way(text: &str) -> Vec<(usize, (usize, usize))> {
        let starts = line_starts(text);
        text.char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .map(|i| {
                let line = starts.partition_point(|s| *s <= i) - 1;
                (i, (line + 1, text[starts[line]..i].chars().count() + 1))
            })
            .collect()
    }

    #[test]
    fn a_column_is_the_same_however_far_into_a_line_it_is() {
        // Longer than several strides, with characters of one, two, three and four bytes
        // falling across the stride boundaries, lines that start inside a stride, and an
        // empty line.
        let unit = "\u{a7} 12 \u{2014} see 400 F.2d 100; \u{1d4d0}x\u{e9}. ";
        let mut text = unit.repeat(3 * COLUMN_STRIDE / unit.len() + 7);
        text.push('\n');
        text.push('\n');
        text.push_str(&unit.repeat(COLUMN_STRIDE / unit.len() + 3));
        text.push_str("\nlast \u{a7} line");
        let doc = Document {
            path: None,
            format: SourceFormat::PlainText,
            blocks: vec![],
            line_starts: line_starts(&text),
            source: Some(text.clone()),
            warnings: vec![],
            columns: Columns::default(),
        };
        for (offset, expected) in columns_the_slow_way(&text) {
            assert_eq!(doc.line_col(offset), Some(expected), "at byte {offset}");
        }
    }

    #[test]
    fn an_offset_inside_a_character_or_past_the_end_still_answers() {
        let text = "a\u{a7}b";
        let doc = Document {
            path: None,
            format: SourceFormat::PlainText,
            blocks: vec![],
            line_starts: line_starts(text),
            source: Some(text.to_string()),
            warnings: vec![],
            columns: Columns::default(),
        };
        // Neither is a place a finding can start, and neither may panic: each falls back
        // to counting bytes, as it did before.
        assert_eq!(doc.line_col(2), Some((1, 3)));
        assert_eq!(doc.line_col(text.len() + 5), Some((1, text.len() + 6)));
    }
}
