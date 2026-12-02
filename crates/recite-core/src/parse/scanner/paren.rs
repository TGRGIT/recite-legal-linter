//! Parenthetical scanning.

use std::ops::Range;

/// A balanced parenthetical, as [`read_paren`] finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Paren {
    /// The text between the parentheses.
    pub(crate) inner: Range<usize>,
    /// The index just past the closing parenthesis.
    pub(crate) after: usize,
}

/// Read a balanced parenthetical starting at `text[from]` (which must be `(`).
/// Returns the inner text range and the index just past the closing paren.
pub(crate) fn read_paren(text: &str, from: usize) -> Option<Paren> {
    let bytes = text.as_bytes();
    if from >= text.len() || bytes[from] != b'(' {
        return None;
    }
    let mut depth = 0usize;
    let mut i = from;
    while i < text.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(Paren {
                        inner: from + 1..i,
                        after: i + 1,
                    });
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}
