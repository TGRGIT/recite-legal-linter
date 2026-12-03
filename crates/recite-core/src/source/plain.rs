//! Plain-text reader.
//!
//! Blocks are blank-line-separated paragraphs; hard line breaks inside a paragraph become
//! single spaces so that a citation split across two lines is still recognised. Segments
//! record the mapping back to file offsets so diagnostics can report line and column.
//!
//! A blank line is not always a paragraph break. Plain text is very often the output of
//! something else — a PDF extractor, a copy out of a viewer — and those leave a blank line
//! wherever the page had one, including in the middle of a citation:
//!
//! ```text
//! Central Soya Co. v. Epstein Fisheries, Inc., 676 F.2d
//!
//! 939, 944 (7th Cir. 1982)
//! ```
//!
//! Measured against 43,865 CourtListener opinions, 9,638 citations are cut in half that
//! way — the largest single reason recite failed to see a citation that was there. A
//! citation cannot legitimately span a paragraph, so where the two sides of a blank line
//! join up into one, they are read as one paragraph.

use std::path::PathBuf;

use regex::Regex;

use super::{Block, BlockKind, Columns, Document, Segment, SourceFormat};

/// `..., 676 F.2d` — a volume and a reporter abbreviation, with nothing following them.
///
/// The abbreviation has to end the way one does, in a period, a series ordinal or the
/// apostrophe of `App'x`, so that "it can be done in 12 different Ways" is not read as a
/// volume and a reporter.
fn dangling_reporter() -> &'static Regex {
    regex!(
        r"(?:^|[\s,;(\[])[0-9]{1,4}\s+(?:[A-Z][A-Za-z.'\x{2019}]*\.?\s+){0,3}[A-Z][A-Za-z.'\x{2019}]*(?:\.|[0-9](?:d|th|st|nd|rd)|['\x{2019}]x)\s*$"
    )
}

/// `F.3d 1256, 1259 (9th Cir. 1996)` — a reporter and a page opening a line, where the
/// volume was left behind on the one before. The series can stand apart from the last
/// word, `F. Supp. 2d 194`.
fn orphaned_reporter() -> &'static Regex {
    regex!(
        r"^(?:[A-Z][A-Za-z.'\x{2019}]*\.?\s+){0,3}[A-Z][A-Za-z.'\x{2019}]*(?:\.|[0-9](?:d|th|st|nd|rd))(?:\s*[0-9](?:d|th|st|nd|rd))?\s*(?:at\s+)?[0-9]{1,5}\b"
    )
}

/// `..., 163 Ohio` above `St.3d 242` — a volume after the case name's comma and the first
/// word of a reporter, cut from the rest of the reporter and its page. The first word of
/// `Ohio St.3d`, `Cal. App.` or `Wash. 2d` need not end in a period, so the tail alone
/// proves nothing; it is the head that has to finish the reporter and give a page.
fn volume_and_reporter_word() -> &'static Regex {
    regex!(r"[,;]\s*[0-9]{1,4}\s+[A-Z][A-Za-z.'\x{2019}]{1,12}$")
}

/// `St.3d 242`, `App. 4th 1102`, `2d 701` — the rest of a reporter, and a page, or the
/// page a short form gives with `at`: `Supp. 2d at 242`.
fn rest_of_reporter() -> &'static Regex {
    regex!(
        r"^(?:[A-Z][A-Za-z.'\x{2019}]*\.\s*){0,2}(?:[0-9](?:d|th|st|nd|rd)\s+|[A-Z][A-Za-z.'\x{2019}]*\.\s*)(?:at\s+)?[0-9]{1,5}\b"
    )
}

/// `42 U.S.C.`, `29 C.F.R.`, `Cal. Penal Code` — a code's name, with nothing after it,
/// as the line before a section symbol.
fn code_before_section() -> &'static Regex {
    regex!(
        r"(?:[0-9]{1,3}\s+(?:U\.\s?S\.\s?C\.(?:\s?A\.|\s?S\.)?|C\.\s?F\.\s?R\.)|\b(?:Code|Stat\.|Laws|Ann\.|Law))\s*$"
    )
}

