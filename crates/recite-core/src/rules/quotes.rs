//! Quotation and internet-source rules.

use super::{ids, Finding, RuleContext};
use crate::parse::{Citation, CiteKind};

/// A quoted passage found in a block.
#[derive(Debug, Clone, Copy)]
pub struct Quote {
    pub start: usize,
    pub end: usize,
    pub words: usize,
}

/// Find quoted passages, handling both straight and curly quotation marks.
///
/// Straight quotes are ambiguous, so they are paired in order; a block with an odd number
/// of them contributes only the pairs it can form.
///
/// Every rule that cares where the quotations are asks, for every paragraph, so this
/// reads bytes rather than characters: the marks are `"` and the three-byte encodings of
/// `“` and `”`, and nothing else in UTF-8 contains those bytes.
pub fn find_quotes(text: &str) -> Vec<Quote> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                match open.take() {
                    Some(s) => push_quote(&mut out, text, s, i),
                    None => open = Some(i + 1),
                }
                i += 1;
            }
            // U+201C and U+201D: E2 80 9C and E2 80 9D.
            0xe2 if bytes.get(i + 1) == Some(&0x80) => {
                match bytes.get(i + 2) {
                    Some(0x9c) => open = Some(i + 3),
                    Some(0x9d) => {
                        if let Some(s) = open.take() {
                            push_quote(&mut out, text, s, i);
                        }
                    }
                    _ => {}
                }
                i += 3;
            }
            _ => i += 1,
        }
    }
    out
}

fn push_quote(out: &mut Vec<Quote>, text: &str, start: usize, end: usize) {
    if end <= start {
        return;
    }
    out.push(Quote {
        start,
        end,
        words: count_words(&text[start..end]),
    });
}

/// The words in a quotation, which is what ALWD 6.3 and 6.5(a) measure — "forty-nine or
/// fewer words", "fifty words or more" — and not the pieces of text between spaces.
///
/// The points of an ellipsis are spaced (7.8), and they mark words left out; they are not
/// words. Counting them told a 43-word quotation with four omissions that it ran to 57. A
/// closed-up em dash runs two words together, `broadly—which`, and counting that as one
/// let a 52-word quotation through. So a word is a run with a letter or a digit in it,
/// between spaces or em dashes; a lone `§`, `—` or `[]` is not one.
fn count_words(body: &str) -> usize {
    body.split(|c: char| c.is_whitespace() || c == '\u{2014}')
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
}

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let mut findings = Vec::new();

    for block in &ctx.doc.blocks {
        let quotes = find_quotes(&block.text);
        // A block the format marks as a block quotation is one quotation, and its
        // ellipses are read across the whole of it — a quotation inside it among them,
        // so that is not read twice.
        if block.quotation {
            let whole = Quote {
                start: 0,
                end: block.text.len(),
                words: 0,
            };
            check_ellipses(&mut findings, block.index, &block.text, &whole);
        }
        // Parenthesis depth at each quotation's opening mark. The quotations are in
        // order, so one walk over the block serves all of them: rescanning from the start
        // for each was quadratic, and took a 225KB paragraph to two seconds.
        let mut depth = 0i32;
        let mut chars = block.text.char_indices().peekable();
        for q in &quotes {
            while let Some(&(i, c)) = chars.peek() {
                if i >= q.start {
                    break;
                }
                match c {
                    '(' => depth += 1,
                    ')' => depth = (depth - 1).max(0),
                    _ => {}
                }
                chars.next();
            }
            // Ellipses inside quotations are spaced periods, wherever the quotation is:
            // 6.5(c) spares a long quotation in a parenthetical the block format, and
            // nothing spares it 7.8.
            if !block.quotation {
                check_ellipses(&mut findings, block.index, &block.text, q);
            }
            // ALWD 6.5(c) is explicit that a long quotation inside a parenthetical is NOT
            // blocked: one that editing cannot shorten stays in double quotation marks.
            // Telling the writer to block it inverts the rule. And under 6.5(b) a
            // quotation inside a block keeps the original's punctuation, set in double
            // quotation marks, whatever its length: the block it is in is already set
            // off.
            if depth > 0 || block.quotation {
                continue;
            }
            // A manual that measures a long quotation in lines rather than words — McGill
            // counts four — sets the threshold to zero, and the rule does not run. Taking
            // the larger of the two put the option's default back and ran it anyway.
            let convention = ctx.config.conventions().block_quote_words;
            let threshold = if convention == 0 {
                0
            } else {
                convention.max(ctx.config.options.block_quote_word_threshold)
            };
            if threshold > 0 && q.words >= threshold {
                findings.push(
                    Finding::new(
                        ids::QUOTATION_BLOCK_REQUIRED,
                        block.index,
                        q.start..q.end,
                        format!(
                            "this quotation runs to {} words; set it as an indented block \
                             without quotation marks",
                            q.words
                        ),
                    )
                    .note(format!("The threshold is {threshold} words.")),
                );
            }
        }
        check_quotation_pincites(ctx, &mut findings, block.index, &quotes, citations);
    }

    for (i, cite) in citations.iter().enumerate() {
        if let CiteKind::Url(u) = &cite.kind {
            // A URL appended to a statute or case citation under 21.2(h), 21.4(d), 19.12
            // or 19.14(c) is part of that citation, which carries its own date or none;
            // Rule 38.1(e) governs a source cited as an internet page.
            let appended = citations[..i]
                .iter()
                .rev()
                .find(|c| c.block == cite.block)
                .is_some_and(|prev| {
                    let text = ctx.block_text(cite.block);
                    let between = &text[prev.end.min(cite.start)..cite.start.min(text.len())];
                    matches!(prev.kind, CiteKind::Statute(_) | CiteKind::Case(_))
                        && between.trim().trim_matches(',').trim().is_empty()
                });
            if appended {
                continue;
            }
            if !u.has_date {
                findings.push(
                    Finding::new(
                        ids::URL_MISSING_DATE,
                        cite.block,
                        u.url.start..u.url.end,
                        "an internet source needs a date, or a \"last visited\" parenthetical",
                    )
                    .note("For example: (last visited Mar. 4, 2024)."),
                );
            }
        }
    }

    for f in findings {
        ctx.push(f);
    }
}

