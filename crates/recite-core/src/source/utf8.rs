//! Byte offsets into UTF-8 text, snapped to character boundaries so that a slice
//! taken at them cannot panic.

/// The nearest character boundary of `s` at or before byte offset `i`, or `s.len()` when
/// `i` is past the end: an offset at which `s` can be sliced without panicking.
#[must_use]
pub fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    if i > s.len() {
        return s.len();
    }
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The nearest character boundary of `s` at or after byte offset `i`, or `s.len()` when
/// `i` is past the end. With [`floor_char_boundary`] for its start, it widens a range
/// that cuts into a character to take the whole of it.
#[must_use]
pub fn ceil_char_boundary(s: &str, mut i: usize) -> usize {
    if i > s.len() {
        return s.len();
    }
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}
