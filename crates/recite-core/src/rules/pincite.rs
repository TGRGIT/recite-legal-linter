//! Pinpoint-citation rules: pages that cannot exist, spans that run backwards, elided
//! digits, and `at` used in the wrong kind of citation.

use std::ops::Range;

use regex::{Match, Regex};

use super::{ids, Finding, RuleContext};
use crate::parse::{CaseCite, CiteKind, PinPart, Pincite, SpanJoiner, Spanned};

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let chains = ctx.chains();
    for (idx, cite) in citations.iter().enumerate() {
        match &cite.kind {
            CiteKind::Case(case) => check(ctx, cite.block, case, chains.chain_has_year[idx]),
            // A backwards or elided span after `Id.` or `supra` is exactly as wrong as
            // one after a reporter.
            //
            // So is a star page written wrongly: `Id. at *4–*5` keeps a star 12.3 drops,
            // and `Id. at *4, 9` drops one 12.4 keeps. Both are visible in the pinpoint
            // alone; whether the antecedent wanted stars at all is not, and is left alone.
            CiteKind::Id(i) => {
                if let Some(p) = i.pincite.as_ref() {
                    check_page_abbreviation(ctx, cite.block, p);
                    check_spans(ctx, cite.block, p);
                    check_star_forms(ctx, cite.block, p);
                }
            }
            CiteKind::Supra(sp) => {
                if let Some(p) = sp.pincite.as_ref() {
                    // A `supra` with nothing named before it and no note is the
                    // document's pointer to its own page, which 17.2(a)FN writes with
                    // `p.`: `supra p. 12`. Deleting the `p.` of `supra at p. 12` left
                    // `supra at 12`, a short form of nothing.
                    if sp.name.is_some() || sp.note.is_some() {
                        check_page_abbreviation(ctx, cite.block, p);
                    }
                    check_spans(ctx, cite.block, p);
                    check_star_forms(ctx, cite.block, p);
                }
            }
            _ => {}
        }
    }
}

fn check(ctx: &RuleContext, block: usize, case: &CaseCite, chain_has_year: bool) {
    let Some(pin) = case.pincite.as_ref() else {
        return;
    };
    let range = pin.start..pin.end;

    // `A Juvenile, 334 N.E.2d 617 at 629` is not a full citation with a stray `at`. A bare
    // party name and no year is the shape the scanner marks `name_is_short` and
    // court_date.rs reads as a short form, and in a short form the `at` is right: what is
    // wrong is the first page it kept, which `shortform-initial-page` reports. Deleting
    // the `at` here would leave `617 629`. A year anywhere in the parallel chain makes it
    // a full citation again, and this rule's. The test is `shortform-initial-page`'s own,
    // so that every citation this rule leaves alone is one that rule reports.
    //
    // Two short forms do not have that shape and still arrive here as full citations:
    // `In re Gault, 387 U.S. 1 at 30`, and the nameless second member of `Lopiano, 60
    // Mass. App. Ct. 723 at 726, 805 N.E.2d 522 at 525`. Both are documented limits.
    let short = case.short_form || super::shortform::keeps_initial_page(ctx, case, chain_has_year);
    if pin.used_at && !short {
        if let Some(page) = case.page.as_ref() {
            check_at_in_full_cite(ctx, block, page, pin);
        }
    }

    check_page_abbreviation(ctx, block, pin);
    check_star_pages(ctx, block, case, pin);

    // A database citation's "page" is a document number (`2005 WL 123456`), and a public
    // domain citation's is an opinion number; neither is a page the pinpoint can precede.
    if let Some(first_page) = case
        .page
        .as_ref()
        .map(|p| p.value)
        .filter(|_| !case.public_domain && !case.database && !case.neutral)
    {
        for part in &pin.parts {
            if let Some(p) = part.first_page() {
                if p < first_page {
                    ctx.push(Finding::new(
                        ids::PINCITE_BEFORE_FIRST_PAGE,
                        block,
                        range,
                        format!(
                            "pinpoint page {p} precedes page {first_page}, where the opinion begins"
                        ),
                    ));
                    break;
                }
            }
        }
    }

    check_spans(ctx, block, pin);
}