/// The spaces an ellipsis may be set with. 7.8 asks for a nonbreaking space between the
/// points, so that a line break cannot split them, and the points of a correctly typed
/// ellipsis are as often joined by U+00A0 as by a space.
fn is_point_space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}' | '\u{2007}')
}

/// A run of ellipsis points: periods, or the single character `…`, each separated from the
/// next by nothing or by one space.
struct Points {
    start: usize,
    end: usize,
    /// Points, counting `…` as the three it stands for.
    count: usize,
    /// Contains `…`.
    glyph: bool,
    /// Two points somewhere touch.
    tight: bool,
}

fn point_runs(body: &str) -> Vec<Points> {
    let mut out = Vec::new();
    let mut chars = body.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '.' && c != '\u{2026}' {
            continue;
        }
        let mut run = Points {
            start: i,
            end: i + c.len_utf8(),
            count: if c == '.' { 1 } else { 3 },
            glyph: c != '.',
            tight: false,
        };
        loop {
            let rest = &body[run.end..];
            let mut it = rest.chars();
            let (gap, next) = match it.next() {
                Some(s) if is_point_space(s) => (s.len_utf8(), it.next()),
                n => (0, n),
            };
            let Some(p @ ('.' | '\u{2026}')) = next else {
                break;
            };
            run.tight |= gap == 0;
            run.glyph |= p != '.';
            run.count += if p == '.' { 1 } else { 3 };
            run.end += gap + p.len_utf8();
            // Keep the outer iterator in step with the run.
            while chars.peek().is_some_and(|&(j, _)| j < run.end) {
                chars.next();
            }
        }
        out.push(run);
    }
    out
}

