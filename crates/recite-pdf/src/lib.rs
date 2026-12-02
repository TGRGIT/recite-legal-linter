//! A PDF reader for recite, compiled for the browser.
//!
//! A `.docx` tells you what its paragraphs are. A PDF tells you where the ink goes: a
//! page is a program that positions glyphs, and the paragraph — the unit every one of
//! recite's rules is written against — has to be inferred back out of the coordinates.
//! So this crate does two jobs.
//!
//! The first is mechanical, and is where `lopdf` earns its place: cross-reference tables
//! and streams, object streams, stream filters, and the font encodings, which are the
//! part nobody should write twice. A code in a content stream is not a character; it is
//! an index into whatever the font says, which may be `WinAnsiEncoding`, a
//! `/Differences` array of glyph names, or — for the subsetted fonts Word and modern
//! LaTeX emit — nothing at all but a `/ToUnicode` CMap.
//!
//! The second is the inference, and it is why this crate is not short:
//!
//! * **Runs to lines.** Every show-text operation is placed through the text and
//!   graphics matrices, giving a baseline and an x-range. Runs sharing a baseline are a
//!   line, and the gaps between them become spaces — because a PDF need not contain any.
//!   Justified text is routinely set by moving the cursor between words.
//! * **Lines to paragraphs.** A line stops early when the first word of the next line
//!   would have fitted beside it — which is the only test that works on ragged-right
//!   text, where every line stops early by up to a word, and on a block quotation, whose
//!   right margin is its own. A line indented past its neighbours starts a paragraph,
//!   and so does an unusually large vertical gap. The same three questions are asked
//!   across a page break as within a page, because a sentence — and a citation —
//!   routinely runs on from the foot of one page to the head of the next.
//! * **Furniture.** Running headers, footers and page numbers are dropped: any first or
//!   last line of a page whose shape, with the digits masked, recurs across most of the
//!   document. That is what removes a court's filing stamp without knowing what one is.
//! * **Footnotes.** A group of smaller-typed lines at the foot of a page is a footnote
//!   block, split into notes on their markers and reported as notes rather than as
//!   prose. That matters twice over: most of the citations in a brief are in the notes,
//!   and a marker left in place glues a digit onto the sentence it follows.
//! * **Typeface.** Italics come from the font — the descriptor's flag or italic angle,
//!   or a `/BaseFont` name that says so. Underlining is not a font property at all but a
//!   thin filled rectangle, so those are collected too and text sitting just above one
//!   is marked underlined. Without that, a brief that underlines its case names, which
//!   ALWD expressly permits, would report a typeface error on every one of them.
//!
//! None of it is exact and it does not pretend to be. A scanned page has no text in it
//! at all; a two-column law-review layout is read straight across the gutter, so the
//! paragraphs it produces run the columns together. Both are reported rather than
//! passed off as a document with nothing wrong — see `is_columned`, which also says
//! what it cannot see.
//!
//! This is a crate of its own, loaded by the page only when a PDF actually arrives,
//! because `lopdf` and what it depends on weigh about half a megabyte compressed —
//! most of what the linter itself weighs. What crosses back is the document as blocks
//! of text with their formatting, which `recite-wasm` turns into a `recite` document.

use wasm_bindgen::prelude::wasm_bindgen;

mod blocks;
mod columns;
mod content;
mod font;
mod footnotes;
mod furniture;
mod geometry;
mod lines;
mod object;
mod parse;
mod thresholds;

pub use parse::{parse, read};

/// Runs on instantiation. Without it a panic surfaces in the console as
/// "unreachable executed" and nothing else.
#[wasm_bindgen(start)]
pub fn install_panic_hook() {
    console_error_panic_hook::set_once();
}