/// ALWD 19.5(b): in a full citation the pinpoint follows the initial page after a comma
/// and a space. No `at`.
///
/// What the correction is depends on what the `at` stands in for. `113, at 164` has its
/// comma, and loses only the word. `113 at 164` has none, and deleting the word alone
/// leaves `113 164` — which no longer reads as a pinpoint at all, so the citation ends
/// at 113 and the next lint reports a missing date. There the span runs from the first
/// page, and the comma is the replacement.
fn check_at_in_full_cite(ctx: &RuleContext, block: usize, page: &Spanned<u32>, pin: &Pincite) {
    const MESSAGE: &str = "a full citation gives the pinpoint page after a comma, without \"at\"";
    let Some((at_start, at_end)) = pin.at_range else {
        // The scanner saw an `at` but kept no span for it. Pointing at the pinpoint is
        // still right; offering to delete it would delete the page.
        ctx.push(Finding::new(
            ids::PINCITE_AT_IN_FULL_CITE,
            block,
            pin.start..pin.end,
            MESSAGE,
        ));
        return;
    };
    let has_comma = ctx
        .block_text(block)
        .get(page.end..at_start)
        .is_some_and(|gap| gap.contains(','));
    let (span, fix) = if has_comma {
        (at_start..at_end, "")
    } else {
        (page.end..at_end, ", ")
    };
    ctx.push(Finding::new(ids::PINCITE_AT_IN_FULL_CITE, block, span, MESSAGE).suggest(fix));
}

/// Rule 12.1(c): a citation's page numbers take no `p.` or `pp.` in front of them. Those
/// belong only to a document's cross-references to its own pages.
fn check_page_abbreviation(ctx: &RuleContext, block: usize, pin: &Pincite) {
    if let Some((s, e)) = pin.page_abbrev {
        let written = ctx.block_text(block)[s..e].trim().to_string();
        ctx.push(
            Finding::new(
                ids::PINCITE_PAGE_ABBREVIATION,
                block,
                s..e,
                format!("drop {written:?} before the page number; a citation gives the page alone"),
            )
            .suggest(""),
        );
    }
}

/// Star pagination. Rule 12.5(d): a pinpoint in a source with no print counterpart takes
/// "at", a space, one asterisk and the page; 12.3 drops the star before the concluding
/// number of a span; 12.4 keeps it before each scattered page. Rule 12.5(b)–(c): a pinpoint
/// to a print reporter omits the asterisks a database displays for it.
fn check_star_pages(ctx: &RuleContext, block: usize, case: &CaseCite, pin: &Pincite) {
    let range = pin.start..pin.end;
    let raw = pin.raw.trim();
    // A database that numbers an opinion's paragraphs is pinpointed to the paragraph,
    // `2020 WL 123456, ¶ 12`, as 19.5(c) pinpoints any opinion that numbers them; a star
    // belongs to a page, and `*¶ 12` is nothing.
    if case.database && raw.starts_with('\u{b6}') {
        return;
    }
    if case.database {
        if !raw.starts_with('*') {
            ctx.push(
                Finding::new(
                    ids::PINCITE_STAR_PAGE,
                    block,
                    range,
                    format!("a database pinpoint is a star page: at *{raw}"),
                )
                .suggest(format!("*{raw}")),
            );
            return;
        }
        check_star_forms(ctx, block, pin);
    } else if !case.public_domain && !case.reporter_unknown && raw.contains('*') {
        ctx.push(
            Finding::new(
                ids::PINCITE_STAR_PAGE,
                block,
                range,
                "omit the asterisks a database shows for a print reporter's pages",
            )
            .suggest(raw.replace("* ", "").replace('*', "")),
        );
    }
}