/// ALWD 7.8–7.9 on the ellipses inside one quotation.
///
/// 7.8 builds an ellipsis from three periods with a space between each pair, and puts a
/// space on either side of the whole. That rules out more than `right...rooted`: ` ... `
/// with spaces around it, `. . .rooted` with none after, and `…`, the one character a word
/// processor puts in place of three typed periods, which 7.8 warns may have to be undone
/// by hand. Four points are the sentence's own period and an ellipsis,
/// `intrusion. . . . The` (7.9(c)) or `a fundamental right . . . .”` (7.9(b)). And
/// 7.9(a) forbids an ellipsis as the first thing inside a quotation.
///
/// The replacement offered is built from what surrounds the points, so applying it leaves
/// one space either side and no more: a fixed ` . . . ` over the points alone turned
/// `right... rooted` into `right . . .  rooted`, and `intrusion....The` into
/// `intrusion . . . .The`.
fn check_ellipses(findings: &mut Vec<Finding>, block: usize, text: &str, q: &Quote) {
    let body = &text[q.start..q.end];
    for run in point_runs(body) {
        // One or two periods are an abbreviation or a typo, not an omission.
        if run.count < 3 && !run.glyph {
            continue;
        }
        let before = &body[..run.start];
        let after = &body[run.end..];
        let ws_before = before.len() - before.trim_end().len();
        let ws_after = after.len() - after.trim_start().len();
        let attached = ws_before == 0 && !before.is_empty();
        let at_close = after.trim().is_empty();
        let spaced_after = ws_after > 0;

        if before.trim().is_empty() {
            findings.push(
                Finding::new(
                    ids::ELLIPSIS_FORM,
                    block,
                    q.start + run.start..q.start + run.end + ws_after,
                    "a quotation never begins with an ellipsis",
                )
                .suggest("")
                .note("ALWD 7.9(a): no ellipsis at the very start of a quoted passage."),
            );
            continue;
        }

        let well_formed = !run.glyph
            && !run.tight
            && (spaced_after || at_close)
            && match run.count {
                3 => !attached,
                4 => true,
                _ => false,
            };
        if well_formed {
            continue;
        }

        let replacement = if at_close {
            " . . . ."
        } else if run.count >= 4 && attached {
            ". . . . "
        } else if run.count >= 4 {
            " . . . . "
        } else {
            " . . . "
        };
        let start = if attached {
            run.start
        } else {
            run.start - ws_before
        };
        let mut f = Finding::new(
            ids::ELLIPSIS_FORM,
            block,
            q.start + start..q.start + run.end + ws_after,
            "an omission inside a quotation is three spaced points, with a space before and \
             after",
        )
        .suggest(replacement);
        if at_close {
            f = f.note(
                "At the end of a quoted sentence the ellipsis is followed by the sentence's own \
                 punctuation, which it does not replace (ALWD 7.9(b)); at the end of a quoted \
                 phrase, no ellipsis at all (7.10(a)).",
            );
        } else if run.glyph {
            f = f.note(
                "\"…\" is the single character a word processor substitutes for three typed \
                 periods; ALWD 7.8 says to override it.",
            );
        }
        findings.push(f);
    }
}