/// `2020 WL` above `3169506, at *12` — a database citation cut between its name and its
/// document number.
fn dangling_database() -> &'static Regex {
    regex!(
        r"(?:^|[\s,;(\[])(?:19|20)[0-9]{2}\s+(?:WL|(?:[A-Z][A-Za-z.]{0,7}(?:\.\s*|\s+)){0,4}LEXIS)\s*$"
    )
}

/// `..., 2011` above `WL 3501715, at *2` — a database citation cut between its year and
/// its name: the year after the case name's comma, and the database and its number.
fn year_before_a_database() -> &'static Regex {
    regex!(r",\s*(?:19|20)[0-9]{2}$")
}
fn database_and_number() -> &'static Regex {
    regex!(r"^(?:WL|(?:[A-Z][A-Za-z.]{0,7}\.?\s*){0,4}LEXIS)\s+[0-9]")
}

/// `..., 94` — a volume, written where a volume is written: after the case name's comma.
fn volume_after_a_comma() -> &'static Regex {
    regex!(r"[,;]\s*[0-9]{1,4}$")
}

/// `EPA v.` above `Mink, 410 U.S. 73`, `Lujan v. Defenders of` above `Wildlife, 504 U.S.
/// 555`: a case name cut after its versus separator or a word that joins two parts of a
/// party, where the rest of the name and the citation open the next paragraph.
fn name_cut_after_versus() -> &'static Regex {
    regex!(r"(?:\s[Vv]s?\.|\s[Vv]\.\s[^.;:()\n]{1,80}\s(?:of|and|the|&))$")
}

/// `Commonwealth` above `v. Hunt, 2004 PA Super 358`: a case name cut before its versus
/// separator.
fn name_cut_before_versus() -> &'static Regex {
    regex!(r"(?:^|\s)[A-Z][A-Za-z.'\x{2019}&]*$")
}

/// `Mallory v. Hartsfield, Almand & Grisham, LLP,` above `86 S.W.3d 801`: a whole case
/// name, its comma, and nothing after it.
fn name_before_its_citation() -> &'static Regex {
    regex!(r"(?:\s[Vv]s?\.|^In re|\sIn re|\sEx parte)\s[^;:()\n]{1,120},$")
}

/// The rest of a case name and the citation it leads to: a party, a comma, a volume and
/// the first letter of a reporter.
fn rest_of_name_and_citation() -> &'static Regex {
    regex!(r"^(?:v\.\s+)?[A-Z][^\n]{0,150}?,\s*[0-9]{1,4}\s+[A-Z]")
}

/// A line a page prints around its text rather than in it: the page's number, a pleading's
/// line number, or the stamp a court's filing system puts on every page — `Case
/// 1:25-cv-01007-CFC`, `Document 19`, `Filed 09/11/25`, `Page 20 of 27 PageID #: 161`.
fn is_page_furniture(line: &str) -> bool {
    let t = line.trim();
    // Cheap rejection first: this is asked of the first line after every paragraph break.
    if !t
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'C' | b'D' | b'F' | b'P' | b'E'))
    {
        return false;
    }
    regex!(
        r"^(?:\s*(?:\d{1,4}|Case\s+\d[\w:.\-]*|Doc(?:ument)?\s+\d[\d\-]*|(?:Filed|Entered)\s+\d[\d/.\-]*|Page\s+\d+\s+of\s+\d+|PageID\s*#?:?\s*\d+))+\s*$"
    )
    .is_match(t)
}

/// Whether a line has nothing on it. Asked of every line, so a line that opens with a
/// printable ASCII character, as nearly all do, is answered without trimming it.
fn is_blank(line: &str) -> bool {
    match line.as_bytes().first() {
        None => true,
        Some(b) if b.is_ascii_graphic() => false,
        Some(_) => line.trim().is_empty(),
    }
}