/// 12.3 drops the star before a span's concluding number, `*4–5`; 12.4 keeps it before
/// each scattered page, `*88, *91`. For a pinpoint that is a star page already.
fn check_star_forms(ctx: &RuleContext, block: usize, pin: &Pincite) {
    let raw = pin.raw.trim();
    if !raw.starts_with('*') {
        return;
    }
    // 12.5(a): a single star, set hard against the page number it marks. `**3` and
    // `* 3` are both what a database's display or a careless paste leaves behind.
    let marker = raw.len() - raw.trim_start_matches(['*', ' ', '\t']).len();
    if &raw[..marker] != "*" {
        ctx.push(
            Finding::new(
                ids::PINCITE_STAR_PAGE,
                block,
                pin.start..pin.start + marker,
                "a star page is one asterisk, closed up to the page number: *3",
            )
            .suggest("*"),
        );
    }
    if let Some(m) = star_before_concluding().find(raw) {
        let s = pin.start + m.start();
        ctx.push(
            Finding::new(
                ids::PINCITE_STAR_PAGE,
                block,
                s..s + m.as_str().len(),
                "drop the star before the concluding number of a span: *4\u{2013}5, not *4\u{2013}*5",
            )
            .suggest(m.as_str().rsplit_once('*').map(|(a, b)| format!("{a}{b}")).unwrap_or_default()),
        );
    }
    // Scattered pages after the first each keep their star.
    let mut offset = 0usize;
    for (i, chunk) in raw.split(',').enumerate() {
        let t = chunk.trim_start();
        if i > 0 && t.starts_with(|c: char| c.is_ascii_digit()) {
            let s = pin.start + offset + (chunk.len() - t.len());
            let n: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
            ctx.push(
                Finding::new(
                    ids::PINCITE_STAR_PAGE,
                    block,
                    s..s + n.len(),
                    format!("each scattered star page keeps its star: *{n}"),
                )
                .suggest(format!("*{n}")),
            );
        }
        offset += chunk.len() + 1;
    }
}

fn star_before_concluding() -> &'static Regex {
    regex!(r"\*[0-9]+\s*[-\x{2013}]\s*\*[0-9]+")
}

/// Where in the document the part of a pinpoint matching `pattern` lies, so that a
/// finding about one span or one run of pages covers that and nothing else.
///
/// A suggestion replaces exactly the text its finding spans. Spanning the whole pinpoint
/// while suggesting only the corrected span — `152, 164, 165` replaced by `164-65` —
/// deleted page 152 for whoever applied it. `None` where the text cannot be found, and the
/// caller then falls back to the whole pinpoint with no suggestion.
///
/// Found by walking the pinpoint's numbers rather than by compiling a pattern for each
/// one: a pattern per finding was a regex compiled per finding, and on a brief with many
/// of them that was most of what the pinpoint rules cost.
fn locate(
    ctx: &RuleContext,
    block: usize,
    pin: &Pincite,
    want: Wanted<'_>,
) -> Option<Range<usize>> {
    let raw = pin.raw.as_str();
    let numbers: Vec<Match<'_>> = regex!(r"\b[0-9]+\b").find_iter(raw).collect();
    let found = match want {
        // The pages of a run, separated by commas: `164, 165`.
        Wanted::Run(pages) => numbers.windows(pages.len()).find_map(|w| {
            let same = w
                .iter()
                .zip(pages)
                .all(|(m, p)| m.as_str() == p.to_string());
            let commas = w
                .windows(2)
                .all(|pair| raw[pair[0].end()..pair[1].start()].trim() == ",");
            (same && commas).then(|| (w[0].start(), w[w.len() - 1].end()))
        }),
        // A span as written: `164-165`, `164 – 65`, `164 to 165`.
        Wanted::Span { from, to_raw } => numbers.iter().find_map(|m| {
            if m.as_str() != from.to_string() {
                return None;
            }
            let rest = &raw[m.end()..];
            let joiner = regex!(r"^\s*(?:-|\x{2013}|\x{2014}|to)\s*").find(rest)?;
            let tail = rest[joiner.end()..].strip_prefix(to_raw)?;
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let bounded = !to_raw.ends_with(word) || !tail.starts_with(word);
            bounded.then(|| (m.start(), m.end() + joiner.end() + to_raw.len()))
        }),
    };
    let (start, end) = found?;
    let range = pin.start + start..pin.start + end;
    // The pinpoint's raw text starts where the pinpoint does; make sure of it before
    // trusting an offset into it.
    (ctx.block_text(block).get(range.clone()) == Some(&raw[start..end])).then_some(range)
}

