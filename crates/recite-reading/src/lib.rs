//! What a document reader hands to the linter.
//!
//! recite reads the formats whose paragraphs are written down — `.docx`, Markdown, plain
//! text — and does it inside the core. A PDF's paragraphs are not written down: they have
//! to be inferred from where the ink is, which needs a PDF object layer, font encodings
//! and a layout heuristic. That lives in `recite-pdf`, a separate WebAssembly module,
//! because a visitor checking a `.docx` should not be made to download half a megabyte of
//! PDF reader first.
//!
//! So the two modules meet over JSON, and this crate is that JSON: written by the reader,
//! read by the linter, declared once. Both compile against it, so a change here that
//! either side has not caught up with is a compile error rather than a document read
//! wrongly in somebody's browser.

use serde::{Deserialize, Serialize};

/// A document read out of a format the linter cannot read itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    /// Non-fatal problems: a page that would not decode, or no text at all.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// The paragraphs and footnotes, in reading order: the linter numbers the paragraphs
    /// as they come.
    pub blocks: Vec<ReadBlock>,
}

/// One paragraph or footnote.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadBlock {
    /// The footnote's number, if this block is a footnote; absent if it is body text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The page it was read from — the only address a reader of a PDF actually has.
    pub page: u32,
    /// What the block says, as the linter will read it; `spans` index into it by byte.
    pub text: String,
    /// `(start, end, flags)` over `text`, in bytes. Triples rather than objects because a
    /// long brief has tens of thousands of these and every one of them crosses as text.
    ///
    /// The offsets are the reader's claim, not a guarantee: whoever builds a document
    /// from this must check them, because a span past the end of its text or stopping
    /// inside a character is a slice that panics somewhere else entirely.
    #[serde(default)]
    pub spans: Vec<(usize, usize, u8)>,
}

/// Character formatting, as a bitfield.
///
/// Four rules in recite are about typeface and only run where the typeface is known, so
/// reading the fonts is most of the reason to read a PDF at all. The encoding is here
/// rather than spelled out at both ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Emphasis {
    /// Italic or oblique, which the linter counts as emphasis.
    pub italic: bool,
    /// Bold, which no manual uses for any part of a citation.
    pub bold: bool,
    /// Underlined, which the linter counts as emphasis just as it does italics.
    pub underline: bool,
    /// Small capitals, which law reviews use for books and periodicals in footnotes.
    pub small_caps: bool,
}

impl Emphasis {
    /// Bit 0 of a span's flags, set for `italic`.
    pub const ITALIC: u8 = 1;
    /// Bit 1 of a span's flags, set for `bold`.
    pub const BOLD: u8 = 1 << 1;
    /// Bit 2 of a span's flags, set for `underline`.
    pub const UNDERLINE: u8 = 1 << 2;
    /// Bit 3 of a span's flags, set for `small_caps`.
    pub const SMALL_CAPS: u8 = 1 << 3;

    /// This formatting as the byte a span carries: one bit for each of the four, and the
    /// rest clear. [`Emphasis::from_flags`] reads it back unchanged.
    #[must_use]
    pub fn to_flags(self) -> u8 {
        let mut flags = 0;
        for (set, bit) in [
            (self.italic, Self::ITALIC),
            (self.bold, Self::BOLD),
            (self.underline, Self::UNDERLINE),
            (self.small_caps, Self::SMALL_CAPS),
        ] {
            if set {
                flags |= bit;
            }
        }
        flags
    }

    /// The formatting a span's flags describe. Bits other than the four are ignored.
    #[must_use]
    pub fn from_flags(flags: u8) -> Emphasis {
        Emphasis {
            italic: flags & Self::ITALIC != 0,
            bold: flags & Self::BOLD != 0,
            underline: flags & Self::UNDERLINE != 0,
            small_caps: flags & Self::SMALL_CAPS != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The property the two modules depend on and neither could state before.
    #[test]
    fn every_emphasis_survives_the_flags() {
        for bits in 0u8..16 {
            let e = Emphasis::from_flags(bits);
            assert_eq!(e.to_flags(), bits, "{e:?} did not round-trip");
        }
    }

    #[test]
    fn a_reading_survives_the_wire() {
        let before = Reading {
            warnings: vec!["page 3 would not decode".into()],
            blocks: vec![
                ReadBlock {
                    note: None,
                    page: 1,
                    text: "Roe v. Wade, 410 U.S. 113 (1973).".into(),
                    spans: vec![(0, 11, Emphasis::ITALIC)],
                },
                ReadBlock {
                    note: Some("4".into()),
                    page: 1,
                    text: "Ibid.".into(),
                    spans: vec![],
                },
            ],
        };
        let json = serde_json::to_string(&before).unwrap();
        // The names the two modules agree on, in the spelling they agree on.
        assert!(json.contains(r#""blocks""#), "{json}");
        assert!(json.contains(r#""warnings""#), "{json}");
        assert!(json.contains(r#""note":"4""#), "{json}");
        assert!(
            !json.contains(r#""note":null"#),
            "body text carries no note key"
        );

        let after: Reading = serde_json::from_str(&json).unwrap();
        assert_eq!(after.blocks.len(), 2);
        assert_eq!(after.blocks[0].spans, vec![(0, 11, 1)]);
        assert_eq!(after.blocks[1].note.as_deref(), Some("4"));
        assert_eq!(after.warnings, before.warnings);
    }

    /// A reader that sends no warnings and no spans still produces a document.
    #[test]
    fn the_optional_parts_are_optional() {
        let r: Reading =
            serde_json::from_str(r#"{"blocks":[{"page":1,"text":"x"}]}"#).expect("minimal reading");
        assert!(r.warnings.is_empty());
        assert!(r.blocks[0].spans.is_empty());
        assert!(r.blocks[0].note.is_none());
    }
}