/// The last `n` bytes of `s`, or a little more to start on a character.
fn suffix(s: &str, n: usize) -> &str {
    let mut at = s.len().saturating_sub(n);
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    &s[at..]
}

/// Whether the blank line between `tail` and `head` falls inside a citation.
fn blank_line_splits_a_citation(tail: &str, head: &str) -> bool {
    let tail = tail.trim_end();
    let head = head.trim_start();
    if tail.is_empty() || head.is_empty() {
        return false;
    }
    // Two cheap byte tests before either regex: a citation cut in two leaves a digit at one
    // end of the cut or the other. Almost every real paragraph break fails both, which is
    // what keeps this off the critical path.
    let head_opens_with_digit = head.as_bytes()[0].is_ascii_digit();
    let tail_ends_with_digit = tail.as_bytes()[tail.len() - 1].is_ascii_digit();
    // Or a capital: the head of `163 Ohio` / `St.3d 242`, the one cut that falls between
    // two words of a reporter. The regexes below still have to agree.
    let head_opens_with_capital = head.as_bytes()[0].is_ascii_uppercase();
    let head_opens_with_versus = head.as_bytes()[0] == b'v' && head.starts_with("v. ");
    // Or the `at` of a short form and its page: `573 U.S.` above `at 486`.
    let head_opens_with_at = head
        .strip_prefix("at ")
        .is_some_and(|r| r.trim_start().starts_with(|c: char| c.is_ascii_digit()));
    // Or the `supra` of a name cut from it: `Cass Review,` above `supra, at 85`.
    let head_opens_with_supra = head.starts_with("supra") && tail.ends_with(',');
    if head_opens_with_supra {
        return true;
    }
    if !head_opens_with_digit
        && !tail_ends_with_digit
        && !head_opens_with_capital
        && !head_opens_with_versus
        && !head_opens_with_at
        && !head.starts_with('\u{a7}')
    {
        return false;
    }
    // A line that is nothing but a number is a running page header, which is exactly what
    // sits between the two halves of a citation in text pulled out of a PDF. Joining to one
    // would invent `410 U.S. 12` out of a citation and a page number.
    let only_a_number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_whitespace())
    };
    if only_a_number(tail) || only_a_number(head) {
        return false;
    }
    if head_opens_with_digit
        && (dangling_reporter().is_match(tail) || dangling_database().is_match(tail))
    {
        return true;
    }
    if head_opens_with_capital
        && tail_ends_with_digit
        && database_and_number().is_match(head)
        && year_before_a_database().is_match(suffix(tail, 16))
    {
        return true;
    }
    // A short form cut on either side of its `at`: `573 U.S.` above `at 486`, `406 U.S.
    // at` above `207 & n.1`.
    if head_opens_with_at && dangling_reporter().is_match(suffix(tail, 64)) {
        return true;
    }
    if head_opens_with_digit
        && tail
            .strip_suffix(" at")
            .is_some_and(|t| dangling_reporter().is_match(suffix(t, 64)))
    {
        return true;
    }
    // `163 Ohio` above `St.3d 242`. Nearly every paragraph opens with a capital, so the
    // last two words decide first whether the regex is worth running, and it runs over
    // the end of the paragraph only: a pattern anchored at the end is still a scan of
    // the whole text before it, at every paragraph break in the document.
    // The paragraph's last word, found from the end. The joins below turn on it, and it
    // settles nearly every paragraph break without a regex.
    let bytes = tail.as_bytes();
    let word_at = bytes
        .iter()
        .rposition(u8::is_ascii_whitespace)
        .map_or(0, |i| i + 1);
    let last_word = &tail[word_at..];
    // `163 Ohio`, or `Smith,163 Ohio`: a short capitalised word with a number before it.
    let volume_before = last_word.len() <= 16
        && last_word.starts_with(|c: char| c.is_ascii_uppercase())
        && bytes[..word_at]
            .trim_ascii_end()
            .last()
            .is_some_and(u8::is_ascii_digit);
    if head_opens_with_capital
        && volume_before
        && volume_and_reporter_word().is_match(suffix(tail, 64))
        && rest_of_reporter().is_match(head)
    {
        return true;
    }
    // A case name cut in two, or cut from its citation, decided the same way.
    if head_opens_with_capital
        && last_word.len() <= 3
        && matches!(
            last_word,
            "v." | "V." | "vs." | "Vs." | "of" | "and" | "the" | "&"
        )
        && name_cut_after_versus().is_match(suffix(tail, 128))
        && rest_of_name_and_citation().is_match(head)
    {
        return true;
    }
    if head_opens_with_versus
        && name_cut_before_versus().is_match(suffix(tail, 64))
        && rest_of_name_and_citation().is_match(head)
    {
        return true;
    }
    if head_opens_with_digit
        && tail.ends_with(',')
        && name_before_its_citation().is_match(suffix(tail, 160))
        && head
            .split_once(char::is_whitespace)
            .is_some_and(|(_, r)| r.trim_start().starts_with(|c: char| c.is_ascii_uppercase()))
    {
        return true;
    }
    // `42 U.S.C.` above `§ 423(d)(1)(A)`: a code cut from its section.
    if head.starts_with('\u{a7}') && code_before_section().is_match(tail) {
        return true;
    }
    // `29 U.S.C. §` above `1054(b)(1)(B)`: a section symbol cut from its number. Nothing
    // ends a paragraph with one.
    if head_opens_with_digit && tail.ends_with('\u{a7}') {
        return true;
    }
    // `29` above `U.S.C. § 621`, `48` above `C.F.R. § 6.305(a)`: a title cut from its code.
    if tail_ends_with_digit
        && last_word.len() <= 3
        && last_word.bytes().all(|b| b.is_ascii_digit())
        && regex!(r"^(?:U\.\s?S\.\s?C\.|USC|C\.\s?F\.\s?R\.|CFR)\s*(?:\x{a7}|[Pp]art\s|pt\.)")
            .is_match(head)
    {
        return true;
    }
    // And the volume left behind has to be written as a volume: a case name, a comma, the
    // number. Without that, a table row ending in a figure — "fiscal year 2018      12" —
    // welds onto whatever paragraph follows and manufactures `12 Gen. Ord. 450 (2019)`.
    if tail_ends_with_digit
        && volume_after_a_comma().is_match(tail)
        && orphaned_reporter().is_match(head)
    {
        return true;
    }
    false
}