/// What `locate` looks for in a pinpoint.
#[derive(Clone, Copy)]
enum Wanted<'pin> {
    /// Consecutive pages written as a list.
    Run(&'pin [u32]),
    /// A span from `from` to the concluding number as written.
    Span { from: u32, to_raw: &'pin str },
}

/// A finding at `located` with `fix` as its suggestion, or, where the text could not be
/// located, at the whole pinpoint with no suggestion at all.
fn push_located(
    ctx: &RuleContext,
    pin: &Pincite,
    located: Option<Range<usize>>,
    finding: impl FnOnce(Range<usize>) -> Finding,
    fix: String,
) {
    match located {
        Some(range) => ctx.push(finding(range).suggest(fix)),
        None => ctx.push(finding(pin.start..pin.end)),
    }
}

/// The joiner a span was written with, for a suggestion that keeps it: 12.3 and Sidebar
/// 12.2 use the hyphen and the en dash "interchangeably". `to` is for hyphenated page
/// numbers, which a contracted span is not, and the em dash 12.3 does not offer; both
/// become a hyphen.
fn joiner_text(joiner: SpanJoiner) -> &'static str {
    match joiner {
        SpanJoiner::EnDash => "\u{2013}",
        SpanJoiner::To | SpanJoiner::Hyphen | SpanJoiner::EmDash => "-",
    }
}

/// A span's concluding number as 12.3 writes it: the digits it repeats from the first
/// number are dropped, and its last two digits are kept. Where the two numbers differ
/// above the last two digits — `199` and `200` — there is nothing repetitious to drop,
/// and the number is kept whole: `199-00` is a span that runs backwards.
fn concluding(from: u32, to: u32) -> String {
    if from >= 100 && from / 100 == to / 100 {
        format!("{:02}", to % 100)
    } else {
        to.to_string()
    }
}

