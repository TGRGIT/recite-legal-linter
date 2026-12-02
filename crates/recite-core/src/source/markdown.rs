//! Markdown reader.
//!
//! Emphasis markers are stripped from the text and recorded as style spans, so the
//! typeface rules (`case-name-not-italic`, `signal-not-italic`) work on Markdown drafts
//! the same way they work on `.docx`. Offsets map back to the original file, so the
//! reported column points at the citation and not at the stripped text.

use std::path::PathBuf;
use std::{cmp, mem};

use super::{Block, BlockKind, Columns, Document, Segment, SourceFormat, Style, StyleSpan};

/// One emphasis delimiter run found in the source.
#[derive(Debug, Clone, Copy)]
struct Delim {
    pos: usize,
    len: usize,
    ch: u8,
    can_open: bool,
    can_close: bool,
}

fn is_word(b: Option<u8>) -> bool {
    matches!(b, Some(c) if c.is_ascii_alphanumeric())
}

/// Strip emphasis markers from `src`, returning the clean text, the emphasised ranges in
/// clean coordinates, and the clean→original segment map. `markers` are further byte
/// ranges of `src` to leave out — the `>` of a block quotation — sorted and disjoint.
fn strip_emphasis(
    src: &str,
    markers: &[(usize, usize)],
) -> (String, Vec<(usize, usize, Style)>, Vec<Segment>) {
    let bytes = src.as_bytes();
    let mut delims: Vec<Delim> = Vec::new();
    // Byte positions to drop, and the emphasised regions in original coordinates.
    let mut drops: Vec<(usize, usize)> = markers.to_vec();
    let mut i = 0usize;
    let mut in_code = false;
    // CommonMark: "Any ASCII punctuation character may be backslash-escaped", and the
    // escaped character is literal. Pandoc and most exporters write a star page that way,
    // `at \*15`; keeping the backslash left `\*15` in the text, which no pinpoint reads,
    // and a correct citation was reported as having no date.
    let mut escapes: Vec<(usize, usize)> = Vec::new();
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\' {
            // A backslash escape, which Markdown renders as the character alone: a writer
            // who types `AT\&T` or `\*` to keep a renderer from reading markup means `AT&T`
            // and `*`, and a citation read with the backslash in it is not one recite
            // knows. CommonMark escapes ASCII punctuation only, and not inside code.
            if !in_code && bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) {
                escapes.push((i, i + 1));
            }
            i += 2;
            continue;
        }
        if c == b'`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code && (c == b'*' || c == b'_') {
            let start = i;
            while i < bytes.len() && bytes[i] == c {
                i += 1;
            }
            let len = i - start;
            let before = if start == 0 {
                None
            } else {
                Some(bytes[start - 1])
            };
            let after = bytes.get(i).copied();
            // CommonMark's right-flanking rule, punctuation included: a run between
            // punctuation and a letter, as in `(*Daubert*`, cannot close emphasis. Without
            // the punctuation clause the `*` of a star page earlier in the paragraph,
            // `at *4 (D. Mass. Mar. 3, 2014) (*Daubert* standard)`, was closed by it and
            // stripped.
            // The opening side keeps the looser test, which `Wade*,*` — an italicised comma
            // `case-name-comma-italic` reports — depends on.
            let space = |b: Option<u8>| b.is_none_or(|b| b.is_ascii_whitespace());
            let punct = |b: Option<u8>| b.is_some_and(|b| b.is_ascii_punctuation());
            let left_flank = !space(after);
            let right_flank = !space(before) && (!punct(before) || space(after) || punct(after));
            // Underscores inside a word (snake_case, file_name.txt) are not emphasis.
            let intraword = c == b'_' && is_word(before) && is_word(after);
            delims.push(Delim {
                pos: start,
                len,
                ch: c,
                can_open: left_flank && !intraword,
                can_close: right_flank && !intraword,
            });
            continue;
        }
        i += 1;
    }

    // Match closers to openers with a delimiter stack, one per delimiter character.
    // Scanning every earlier delimiter for each closer is quadratic, and one paragraph of
    // unmatched asterisks is enough to make it the dominant cost of a whole run.
    let mut pairs: Vec<(usize, usize, usize)> = Vec::new(); // (open_idx, close_idx, run_len)
    let mut open_star: Vec<usize> = Vec::new();
    let mut open_under: Vec<usize> = Vec::new();
    for i in 0..delims.len() {
        let d = delims[i];
        let stack = if d.ch == b'*' {
            &mut open_star
        } else {
            &mut open_under
        };
        if d.can_close {
            if let Some(open) = stack.pop() {
                let run = delims[open].len.min(d.len).min(3);
                if run > 0 {
                    pairs.push((open, i, run));
                    continue;
                }
            }
        }
        if d.can_open {
            stack.push(i);
        }
    }

    let mut regions: Vec<(usize, usize, Style)> = Vec::new();
    for (open, close, run) in pairs {
        let o = &delims[open];
        let c = &delims[close];
        let o_from = o.pos + o.len - run;
        let c_from = c.pos;
        drops.push((o_from, o_from + run));
        drops.push((c_from, c_from + run));
        // One marker is emphasis, two are strong, three are both.
        let style = Style {
            italic: run == 1 || run >= 3,
            bold: run >= 2,
            ..Default::default()
        };
        regions.push((o_from + run, c_from, style));
    }
    drops.extend(escapes);
    drops.sort_unstable();

    let mut clean = String::with_capacity(src.len());
    let mut segments: Vec<Segment> = Vec::new();
    let mut cursor = 0usize;
    for (ds, de) in drops.iter().copied() {
        if ds > cursor {
            super::push_folded(&mut clean, &mut segments, &src[cursor..ds], cursor);
        }
        cursor = de.max(cursor);
    }
    if cursor < src.len() {
        super::push_folded(&mut clean, &mut segments, &src[cursor..], cursor);
    }

    // Segments are built in increasing original order, so this is a binary search rather
    // than a scan; a linear scan here is the second half of the quadratic.
    let map = |orig: usize| -> usize {
        let found = segments.binary_search_by(|s| {
            if orig < s.orig_start {
                cmp::Ordering::Greater
            } else if orig >= s.orig_start + s.orig_len {
                cmp::Ordering::Less
            } else {
                cmp::Ordering::Equal
            }
        });
        let out = match found {
            // A folded space is one byte however wide it was in the file.
            Ok(i) if segments[i].is_fold() => segments[i].clean_start,
            Ok(i) => segments[i].clean_start + (orig - segments[i].orig_start),
            Err(0) => 0,
            Err(i) => {
                let s = &segments[i - 1];
                s.clean_start + s.len
            }
        };
        out.min(clean.len())
    };
    let spans = regions
        .into_iter()
        .map(|(s, e, st)| (map(s), map(e), st))
        .filter(|(s, e, _)| s < e)
        .collect();

    (clean, spans, segments)
}