/// Read plain text into a document of paragraphs.
///
/// A paragraph runs to a blank line, and each line break in it, with any spaces the line
/// ended in, becomes a single space. Not every blank line ends one: where a single blank
/// line, or a page number or a court's filing stamp between blank lines, cuts a citation
/// in two, the paragraph runs on over it (see the module documentation). A form feed
/// opening a line is dropped. The blocks carry no formatting, so the typeface rules do not
/// run on them, and each maps back to the file, so a finding has a line and a column.
#[must_use]
pub fn parse(text: &str, path: Option<PathBuf>) -> Document {
    let mut blocks = Vec::new();
    let mut paragraph_no = 0usize;

    let mut cur_lines: Vec<(usize, &str)> = Vec::new();

    let flush = |cur: &mut Vec<(usize, &str)>,
                 blocks: &mut Vec<Block>,
                 paragraph_no: &mut usize| {
        if cur.is_empty() {
            return;
        }
        let mut clean = String::with_capacity(cur.iter().map(|(_, l)| l.len() + 1).sum());
        let mut segments = Vec::with_capacity(cur.len());
        for (i, (orig, line)) in cur.iter().enumerate() {
            if i + 1 < cur.len() {
                // The space that joins two lines stands for the line break after the
                // first, and for the spaces the line ended in: they change nothing a
                // reader sees, so they change nothing here either. A tab stays: in text
                // pulled from a PDF it sets a note's number apart from the note.
                let kept = line.trim_end_matches(|c| c == ' ' || super::folds_to_space(c));
                super::push_folded(&mut clean, &mut segments, kept, *orig);
                let at = orig + kept.len();
                let stands_for = line.len() - kept.len() + 1;
                match segments.last_mut() {
                    Some(s) if stands_for == 1 && !s.is_fold() && s.orig_start + s.len == at => {
                        s.len += 1;
                        s.orig_len += 1;
                    }
                    _ => segments.push(Segment {
                        clean_start: clean.len(),
                        orig_start: at,
                        len: 1,
                        orig_len: stands_for,
                    }),
                }
                clean.push(' ');
            } else {
                super::push_folded(&mut clean, &mut segments, line, *orig);
            }
        }
        *paragraph_no += 1;
        let mut b = Block::new(
            blocks.len(),
            BlockKind::Body {
                paragraph: *paragraph_no,
            },
            clean,
        );
        b.segments = segments;
        blocks.push(b);
        cur.clear();
    };

    // A form feed opens the first line of each page of text pulled out of a PDF. It is not
    // part of that line's text: `\x0c978, 983 (2d Cir. 2017)` opens with the page `978`.
    // Each line's offset is where it sits in `text`, so that a copy of the iterator can
    // look ahead over a page break without collecting the lines first.
    let base = text.as_ptr() as usize;
    let mut lines = text.split_inclusive('\n').map(move |line| {
        let o = line.as_ptr() as usize - base;
        let line = line.trim_end_matches(['\n', '\r']);
        match line.strip_prefix('\u{c}') {
            Some(rest) => (o + 1, rest),
            None => (o, line),
        }
    });

    // Whether a blank line ends a paragraph depends on what follows it, so the decision
    // waits for the next line of text.
    let mut blank_run = 0usize;
    while let Some((offset, trimmed_end)) = lines.next() {
        if is_blank(trimmed_end) {
            blank_run += 1;
        } else {
            // A page break inside a citation: `591 U.S.`, the page's number, and `430, 436
            // (2020)` at the top of the next. The number, and a filing stamp with it, are
            // not part of the paragraph, and the citation is joined over them where the
            // two halves would be joined over a blank line.
            if blank_run > 0 && is_page_furniture(trimmed_end) {
                let mut ahead = lines.clone();
                let next = ahead.find(|&(_, l)| !is_blank(l) && !is_page_furniture(l));
                if let Some(next) = next.filter(|&(_, head)| {
                    cur_lines
                        .last()
                        .is_some_and(|(_, tail)| blank_line_splits_a_citation(tail, head))
                }) {
                    cur_lines.push(next);
                    blank_run = 0;
                    lines = ahead;
                    continue;
                }
            }
            if blank_run > 0 {
                // One blank line can be an artefact of how the text was produced. Several
                // is a deliberate break, whatever sits on either side of it.
                let joins = blank_run == 1
                    && cur_lines
                        .last()
                        .is_some_and(|(_, tail)| blank_line_splits_a_citation(tail, trimmed_end));
                if !joins {
                    flush(&mut cur_lines, &mut blocks, &mut paragraph_no);
                }
                blank_run = 0;
            }
            cur_lines.push((offset, trimmed_end));
        }
    }
    flush(&mut cur_lines, &mut blocks, &mut paragraph_no);

    Document {
        path,
        format: SourceFormat::PlainText,
        blocks,
        line_starts: super::line_starts(text),
        source: Some(text.to_string()),
        warnings: Vec::new(),
        columns: Columns::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_break_spaces_are_spaces_and_map_back_whole() {
        let src = "intro\n\n500 F.\u{a0}3d 1 (9th\u{202f}Cir.\u{a0}\n2001)\n";
        let d = parse(src, None);
        let b = &d.blocks[1];
        // A no-break space ending a line is a trailing space, as an ordinary one is.
        assert_eq!(b.text, "500 F. 3d 1 (9th Cir. 2001)");
        // A range ending on a folded space ends after the whole character it replaced, and
        // one starting on it starts at its first byte.
        let fold = b.text.find("F. ").unwrap() + 2;
        assert_eq!(
            &src[b.orig_offset(fold).unwrap()..b.orig_end(fold + 1).unwrap()],
            "\u{a0}"
        );
        let cir = b.text.find("Cir.").unwrap();
        assert_eq!(
            &src[b.orig_offset(cir - 4).unwrap()..b.orig_end(cir + 4).unwrap()],
            "9th\u{202f}Cir."
        );
        let year = b.text.find("2001").unwrap();
        assert_eq!(&src[b.orig_offset(year).unwrap()..][..4], "2001");
        // The space joining the lines stands for the trailing space and the line break.
        assert_eq!(
            &src[b.orig_offset(year - 1).unwrap()..b.orig_end(year).unwrap()],
            "\u{a0}\n"
        );
    }

    #[test]
    fn trailing_spaces_change_nothing() {
        // What proptest found: `,,` above `supra` is joined either way, and the joined
        // text must not depend on the spaces either line ended in.
        for (plain, padded) in [
            (",,\n\nsupra", ",,   \n   \nsupra"),
            (
                "Cass Review,\n\nsupra, at 85.",
                "Cass Review,  \n\nsupra, at 85.",
            ),
            ("one\ntwo", "one \ntwo"),
        ] {
            let (a, b) = (parse(plain, None), parse(padded, None));
            let texts = |d: &Document| d.blocks.iter().map(|b| b.text.clone()).collect::<Vec<_>>();
            assert_eq!(texts(&a), texts(&b), "{padded:?}");
        }
        // And the joining space still maps to the file: to the spaces and the break.
        let src = "one  \ntwo";
        let b = &parse(src, None).blocks[0];
        assert_eq!(b.text, "one two");
        assert_eq!(
            &src[b.orig_offset(3).unwrap()..b.orig_end(4).unwrap()],
            "  \n"
        );
        assert_eq!(b.orig_offset(4), Some(6));
    }

    #[test]
    fn splits_on_blank_lines() {
        let d = parse("one\ntwo\n\nthree\n", None);
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(d.blocks[0].text, "one two");
        assert_eq!(d.blocks[1].text, "three");
    }

    #[test]
    fn maps_offsets_back_to_the_file() {
        let text = "alpha\nbeta\n\ngamma\n";
        let d = parse(text, None);
        // "beta" starts at clean offset 6 in block 0, file offset 6.
        assert_eq!(d.blocks[0].orig_offset(6), Some(6));
        assert_eq!(d.line_col(6), Some((2, 1)));
        // "gamma" is block 1, file offset 12.
        assert_eq!(d.blocks[1].orig_offset(0), Some(12));
        assert_eq!(d.line_col(12), Some((4, 1)));
    }

    #[test]
    fn handles_crlf_and_trailing_whitespace() {
        let d = parse("one\r\ntwo\r\n\r\nthree", None);
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(d.blocks[0].text, "one two");
    }

    #[test]
    fn empty_and_whitespace_only_inputs() {
        assert!(parse("", None).blocks.is_empty());
        assert!(parse("   \n\n \t \n", None).blocks.is_empty());
    }

    #[test]
    fn no_style_information() {
        let d = parse("Roe v. Wade, 410 U.S. 113 (1973).", None);
        assert!(!d.blocks[0].has_style_info);
    }

    #[test]
    fn a_blank_line_inside_a_citation_does_not_end_the_paragraph() {
        for text in [
            // The break between the reporter and the page.
            "Doe v. Roe, 676 F.2d\n\n939, 944 (7th Cir. 1982).",
            // And between the volume and the reporter.
            "Doe v. Roe, 94\n\nF.3d 1256, 1259 (9th Cir. 1996).",
            "Anderson v. ParTraining Corp., 216 Ga.App.\n\n344, 454 S.E.2d 210 (1995).",
            // A series standing apart from the last word of the reporter.
            "Hartline v. Astrue, 605\n\nF. Supp. 2d 194, 209 (D.D.C. 2009).",
            // Between two words of the reporter.
            "State v. Jones, 163 Ohio\n\nSt.3d 242, 2020-Ohio-4440.",
            // Between a database and its document number.
            "Zhengyu He v. China Zenix, 2020 WL\n\n3169506, at *12 (D.N.J. June 12, 2020).",
            // A short form cut before its reporter.
            "White at 13; Felty, 65\n\nOhio St.3d at 240; Zavatsky.",
            // A code cut from its section.
            "The claimant must show it. 42 U.S.C.\n\n\u{a7} 423(d)(1)(A).",
            // A name cut from its `supra`.
            "HHS Report, supra, at 9; Cass Review,\n\nsupra, at 85.",
            // A short form cut on either side of its `at`.
            "McCullen, 573 U.S.\n\nat 486.",
            "Yoder, 406 U.S. at\n\n207 & n.1.",
            "Engers, 428 F.\n\nSupp. 2d at 242-43.",
            // A database citation cut between its year and its name.
            "Kowalsky v. Hewlett-Packard Co., 2011\n\nWL 3501715, at *2.",
            // A section symbol cut from its number, and a title from its code.
            "The plan must comply with 29 U.S.C. \u{a7}\n\n1054(b)(1)(B).",
            "The Act, 29\n\nU.S.C. \u{a7} 621, bars it.",
            "See 48\n\nC.F.R. \u{a7} 6.305(a).",
        ] {
            let d = parse(text, None);
            assert_eq!(d.blocks.len(), 1, "{text:?} should be one paragraph");
        }
    }

    #[test]
    fn a_blank_line_between_paragraphs_still_ends_one() {
        for text in [
            "The court held for the plaintiff.\n\nThe defendant appealed.",
            // The reporter-shaped fragment has to end like an abbreviation.
            "It can be done in 12 different Ways\n\n3 of which are new.",
            "PART 5\n\n113 defendants were named.",
            // A complete citation on each side is two paragraphs, not one citation.
            "Roe v. Wade, 410 U.S. 113\n\nDoe v. Roe, 400 F.3d 100",
            // Two blank lines are a break someone meant.
            "Doe v. Roe, 676 F.2d\n\n\n939, 944 (7th Cir. 1982).",
            // A count and a capitalised word above a new sentence is not half a reporter.
            "The motion named, 12 Defendants\n\nThe court denied it in 2019.",
            "The year closed, 2019 WL\n\nsubscriptions lapsed.",
            // An `at` in prose, and a number opening the next paragraph.
            "The court looked at\n\n12 cases from the circuit.",
            "In the fall of 2011\n\nWL Ross bought the company.",
        ] {
            let d = parse(text, None);
            assert_eq!(d.blocks.len(), 2, "{text:?} should be two paragraphs");
        }
    }

    #[test]
    fn a_case_name_cut_by_a_blank_line_is_joined() {
        for text in [
            "EPA v.\n\nMink, 410 U.S. 73, 89 (1973).",
            "See Commonwealth\n\nv. Hunt, 2004 PA Super 358.",
            "Lujan v. Defenders of\n\nWildlife, 504 U.S. 555 (1992).",
            "Mallory v. Hartsfield, Almand & Grisham, LLP,\n\n86 S.W.3d 801 (Tex. 2002).",
        ] {
            assert_eq!(parse(text, None).blocks.len(), 1, "{text}");
        }
        for text in [
            "The court reversed. Smith v.\n\nThe next point is different.",
            "ARGUMENT\n\nv. Hunt was wrongly decided.",
            "Smith v. Jones,\n\n12 cases were consolidated.",
        ] {
            assert_eq!(parse(text, None).blocks.len(), 2, "{text}");
        }
    }

    #[test]
    fn a_running_page_number_is_not_the_rest_of_a_citation() {
        // Text pulled out of a PDF puts the page number between the two halves. Joining to
        // it would invent `410 U.S. 12`; the citation is joined over it instead.
        let d = parse(
            "Doe v. Roe, 410 U.S.\n\n12\n\n113 (1973) held otherwise.",
            None,
        );
        assert_eq!(d.blocks.len(), 1);
        assert_eq!(
            d.blocks[0].text,
            "Doe v. Roe, 410 U.S. 113 (1973) held otherwise."
        );
    }

    #[test]
    fn a_page_break_inside_a_citation_is_joined_over() {
        for (text, joined) in [
            // A brief's page number, at the foot of one page and the head of the next.
            (
                "Alliance for Open Society, 591 U.S.\n\n\n\n20\n430, 436 (2020).",
                "Alliance for Open Society, 591 U.S. 430, 436 (2020).",
            ),
            // A pleading's line number, between a database and its document number.
            (
                "Kowalsky v. Hewlett-Packard Co., 2011\n\n20\n\nWL 3501715, at *2.",
                "Kowalsky v. Hewlett-Packard Co., 2011 WL 3501715, at *2.",
            ),
            // The filing stamp a court's system prints on every page.
            (
                "Purdy, 21 F. App\u{2019}x\n\n15\n\n\n\nCase 1:25-cv-01007-CFC\n\nDocument 19\n\n\
                 Filed 09/11/25\n\nPage 20 of 27 PageID #: 161\n\n518, 520 (3d Cir. 2001).",
                "Purdy, 21 F. App\u{2019}x 518, 520 (3d Cir. 2001).",
            ),
            // And the form feed that opens a page.
            (
                "DRK Photo, 870 F.3d\n\n\n         4\n\u{c}978, 983 (2d Cir. 2017).",
                "DRK Photo, 870 F.3d 978, 983 (2d Cir. 2017).",
            ),
        ] {
            let d = parse(text, None);
            assert_eq!(d.blocks.len(), 1, "{text:?}");
            assert_eq!(d.blocks[0].text, joined);
        }
        // The page itself, standing alone, is the rest of the citation, not furniture: what
        // follows it does not continue a citation.
        let d = parse(
            "Doe v. Roe, 410 U.S.\n\n12\n\n(1973) is cited for it.",
            None,
        );
        assert_eq!(d.blocks.len(), 3);
        // A page number between two paragraphs is still a break.
        let d = parse(
            "The court held for him.\n\n12\n\nThe defendant appealed.",
            None,
        );
        assert_eq!(d.blocks.len(), 3);
    }

    #[test]
    fn a_page_joined_over_keeps_the_mapping_back_to_the_file() {
        let text = "Doe v. Roe, 410 U.S.\n\n12\n\n113 (1973).";
        let d = parse(text, None);
        let at = d.blocks[0].text.find("113").unwrap();
        assert_eq!(d.blocks[0].orig_offset(at), Some(text.find("113").unwrap()));
        let text = "Doe v. Roe, 870 F.3d\n\n4\n\u{c}978 (2017).";
        let d = parse(text, None);
        let at = d.blocks[0].text.find("978").unwrap();
        assert_eq!(d.blocks[0].orig_offset(at), Some(text.find("978").unwrap()));
    }

    #[test]
    fn joining_keeps_the_mapping_back_to_the_file() {
        // "939" sits at byte 22 of the file; a diagnostic pointing at it has to say so.
        let text = "Doe v. Roe, 676 F.2d\n\n939, 944 (7th Cir. 1982).";
        assert_eq!(&text[22..25], "939");
        let d = parse(text, None);
        assert_eq!(d.blocks.len(), 1);
        let clean = d.blocks[0]
            .text
            .find("939")
            .expect("the page is in the block");
        assert_eq!(d.blocks[0].orig_offset(clean), Some(22));
        assert_eq!(d.line_col(22), Some((3, 1)));
    }
}
