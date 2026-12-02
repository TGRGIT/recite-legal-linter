//! Looking ahead from a position in a block's text, by character rather than by byte.

use crate::source;

/// A slice of `text` starting at `from` and at most `len` bytes long, clamped to character
/// boundaries. Regex match offsets are always on boundaries; offsets we compute by adding
/// a fixed window are not.
pub(crate) fn window(text: &str, from: usize, len: usize) -> &str {
    let start = source::floor_char_boundary(text, from.min(text.len()));
    let end = source::ceil_char_boundary(text, (start + len).min(text.len()));
    &text[start..end]
}

/// Advance past whitespace, by character: a non-breaking space is two bytes, and Word
/// inserts one whenever a writer keeps `100 (7th` together.
#[must_use]
pub fn skip_whitespace(text: &str, i: usize) -> usize {
    let i = source::ceil_char_boundary(text, i.min(text.len()));
    let rest = &text[i..];
    i + (rest.len() - rest.trim_start().len())
}
