//! Fonts: what a font dictionary says about its codes, its advances and its face.

use std::collections::HashMap;

use lopdf::{Dictionary, Document as Pdf, Encoding, Object};

use recite_reading::Emphasis;

use crate::object;

pub(crate) struct FontInfo<'pdf> {
    /// `None` for a font dictionary that says nothing usable about its encoding, which
    /// is a broken file rather than an exotic one.
    encoding: Option<Encoding<'pdf>>,
    widths: Widths,
    pub(crate) style: Emphasis,
    /// Type0: codes are two bytes wide, and `Tw` does not apply to them.
    pub(crate) two_byte: bool,
}

enum Widths {
    /// `/Widths`, indexed from `/FirstChar`.
    Simple {
        first: u32,
        widths: Vec<f64>,
        missing: f64,
    },
    /// `/W`, by CID.
    Cid {
        widths: HashMap<u32, f64>,
        default: f64,
    },
    /// One of the standard 14, which may carry no `/Widths` at all. Half an em is close
    /// enough: nothing here needs the advance to be right to the point, only right
    /// enough to tell a word space from a kern.
    Unknown,
}

impl FontInfo<'_> {
    pub(crate) fn codes(&self, bytes: &[u8]) -> Vec<u32> {
        if self.two_byte {
            bytes
                .chunks(2)
                .map(|c| c.iter().fold(0u32, |a, &b| a * 256 + b as u32))
                .collect()
        } else {
            bytes.iter().map(|&b| b as u32).collect()
        }
    }

    /// Codes to characters.
    ///
    /// The fallback is Latin-1, which is `WinAnsiEncoding` over most of the printable
    /// range and so is usually close to right for a simple font whose dictionary is
    /// broken. There is no equivalent guess for a two-byte font — the codes are glyph
    /// indices into a subset nobody has the table for — so those go quiet instead of
    /// filling the report with noise.
    pub(crate) fn decode(&self, bytes: &[u8]) -> String {
        let decoded = self
            .encoding
            .as_ref()
            .and_then(|e| e.bytes_to_string(bytes).ok());
        match decoded {
            Some(text) => text,
            None if self.two_byte => String::new(),
            None => bytes
                .iter()
                .map(|&b| b as char)
                .filter(|c| !c.is_control())
                .collect(),
        }
    }

    pub(crate) fn width(&self, code: u32) -> f64 {
        match &self.widths {
            Widths::Simple {
                first,
                widths,
                missing,
            } => code
                .checked_sub(*first)
                .and_then(|i| widths.get(i as usize))
                .copied()
                .unwrap_or(*missing),
            Widths::Cid { widths, default } => widths.get(&code).copied().unwrap_or(*default),
            Widths::Unknown => 500.0,
        }
    }
}

pub(crate) fn font_info<'pdf>(pdf: &'pdf Pdf, dict: &'pdf Dictionary) -> FontInfo<'pdf> {
    let two_byte = dict
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|s| s == b"Type0");

    // A Type0 font keeps its descriptor and its widths one level down, on the CIDFont it
    // descends to; every other kind keeps them on the font dictionary itself.
    let descendant = dict
        .get_deref(b"DescendantFonts", pdf)
        .and_then(Object::as_array)
        .ok()
        .and_then(|a| a.first())
        .and_then(|o| match o {
            Object::Reference(id) => pdf.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        });
    let metrics = descendant.unwrap_or(dict);
    let descriptor = metrics
        .get_deref(b"FontDescriptor", pdf)
        .and_then(Object::as_dict)
        .ok();

    FontInfo {
        encoding: dict.get_font_encoding(pdf).ok(),
        widths: if two_byte {
            cid_widths(pdf, metrics)
        } else {
            simple_widths(pdf, dict, descriptor)
        },
        style: style_of(pdf, dict, descriptor),
        two_byte,
    }
}

fn simple_widths(pdf: &Pdf, dict: &Dictionary, descriptor: Option<&Dictionary>) -> Widths {
    let Ok(widths) = dict.get_deref(b"Widths", pdf).and_then(Object::as_array) else {
        return Widths::Unknown;
    };
    Widths::Simple {
        first: dict
            .get_deref(b"FirstChar", pdf)
            .and_then(Object::as_i64)
            .unwrap_or(0)
            .max(0) as u32,
        widths: widths.iter().map(object::num).collect(),
        missing: descriptor
            .and_then(|d| d.get_deref(b"MissingWidth", pdf).ok())
            .map(object::num)
            .unwrap_or(0.0),
    }
}

/// `/W`, whose entries are either `c [w …]` or `first last w`.
fn cid_widths(pdf: &Pdf, font: &Dictionary) -> Widths {
    let default = font
        .get_deref(b"DW", pdf)
        .map(object::num)
        .unwrap_or(1000.0);
    let mut widths = HashMap::new();
    if let Ok(list) = font.get_deref(b"W", pdf).and_then(Object::as_array) {
        let mut i = 0;
        while i < list.len() {
            let first = object::num(&list[i]).max(0.0) as u32;
            match list.get(i + 1) {
                Some(Object::Array(ws)) => {
                    for (n, w) in ws.iter().enumerate() {
                        widths.insert(first + n as u32, object::num(w));
                    }
                    i += 2;
                }
                Some(last) if i + 2 < list.len() => {
                    let (last, w) = (object::num(last).max(0.0) as u32, object::num(&list[i + 2]));
                    // A range is normally a handful of CIDs, but a corrupt one could
                    // claim the whole two-byte space, so it is bounded.
                    for code in first..=last.min(first.saturating_add(65_535)) {
                        widths.insert(code, w);
                    }
                    i += 3;
                }
                _ => break,
            }
        }
    }
    Widths::Cid { widths, default }
}

/// Italic and bold, from whichever of the three places answers first.
///
/// The descriptor's flags and italic angle are the documented answer; the `/BaseFont`
/// name is the one that is reliably there, because a subsetted font is still named for
/// the face it was cut from — `ABCDEF+TimesNewRomanPS-ItalicMT`.
fn style_of(pdf: &Pdf, dict: &Dictionary, descriptor: Option<&Dictionary>) -> Emphasis {
    let flags = descriptor
        .and_then(|d| d.get_deref(b"Flags", pdf).and_then(Object::as_i64).ok())
        .unwrap_or(0);
    let angle = descriptor
        .and_then(|d| d.get_deref(b"ItalicAngle", pdf).ok())
        .map(object::num);
    let weight = descriptor
        .and_then(|d| d.get_deref(b"FontWeight", pdf).ok())
        .map(object::num)
        .unwrap_or(0.0);
    let name = dict
        .get_deref(b"BaseFont", pdf)
        .and_then(Object::as_name)
        .map(|n| String::from_utf8_lossy(n).to_ascii_lowercase())
        .unwrap_or_default();

    Emphasis {
        italic: flags & (1 << 6) != 0
            || angle.is_some_and(|a| a != 0.0)
            || name.contains("italic")
            || name.contains("oblique"),
        bold: flags & (1 << 18) != 0 || weight >= 600.0 || name.contains("bold"),
        small_caps: flags & (1 << 17) != 0,
        // A PDF underlines by drawing a line under the text; see `underline`.
        underline: false,
    }
}
