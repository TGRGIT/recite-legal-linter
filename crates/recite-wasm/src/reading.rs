//! What `recite-pdf` hands back, turned into a `recite` document.
//!
//! The reading's own type is `recite-reading`'s, shared with the module that produced
//! it. What is here is the interpretation: which blocks are footnotes, what the style
//! flags mean, and — the part that matters — that the offsets are checked rather than
//! trusted. That check is `Block::from_foreign_spans`, in the core, with the invariant
//! it protects.

use std::path::PathBuf;

use recite::source::{Block, BlockKind, Columns, Document, SourceFormat, Style};
use recite_reading::{Emphasis, ReadBlock, Reading};

/// Build a `recite` document from a reading, and the page each block came from.
pub(crate) fn into_document(reading: Reading, path: PathBuf) -> (Document, Vec<u32>) {
    let mut pages = Vec::with_capacity(reading.blocks.len());
    let mut blocks = Vec::with_capacity(reading.blocks.len());
    let mut paragraph = 0usize;

    for ReadBlock {
        note,
        page,
        text,
        spans,
    } in reading.blocks
    {
        pages.push(page);
        let kind = match note {
            Some(number) => BlockKind::Footnote { number },
            None => {
                paragraph += 1;
                BlockKind::Body { paragraph }
            }
        };
        let spans = spans.into_iter().map(|(start, end, flags)| {
            let e = Emphasis::from_flags(flags);
            (
                start,
                end,
                Style {
                    italic: e.italic,
                    bold: e.bold,
                    underline: e.underline,
                    small_caps: e.small_caps,
                    hidden: false,
                },
            )
        });
        blocks.push(Block::from_foreign_spans(blocks.len(), kind, text, spans));
    }

    let document = Document {
        path: Some(path),
        // recite has no `Pdf` variant and does not need one: no rule branches on the
        // format, only on whether the blocks carry style information. What the page
        // displays is the `format` in the report, which is set apart from this.
        format: SourceFormat::PlainText,
        blocks,
        line_starts: Vec::new(),
        source: None,
        warnings: reading.warnings,
        columns: Columns::default(),
    };
    (document, pages)
}