/// Read Markdown into a document of paragraphs.
///
/// A paragraph runs to a blank line, a code fence or the start of a block quotation, and
/// fenced code is left out. Emphasis markers are stripped from the text and kept as style
/// spans — one marker italic, two bold, three both. A backslash escape loses its
/// backslash, and a block quotation its `>` markers, the block being marked
/// [`Block::quotation`]. Headings, lists and links are read as they are written. Every
/// block maps back to the file, so a finding has a line and a column, and
/// [`crate::apply::rewrite`] can splice a correction into the original without disturbing
/// its markup.
#[must_use]
pub fn parse(text: &str, path: Option<PathBuf>) -> Document {
    let mut blocks: Vec<Block> = Vec::new();
    let mut paragraph_no = 0usize;
    let mut cur: Vec<(usize, &str)> = Vec::new();
    // Whether the paragraph being gathered is a block quotation.
    let mut quoting = false;
    let mut offset = 0usize;
    let mut fenced = false;

    let flush = |cur: &mut Vec<(usize, &str)>,
                 blocks: &mut Vec<Block>,
                 pn: &mut usize,
                 quoting: &mut bool| {
        let quotation = mem::take(quoting);
        let Some(&(src_start, _)) = cur.first() else {
            return;
        };
        // Re-join with the original offsets preserved by building a source slice.
        let src_end = cur.last().map(|(o, l)| o + l.len()).unwrap_or(src_start);
        let mut raw = String::new();
        for (i, (o, line)) in cur.iter().enumerate() {
            if i > 0 {
                // Pad with spaces so that offsets inside `raw` stay aligned with the file.
                let gap = o.saturating_sub(src_start + raw.len());
                for _ in 0..gap {
                    raw.push(' ');
                }
            }
            raw.push_str(line);
        }
        debug_assert!(
            src_start + raw.len() <= src_end + 2,
            "padding the gaps between lines should keep the paragraph's offsets on the file's, \
             not push it {} bytes past the end of its last line",
            (src_start + raw.len()).saturating_sub(src_end)
        );

        // The `>` markers of a block quotation, each with the one space after it, are
        // markup like the asterisks: left out of the text, kept in the map.
        let mut markers = Vec::new();
        for (o, line) in cur.iter() {
            let at = o - src_start;
            let marker = quote_marker_len(line);
            if marker > 0 {
                markers.push((at, at + marker));
            }
        }
        let (clean, spans, mut segments) = strip_emphasis(&raw, &markers);
        for seg in &mut segments {
            seg.orig_start += src_start;
        }
        *pn += 1;
        let mut b = Block::new(blocks.len(), BlockKind::Body { paragraph: *pn }, clean);
        b.has_style_info = true;
        b.segments = segments;
        b.quotation = quotation;
        // Build contiguous, non-overlapping spans covering the whole block.
        let mut ordered: Vec<(usize, usize, Style)> = spans;
        ordered.sort_by_key(|(s, _, _)| *s);
        let mut out: Vec<StyleSpan> = Vec::new();
        let mut pos = 0usize;
        for (s, e, st) in ordered {
            let s = s.max(pos);
            if s >= e {
                continue;
            }
            if s > pos {
                out.push(StyleSpan {
                    start: pos,
                    end: s,
                    style: Style::default(),
                });
            }
            out.push(StyleSpan {
                start: s,
                end: e,
                style: st,
            });
            pos = e;
        }
        if pos < b.text.len() {
            out.push(StyleSpan {
                start: pos,
                end: b.text.len(),
                style: Style::default(),
            });
        }
        b.spans = out;
        blocks.push(b);
        cur.clear();
    };

    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let t = body.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            flush(&mut cur, &mut blocks, &mut paragraph_no, &mut quoting);
            fenced = !fenced;
            offset += line.len();
            continue;
        }
        let marker = quote_marker_len(body);
        if fenced || body[marker..].trim().is_empty() {
            // A blank line ends a paragraph, and so does a `>` line with nothing after it,
            // which separates two paragraphs of one block quotation.
            flush(&mut cur, &mut blocks, &mut paragraph_no, &mut quoting);
        } else {
            // A block quotation interrupts the paragraph before it. A line without a `>`
            // after one with is a lazy continuation, and stays in the quotation.
            if marker > 0 && !quoting {
                flush(&mut cur, &mut blocks, &mut paragraph_no, &mut quoting);
                quoting = true;
            }
            cur.push((offset, body));
        }
        offset += line.len();
    }
    flush(&mut cur, &mut blocks, &mut paragraph_no, &mut quoting);

    Document {
        path,
        format: SourceFormat::Markdown,
        blocks,
        line_starts: super::line_starts(text),
        source: Some(text.to_string()),
        warnings: Vec::new(),
        columns: Columns::default(),
    }
}