/// A citation that supports a quotation must give the page the quotation is on.
fn check_quotation_pincites(
    ctx: &RuleContext,
    findings: &mut Vec<Finding>,
    block: usize,
    quotes: &[Quote],
    citations: &[Citation],
) {
    let text = ctx.block_text(block);
    let min_words = ctx.config.options.quotation_min_words_for_pincite;
    for q in quotes {
        if q.words < min_words {
            continue;
        }
        // The supporting citation is the first one starting within a short window after
        // the closing quotation mark — or its label, which is not prose between the two.
        let Some((ci, cite)) = citations.iter().enumerate().find(|(_, c)| {
            c.block == block && c.lead_end() >= q.end && c.lead_end().saturating_sub(q.end) <= 4
        }) else {
            continue;
        };
        let _ = text;
        let missing = match &cite.kind {
            CiteKind::Case(case) => case.pincite.is_none() && case.page.is_some(),
            // A bare `Id.` means the same page as the citation before it, so it is a
            // complete pinpoint whenever that citation had one.
            CiteKind::Id(i) => {
                i.pincite.is_none()
                    && !citations[..ci]
                        .iter()
                        .rev()
                        .find(|c| !c.nested && !matches!(c.kind, CiteKind::Url(_)))
                        .is_some_and(|prev| match &prev.kind {
                            CiteKind::Case(c) => c.pincite.is_some(),
                            CiteKind::Id(p) => p.pincite.is_some(),
                            CiteKind::Supra(sp) => sp.pincite.is_some(),
                            _ => false,
                        })
            }
            _ => false,
        };
        if missing {
            findings.push(Finding::new(
                ids::PINCITE_MISSING_FOR_QUOTATION,
                block,
                cite.start..cite.end,
                "give the page the quotation appears on",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::find_quotes;

    #[test]
    fn finds_straight_and_curly_quotes() {
        let q = find_quotes("The court said \"a fundamental right\" and stopped.");
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].words, 3);

        let q = find_quotes("It was \u{201c}plainly wrong\u{201d} in the end.");
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].words, 2);
    }

    #[test]
    fn unmatched_quotes_do_not_panic() {
        assert!(find_quotes("\"one").is_empty());
        assert_eq!(find_quotes("\"one\" two \"three").len(), 1);
        assert!(find_quotes("\u{201d}stray close").is_empty());
    }

    #[test]
    fn ellipsis_points_are_not_words_and_em_dashes_divide_them() {
        // ALWD 7.8: an ellipsis is "three spaced points", standing for words left out.
        let q = find_quotes("\u{201c}any city, county, . . . or assessment jurisdiction\u{201d}");
        assert_eq!(q[0].words, 6);
        let q = find_quotes("\"the end . . . .\"");
        assert_eq!(q[0].words, 2);
        // A closed-up em dash runs two words together; a spaced one is not a word.
        let q = find_quotes("\"broadly\u{2014}which it often is \u{2014} and so\"");
        assert_eq!(q[0].words, 7);
        // Section symbols and empty brackets carry no word of their own.
        let q = find_quotes("\"under \u{a7} 1983 [] alone\"");
        assert_eq!(q[0].words, 3);
    }

    /// Each ellipsis finding in `text`'s quotations, applied on its own.
    fn fixed(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for q in find_quotes(text) {
            let mut findings = Vec::new();
            super::check_ellipses(&mut findings, 0, text, &q);
            for f in findings {
                let mut t = text.to_string();
                t.replace_range(f.range.clone(), f.suggestion.as_deref().unwrap_or("?"));
                out.push(t);
            }
        }
        out
    }

    #[test]
    fn ellipses_are_respaced_from_what_surrounds_them() {
        // ALWD 7.8: three spaced points, with one space before them and one after.
        for bad in [
            "\"right...rooted\"",
            "\"right ... rooted\"",
            "\"right... rooted\"",
            "\"right ...rooted\"",
            "\"right . . .rooted\"",
            "\"right. . .rooted\"",
            "\"right\u{2026}rooted\"",
            "\"right \u{2026} rooted\"",
        ] {
            assert_eq!(fixed(bad), vec!["\"right . . . rooted\""], "{bad}");
        }
        // 7.9(c): the prior sentence's period, the ellipsis, one space.
        assert_eq!(
            fixed("\"the intrusion....The reporters\""),
            vec!["\"the intrusion. . . . The reporters\""]
        );
        // 7.9(b): at the end of a quoted sentence, the ellipsis and then the period.
        assert_eq!(
            fixed("\"a fundamental right...\""),
            vec!["\"a fundamental right . . . .\""]
        );
        // The guide's own 7.9(c) question: `do . . . ? [T]he`.
        assert_eq!(
            fixed("\"to do\u{2026}? [T]he\""),
            vec!["\"to do . . . ? [T]he\""]
        );
        // 7.9(a): no ellipsis as the first thing a quotation holds.
        assert_eq!(fixed("\"...the right\""), vec!["\"the right\""]);
        assert_eq!(fixed("\". . . the right\""), vec!["\"the right\""]);
    }

    #[test]
    fn correct_ellipses_and_abbreviations_are_left_alone() {
        for good in [
            "\"right . . . rooted\"",
            // 7.8 asks for nonbreaking spaces between the points.
            "\"right\u{a0}.\u{a0}.\u{a0}.\u{a0}rooted\"",
            "\"the intrusion. . . . The reporters\"",
            "\"a fundamental right . . . .\"",
            "\"to do . . . ? [T]he\"",
            "\"and then . . . leave,\"",
            // A spaced ellipsis closing a quoted phrase is 7.10(a)'s business, not spacing.
            "\"and then . . .\"",
            "\"under 42 U.S.C. \u{a7} 1983 and the U.S. Constitution\"",
            "\"Id. at 5. . . . The\"",
        ] {
            assert!(fixed(good).is_empty(), "{good}");
        }
    }

    #[test]
    fn multiple_quotes_in_one_block() {
        let q = find_quotes("\"a b\" then \"c d e\"");
        assert_eq!(q.len(), 2);
        assert_eq!(q[1].words, 3);
    }
}