/// Span checks shared by every kind of pinpoint citation.
fn check_spans(ctx: &RuleContext, block: usize, pin: &Pincite) {
    let range = pin.start..pin.end;
    // Rule 12.3: pages that run consecutively are written as a span. The comma list of
    // Rule 12.4 is for pages that do not. Only directly adjacent pages are compared, so
    // `98 n.5, 99` — where a footnote reference intervenes — is left alone. A run of three
    // or more is one span, `164, 165, 166` to `164-66`, and one finding.
    let mut i = 0;
    while i < pin.parts.len() {
        let PinPart::Page(a) = pin.parts[i] else {
            i += 1;
            continue;
        };
        let mut b = a;
        let mut j = i;
        while let Some(PinPart::Page(next)) = pin.parts.get(j + 1) {
            if *next != b + 1 {
                break;
            }
            b = *next;
            j += 1;
        }
        if j > i {
            let span = format!("{a}-{}", concluding(a, b));
            let run: Vec<u32> = (a..=b).collect();
            let located = locate(ctx, block, pin, Wanted::Run(&run));
            let message = if j - i == 1 {
                format!("pages {a} and {b} are consecutive; write them as the span {span}")
            } else {
                format!("pages {a} to {b} are consecutive; write them as the span {span}")
            };
            push_located(
                ctx,
                pin,
                located,
                |r| Finding::new(ids::CONSECUTIVE_PAGES_LISTED, block, r, message),
                span,
            );
        }
        i = j + 1;
    }
    for part in &pin.parts {
        if let PinPart::Conjunction { word, .. } = part {
            // `164, and 170` and `164 and 170` alike become `164, 170`.
            let fixed = pin
                .raw
                .replace(&format!(", {word} "), ", ")
                .replace(&format!(" {word} "), ", ");
            ctx.push(
                Finding::new(
                    ids::NONCONSECUTIVE_PAGES_CONJUNCTION,
                    block,
                    range.clone(),
                    format!("separate non-consecutive pages with a comma, not {word:?}"),
                )
                .suggest(fixed),
            );
        }
        let PinPart::Span {
            from,
            to_raw,
            to,
            elided,
            joiner,
        } = part
        else {
            continue;
        };
        let written = || {
            locate(
                ctx,
                block,
                pin,
                Wanted::Span {
                    from: *from,
                    to_raw: to_raw.as_str(),
                },
            )
        };
        // Sidebar 12.2: the em dash is the width of an M and denotes no span of numbers.
        // Rule 12.3 offers the hyphen, the en dash and the word "to", and nothing else.
        if *joiner == SpanJoiner::EmDash {
            push_located(
                ctx,
                pin,
                written(),
                |r| {
                    Finding::new(
                        ids::PAGE_SPAN_EM_DASH,
                        block,
                        r,
                        format!("join a page span with a hyphen or an en dash, not an em dash: {from}\u{2014}{to_raw}"),
                    )
                },
                format!("{from}-{to_raw}"),
            );
        }
        if to < from {
            ctx.push(Finding::new(
                ids::PINCITE_INVERTED_RANGE,
                block,
                range.clone(),
                format!("page span {from}\u{2013}{to_raw} runs backwards"),
            ));
            continue;
        }
        let join = joiner_text(*joiner);
        // ALWD 12.3: in a span of pages numbered 100 or higher, drop the repetitious
        // digits from the concluding number and keep only its last two. Only report the
        // contraction where it is unambiguous — where the two numbers agree on every
        // digit but the last two — so a span crossing a hundred boundary is left alone.
        // The same rule read the other way: exactly two digits are retained, so a span
        // contracted to one digit has gone too far and no longer reads unambiguously.
        if *elided && *from >= 100 && to_raw.len() == 1 {
            let short = concluding(*from, *to);
            push_located(
                ctx,
                pin,
                written(),
                |r| {
                    Finding::new(
                        ids::PAGE_RANGE_OVER_ELIDED,
                        block,
                        r,
                        format!(
                            "a page span keeps the last two digits of the concluding number: {from}-{short}, not {from}-{to_raw}"
                        ),
                    )
                },
                format!("{from}{join}{short}"),
            );
        }
        // Elided only in part counts too: `1736–738` keeps a repetitious 7.
        let repeats = !*elided || to_raw.len() > 2;
        if repeats && *from >= 100 && *to >= 100 && from / 100 == to / 100 {
            let short = to % 100;
            push_located(
                ctx,
                pin,
                written(),
                |r| {
                    Finding::new(
                        ids::PAGE_RANGE_ABBREVIATED,
                        block,
                        r,
                        format!(
                            "drop the repetitious digits from a page span: {from}-{short:02}, not {from}-{to_raw}"
                        ),
                    )
                },
                format!("{from}{join}{short:02}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parse::{self, PinPart};

    #[test]
    fn inversion_detection_survives_elision() {
        // 170-64 elides to 164, which is lower than 170: a genuine inversion.
        let parts = parse::parse_pincite_parts("170-64");
        match &parts[0] {
            PinPart::Span { from, to, .. } => {
                assert_eq!(*from, 170);
                assert_eq!(*to, 164);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
