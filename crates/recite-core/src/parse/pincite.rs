//! Reading a pincite — `164`, `164-70`, `164 n.3`, `¶ 12` — into its parts.

use super::{PinPart, SpanJoiner};

// ---------------------------------------------------------------------------
// Pincites
// ---------------------------------------------------------------------------

/// Parse a pincite body such as `164`, `164-170`, `164, 168`, `164 n.3`.
pub fn parse_pincite_parts(raw: &str) -> Vec<PinPart> {
    let mut parts = Vec::new();
    // `422, ¶¶ 5-6, 10` is a page and then a list of paragraphs, not a second page.
    // Once a pilcrow appears, every number after it is a paragraph number, and none of
    // them may be compared against the page the opinion begins on.
    let mut paragraphs = false;
    // `158 nn.15, 19 & 23` is a list of scattered notes on one page, which ALWD 14.1(c)
    // ends with an ampersand before its last note. After an `nn.` that opens a list,
    // the numbers are notes up to and including the one after the ampersand; read as
    // pages, they drew `nonconsecutive-pages-conjunction` for the ampersand the rule
    // requires and `pincite-before-first-page` for note 19. An `nn.` that is already a
    // span, `51 nn.52–54, 52` (14.1(c)), is complete, and the 52 after it is a page.
    let mut notes = false;
    // Split on commas, and on the conjunctions Rule 12.4 forbids, so that each page is
    // examined and the conjunction itself can be reported.
    let normalised = raw.replace(" & ", ",& ").replace(" and ", ",and ");
    for chunk in normalised.split(',') {
        let c = chunk.trim();
        if c.is_empty() {
            continue;
        }
        if notes {
            let (number, last) = match c.strip_prefix('&') {
                Some(rest) => (rest.trim(), true),
                None => (c, false),
            };
            if number.chars().all(|ch| ch.is_ascii_digit()) && !number.is_empty() {
                parts.push(PinPart::Note(c.to_string()));
                notes = !last;
                continue;
            }
            notes = false;
        }
        let opens_note_list = |note: &str| {
            note.trim_start_matches('&')
                .trim()
                .strip_prefix("nn.")
                .is_some_and(|n| n.trim().chars().all(|ch| ch.is_ascii_digit()))
        };
        // `& n.12` is a footnote reference; `& 170` is a second page joined by a
        // conjunction Rule 12.4 forbids, and is handled below.
        if let Some(rest) = c.strip_prefix('&') {
            let r = rest.trim();
            if r.starts_with('n') {
                notes = opens_note_list(r);
                parts.push(PinPart::Note(r.to_string()));
                continue;
            }
        }
        if c.starts_with('n') && c.contains('.') {
            notes = opens_note_list(c);
            parts.push(PinPart::Note(c.to_string()));
            continue;
        }
        // A paragraph pinpoint in an opinion that numbers its paragraphs (Rule 19.5(c)).
        if c.starts_with('\u{b6}') {
            paragraphs = true;
        }
        if let Some(rest) = c.strip_prefix('\u{b6}') {
            let r = rest.trim_start_matches('\u{b6}').trim();
            if let Ok(n) = r.parse::<u32>() {
                parts.push(PinPart::Paragraph(n));
                continue;
            }
        }
        // `98 n.5` — a page followed by a footnote on it. Without splitting these the
        // page is never compared against the first page of the opinion.
        let digits = c.chars().take_while(|ch| ch.is_ascii_digit()).count();
        if digits > 0 && digits < c.len() {
            let (head, tail) = c.split_at(digits);
            let tail = tail.trim();
            if tail.starts_with('n') || tail.starts_with('&') {
                if let Ok(p) = head.parse::<u32>() {
                    notes = opens_note_list(tail);
                    parts.push(PinPart::Page(p));
                    parts.push(PinPart::Note(tail.to_string()));
                    continue;
                }
            }
        }
        // Rule 12.3 allows three joins for a span: `-`, `–` and ` to `. The em dash is
        // scanned too, but recorded as itself so the rule can reject it.
        let sep = c
            .char_indices()
            .find(|(_, ch)| matches!(ch, '-' | '\u{2013}' | '\u{2014}'))
            .or_else(|| c.find(" to ").map(|i| (i, ' ')));
        match sep {
            Some((i, ch)) => {
                let joiner = match ch {
                    '-' => SpanJoiner::Hyphen,
                    '\u{2013}' => SpanJoiner::EnDash,
                    '\u{2014}' => SpanJoiner::EmDash,
                    _ => SpanJoiner::To,
                };
                let from_s = c[..i].trim();
                let rest = &c[i + ch.len_utf8()..];
                let to_s = rest
                    .trim()
                    .strip_prefix("to ")
                    .unwrap_or(rest.trim())
                    .trim();
                // `164-170 n.5`: a note on the span's last page, read apart from it so that
                // the span is still a span (14.1(a)).
                let (to_s, note) = match to_s.split_once(char::is_whitespace) {
                    Some((page, note)) if note.trim_start().starts_with('n') => {
                        (page, Some(note.trim()))
                    }
                    _ => (to_s, None),
                };
                let before = parts.len();
                match (from_s.parse::<u32>(), to_s.parse::<u32>()) {
                    // `27-03` is one page, not pages 27 to 3: ALWD 12.3 allows for
                    // publications that put a hyphen inside a page or section number.
                    // No page number starts with a zero, so a
                    // concluding number that does, and is no shorter than the first — not
                    // the elided `100-05` — is the second half of a page's own.
                    _ if ch == '-' && to_s.starts_with('0') && to_s.len() >= from_s.len() => {
                        parts.push(PinPart::Other(c.to_string()));
                    }
                    (Ok(from), Ok(_)) if paragraphs => {
                        parts.push(PinPart::Paragraph(from));
                    }
                    (Ok(from), Ok(to)) => {
                        let elided = to_s.len() < from_s.len();
                        let expanded = if elided {
                            expand_elided(from, to_s)
                        } else {
                            to
                        };
                        parts.push(PinPart::Span {
                            from,
                            to_raw: to_s.to_string(),
                            to: expanded,
                            elided,
                            joiner,
                        });
                    }
                    _ => parts.push(PinPart::Other(c.to_string())),
                }
                if let Some(note) = note {
                    // Only after a span or a page; an unreadable chunk keeps it whole.
                    if !matches!(parts.get(before), Some(PinPart::Other(_)) | None) {
                        notes = opens_note_list(note);
                        parts.push(PinPart::Note(note.to_string()));
                    }
                }
            }
            None => {
                // Rule 12.4: non-consecutive pages are separated by a comma alone.
                let conj = ["& ", "and "]
                    .iter()
                    .find_map(|w| c.strip_prefix(*w).map(|rest| (w.trim(), rest.trim())));
                match conj {
                    Some((word, rest)) => match rest.parse::<u32>() {
                        Ok(page) => parts.push(PinPart::Conjunction {
                            page,
                            word: word.to_string(),
                        }),
                        Err(_) => parts.push(PinPart::Other(c.to_string())),
                    },
                    None => match c.parse::<u32>() {
                        Ok(p) if paragraphs => parts.push(PinPart::Paragraph(p)),
                        Ok(p) => parts.push(PinPart::Page(p)),
                        Err(_) => parts.push(PinPart::Other(c.to_string())),
                    },
                }
            }
        }
    }
    parts
}

/// Expand `164-70` to 170 by borrowing the leading digits of the first number.
fn expand_elided(from: u32, to_raw: &str) -> u32 {
    let from_s = from.to_string();
    if to_raw.len() >= from_s.len() {
        return to_raw.parse().unwrap_or(from);
    }
    let keep = from_s.len() - to_raw.len();
    let merged = format!("{}{}", &from_s[..keep], to_raw);
    merged.parse().unwrap_or(from)
}
