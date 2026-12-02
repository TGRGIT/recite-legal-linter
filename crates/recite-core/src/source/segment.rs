//! How a block's normalised text maps back onto the file it was read from.

/// Maps a range of the block's normalised text back onto the original file.
///
/// Needed for Markdown, where emphasis markers are stripped, and for plain text, where a
/// block starts partway into the file. `.docx` has no meaningful byte offsets, so its
/// segments are empty and line/column reporting is suppressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// Where the segment starts in the block's text, as a byte offset into it.
    pub clean_start: usize,
    /// Where it starts in the original file, as a byte offset into the whole file rather
    /// than into the block.
    pub orig_start: usize,
    /// Bytes of the block's text.
    pub len: usize,
    /// Bytes of the file they came from: `len`, except for a space folded from a wider
    /// one (see [`folds_to_space`]), which is one byte of text standing for two or three
    /// of the file, and is a segment of its own so that nothing maps into the middle of
    /// the character it replaced.
    pub orig_len: usize,
}

impl Segment {
    /// A segment of `len` bytes copied unchanged: the text at `clean_start` is the same
    /// `len` bytes the file has at `orig_start`.
    #[must_use]
    pub fn new(clean_start: usize, orig_start: usize, len: usize) -> Segment {
        Segment {
            clean_start,
            orig_start,
            len,
            orig_len: len,
        }
    }

    /// One byte of text standing for a wider character of the file.
    #[must_use]
    pub fn is_fold(&self) -> bool {
        self.orig_len != self.len
    }
}

/// A space that is a space to the reader and not to a pattern written with `' '`.
///
/// Word puts a no-break space wherever a writer keeps `S. Ct.` or `9th Cir.` on one line,
/// text copied from a web page brings them along, and French typography sets a narrow one.
/// None of them changes the citation, and every rule that compares a reporter, a court or
/// a signal with its table form compared them as a different character: `S.\u{a0}Ct.` was
/// "spaced incorrectly", with a suggestion identical to the text on screen. So the readers
/// fold them to a space as they build each block, once, rather than each rule learning to.
#[must_use]
pub fn folds_to_space(c: char) -> bool {
    matches!(
        c,
        '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}'
    )
}

/// Append `src`, which starts at byte `orig` of the file, to `clean`, folding the spaces
/// [`folds_to_space`] names, and record how the appended text maps back.
pub(crate) fn push_folded(clean: &mut String, segments: &mut Vec<Segment>, src: &str, orig: usize) {
    // Nearly every line has none of them. Most are ASCII, which is checked a word at a
    // time; the rest have no A0, the last byte of U+00A0, and no E2, the byte that starts
    // the others, which are two `memchr` searches. A line of section symbols, C2 A7 each,
    // would otherwise stop at every one. (`str::contains('\u{a0}')` is a substring search,
    // not a byte one, and cost more than the rest of the line.)
    let bytes = src.as_bytes();
    if src.is_ascii() || !bytes.contains(&0xa0) && !bytes.contains(&0xe2) {
        if !src.is_empty() {
            segments.push(Segment::new(clean.len(), orig, src.len()));
            clean.push_str(src);
        }
        return;
    }
    let mut run = 0usize;
    // Every space folded starts with one of two bytes, U+00A0 with 0xC2 and the rest with
    // 0xE2, and both only ever start a character; so the bytes are searched, not the
    // characters decoded.
    let mut from = 0usize;
    while let Some(off) = bytes[from..].iter().position(|&b| b == 0xc2 || b == 0xe2) {
        let i = from + off;
        from = i + 1;
        // The bytes after the lead say whether it is one of them, without decoding it:
        // C2 A0, E2 80 80 to 8A, E2 80 AF and E2 81 9F. A `§` is C2 A7, and a paragraph
        // of them would otherwise decode every one.
        let folds = matches!(
            bytes[i..],
            [0xc2, 0xa0, ..] | [0xe2, 0x80, 0x80..=0x8a | 0xaf, ..] | [0xe2, 0x81, 0x9f, ..]
        );
        if !folds {
            continue;
        }
        let Some(c) = src[i..].chars().next() else {
            break;
        };
        debug_assert!(
            folds_to_space(c),
            "the byte patterns above should name exactly the spaces `folds_to_space` folds, \
             not {c:?}"
        );
        if i > run {
            segments.push(Segment::new(clean.len(), orig + run, i - run));
            clean.push_str(&src[run..i]);
        }
        segments.push(Segment {
            clean_start: clean.len(),
            orig_start: orig + i,
            len: 1,
            orig_len: c.len_utf8(),
        });
        clean.push(' ');
        run = i + c.len_utf8();
    }
    if src.len() > run {
        segments.push(Segment::new(clean.len(), orig + run, src.len() - run));
        clean.push_str(&src[run..]);
    }
}
