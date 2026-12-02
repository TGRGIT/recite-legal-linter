//! Bytes to UTF-16 code units, and back.
//!
//! Rust hands out byte offsets into a block's text; a JavaScript string is indexed in
//! UTF-16 code units, and legal prose is full of characters where the two disagree —
//! `§` is two bytes and one unit, an em dash or a curly quotation mark three bytes and
//! one. Passing byte offsets through would misplace every highlight after the first
//! section symbol in the document. Every span that leaves this crate goes through
//! [`utf16_offsets`]; every span that comes in goes through [`byte_range`].
//!
//! Every offset on the wire is a [`Utf16`], and [`utf16_offsets`] is the only thing that
//! makes one. A byte offset is a `usize`, which is not a `Utf16`, so a wire field that
//! was never converted is a compile error rather than a highlight in the wrong place.
//! The offsets coming *in* from the page are plain numbers, turned into bytes at once by
//! [`byte_range`]; a `Utf16` is never read from the page, only written to it.

use std::collections::BTreeMap;

use serde::Serialize;

/// An offset into the page's copy of a text, in UTF-16 code units: the coordinate
/// `String.prototype.slice` counts in.
///
/// The only way to have one is to measure a text with [`utf16_offsets`]:
///
/// ```
/// use recite_wasm::offsets;
///
/// // `§` is two bytes and one code unit, so byte 3 is code unit 2.
/// let at = offsets::utf16_offsets("§ 1983", vec![3]);
/// let one: offsets::Utf16 = at[&3];
/// assert_eq!(one.get(), 2);
/// ```
///
/// A number is not one. Each of these differs from the example above only in where the
/// offset comes from, so each fails for that reason and no other:
///
/// ```compile_fail
/// use recite_wasm::offsets;
///
/// let byte: usize = 3;
/// let one: offsets::Utf16 = byte;
/// assert_eq!(one.get(), 2);
/// ```
///
/// ```compile_fail
/// use recite_wasm::offsets;
///
/// let byte: usize = 3;
/// let one: offsets::Utf16 = offsets::Utf16::from(byte);
/// assert_eq!(one.get(), 2);
/// ```
///
/// ```compile_fail
/// use recite_wasm::offsets;
///
/// let byte: u32 = 3;
/// let one: offsets::Utf16 = byte.into();
/// assert_eq!(one.get(), 2);
/// ```
///
/// ```compile_fail
/// use recite_wasm::offsets;
///
/// let one: offsets::Utf16 = offsets::Utf16(2);
/// assert_eq!(one.get(), 2);
/// ```
///
/// And it is never read from the page: offsets that come in are plain numbers, turned
/// into bytes by [`byte_range`] at once.
///
/// ```compile_fail
/// use recite_wasm::offsets;
///
/// let one: offsets::Utf16 = serde_json::from_str("2").unwrap();
/// assert_eq!(one.get(), 2);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Utf16(u32);

impl Utf16 {
    /// The start of any text.
    pub const ZERO: Utf16 = Utf16(0);

    /// The offset as a number, for a caller that reads it: a test, say.
    #[must_use]
    pub fn get(self) -> u32 {
        self.0
    }

    /// This offset counted from `origin` rather than from the start of the text, or zero
    /// where it comes first: where a part of a citation sits inside the citation.
    #[must_use]
    pub fn from_origin(self, origin: Utf16) -> Utf16 {
        Utf16(self.0.saturating_sub(origin.0))
    }
}

/// The UTF-16 offset of each of `wanted`, a byte offset into `text`, in one pass.
///
/// Converting each offset independently would be quadratic, and a single enormous
/// paragraph carrying thousands of citations is exactly the shape recite's own
/// performance tests guard against. A byte inside a character answers for the end of
/// that character; a byte past the end of the text answers for the end of the text.
#[must_use]
pub fn utf16_offsets(text: &str, mut wanted: Vec<usize>) -> BTreeMap<usize, Utf16> {
    wanted.sort_unstable();
    wanted.dedup();
    let mut out = BTreeMap::new();
    let mut it = wanted.into_iter().peekable();
    let mut units: u32 = 0;
    for (byte, ch) in text.char_indices() {
        while let Some(w) = it.next_if(|&w| w <= byte) {
            out.insert(w, Utf16(units));
        }
        units += ch.len_utf16() as u32;
    }
    for w in it {
        out.insert(w, Utf16(units));
    }
    out
}

/// A UTF-16 range over `text`, as the page sent it, as the byte range it names: `None`
/// where either end falls inside a character or past the end, or the range is inverted.
#[must_use]
pub fn byte_range(text: &str, start16: usize, end16: usize) -> Option<(usize, usize)> {
    if start16 > end16 {
        return None;
    }
    let (mut start, mut end) = (None, None);
    let mut units = 0usize;
    for (byte, ch) in text.char_indices() {
        if units == start16 && start.is_none() {
            start = Some(byte);
        }
        if units == end16 && end.is_none() {
            end = Some(byte);
        }
        units += ch.len_utf16();
    }
    if units == start16 && start.is_none() {
        start = Some(text.len());
    }
    if units == end16 && end.is_none() {
        end = Some(text.len());
    }
    Some((start?, end?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_become_code_units() {
        // `§` is 2 bytes, `—` is 3, `𝔄` is 4 bytes and 2 code units.
        let text = "§ a — b 𝔄 c";
        let at = utf16_offsets(text, vec![0, 2, 3, 5, 8, 10, 15, text.len(), 999]);
        let units: Vec<u32> = at.values().map(|u| u.get()).collect();
        assert_eq!(units, [0, 1, 2, 4, 5, 7, 10, 12, 12]);
    }

    #[test]
    fn a_byte_inside_a_character_answers_for_its_end() {
        let at = utf16_offsets("§x", vec![1]);
        assert_eq!(at[&1].get(), 1);
    }

    #[test]
    fn from_origin_is_relative_and_never_negative() {
        let at = utf16_offsets("ab§cd", vec![2, 4]);
        assert_eq!(at[&4].from_origin(at[&2]).get(), 1);
        assert_eq!(at[&2].from_origin(at[&4]), Utf16::ZERO);
    }

    #[test]
    fn byte_range_inverts_utf16_offsets() {
        let text = "Roe, 410 U.S. 113 — § 1983";
        let bytes: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
        let at = utf16_offsets(text, bytes.clone());
        for &a in &bytes {
            for &b in bytes.iter().filter(|&&b| b >= a) {
                let (s, e) = (at[&a].get() as usize, at[&b].get() as usize);
                assert_eq!(byte_range(text, s, e), Some((a, b)), "{a}..{b}");
            }
        }
        assert_eq!(byte_range(text, 3, 2), None);
    }
}