/// How many bytes of `line` are block-quotation markers: up to three spaces, then each
/// `>` and the one space after it, however deeply nested.
fn quote_marker_len(line: &str) -> usize {
    let b = line.as_bytes();
    let indent = b.iter().take(4).take_while(|&&c| c == b' ').count();
    if indent > 3 || b.get(indent) != Some(&b'>') {
        return 0;
    }
    let mut i = indent;
    while b.get(i) == Some(&b'>') {
        i += 1;
        if b.get(i) == Some(&b' ') {
            i += 1;
        }
        while b.get(i) == Some(&b' ') && b.get(i + 1) == Some(&b'>') {
            i += 1;
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Emphasis;

    #[test]
    fn strips_italics_and_records_spans() {
        let d = parse("*Roe v. Wade*, 410 U.S. 113 (1973).", None);
        assert_eq!(d.blocks[0].text, "Roe v. Wade, 410 U.S. 113 (1973).");
        assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::All);
        assert_eq!(d.blocks[0].emphasis(13..25), Emphasis::None);
    }

    #[test]
    fn an_escaped_star_page_is_a_literal_star() {
        // An invented unreported case: the docket and database numbers are placeholders.
        let d = parse(
            "*Doe v. Roe*, No. 12-345, 2014 WL 1234567, at \\*4 (D. Mass. Mar. 3, 2014).",
            None,
        );
        assert_eq!(
            d.blocks[0].text,
            "Doe v. Roe, No. 12-345, 2014 WL 1234567, at *4 (D. Mass. Mar. 3, 2014)."
        );
        // A star page is not closed by the emphasis that opens after a parenthesis.
        let d = parse("Doe, 2014 WL 1234567, at *4 (*Daubert* standard).", None);
        assert_eq!(
            d.blocks[0].text,
            "Doe, 2014 WL 1234567, at *4 (Daubert standard)."
        );
    }

    #[test]
    fn underscore_emphasis_and_snake_case() {
        let d = parse("_Roe_ and some_file_name here", None);
        assert_eq!(d.blocks[0].text, "Roe and some_file_name here");
        assert_eq!(d.blocks[0].emphasis(0..3), Emphasis::All);
    }

    #[test]
    fn bold_is_not_emphasis_for_citation_purposes() {
        let d = parse("**Roe v. Wade**, 410 U.S. 113", None);
        assert_eq!(d.blocks[0].text, "Roe v. Wade, 410 U.S. 113");
        assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::None);
    }

    #[test]
    fn unmatched_markers_are_left_alone() {
        // Asterisks surrounded by spaces are arithmetic, not emphasis: they must survive
        // verbatim, and nothing may be marked italic.
        let d = parse("2 * 3 = 6 and 4 * 5 = 20", None);
        assert_eq!(d.blocks[0].text, "2 * 3 = 6 and 4 * 5 = 20");
        assert!(d.blocks[0]
            .spans
            .iter()
            .all(|s| !s.style.italic && !s.style.bold));
    }

    #[test]
    fn code_fences_are_skipped() {
        let d = parse("text\n\n```\n*not emphasis*\n```\n\nmore", None);
        let joined: Vec<&str> = d.blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(joined, vec!["text", "more"]);
    }

    #[test]
    fn offsets_point_into_the_original_file() {
        let src = "intro\n\n*Roe v. Wade*, 410 U.S. 113 (1973).\n";
        let d = parse(src, None);
        let b = &d.blocks[1];
        let idx = b.text.find("410").unwrap();
        let orig = b.orig_offset(idx).unwrap();
        assert_eq!(&src[orig..orig + 3], "410");
    }

    #[test]
    fn backslash_escapes_are_read_as_the_character() {
        let src = "*AT\\&T Corp. v. Iowa Utils. Bd.*, 525 U.S. 366 (1999) and 2 \\* 3 `a\\*b`";
        let d = parse(src, None);
        let b = &d.blocks[0];
        assert_eq!(
            b.text,
            "AT&T Corp. v. Iowa Utils. Bd., 525 U.S. 366 (1999) and 2 * 3 `a\\*b`"
        );
        assert_eq!(b.emphasis(0..29), Emphasis::All);
        // Offsets still point at the file, past the dropped backslash.
        let at = b.text.find("525").unwrap();
        assert_eq!(&src[b.orig_offset(at).unwrap()..][..3], "525");
        // A backslash before anything but punctuation is a backslash.
        assert_eq!(parse("a\\b", None).blocks[0].text, "a\\b");
    }

    #[test]
    fn block_quotations_are_marked_and_their_markers_dropped() {
        let src = "Intro:\n\n> The court held that\n> the rule applies.\nlazy line\n>\n> Second.\n\nAfter.";
        let d = parse(src, None);
        let got: Vec<(&str, bool)> = d
            .blocks
            .iter()
            .map(|b| (b.text.as_str(), b.quotation))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Intro:", false),
                ("The court held that the rule applies. lazy line", true),
                ("Second.", true),
                ("After.", false),
            ]
        );
        let b = &d.blocks[1];
        let at = b.text.find("rule").unwrap();
        assert_eq!(&src[b.orig_offset(at).unwrap()..][..4], "rule");
        // A quotation interrupts the paragraph before it.
        let d = parse("Text\n> quoted", None);
        assert_eq!(d.blocks.len(), 2);
        assert!(d.blocks[1].quotation);
    }

    #[test]
    fn does_not_panic_on_pathological_delimiters() {
        for s in [
            "*",
            "**",
            "***",
            "_*_*_*",
            "`*`*`*",
            "\\*a\\*",
            "*".repeat(500).as_str(),
        ] {
            let _ = parse(s, None);
        }
    }

    #[test]
    fn backslash_escapes_leave_the_literal_character() {
        let d = parse(
            "*Jennings v. Owens*, 2008 U.S. Dist. LEXIS 103904, at \\*4 (W.D. Tex. Dec. 12, 2008). `a\\*b`",
            None,
        );
        assert_eq!(
            d.blocks[0].text,
            "Jennings v. Owens, 2008 U.S. Dist. LEXIS 103904, at *4 (W.D. Tex. Dec. 12, 2008). `a\\*b`"
        );
        assert_eq!(d.blocks[0].emphasis(0..17), Emphasis::All);
    }
}
