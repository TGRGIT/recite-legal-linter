//! Statute and regulation rules.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use regex::Regex;

use super::{ids, Finding, RuleContext};
use crate::catalog::Schema;
use crate::parse::{CiteKind, CodeKind, StatuteCite};
use crate::rules::quotes;
use crate::{data, parse};

/// Titles of the United States Code.
///
/// The Code runs to title 54. Title 53 is reserved and has never been used. Title 34 was
/// the repealed "Navy" title until 2017, when the Office of the Law Revision Counsel
/// re-established it as "Crime Control and Law Enforcement" — `34 U.S.C. § 12601`, the
/// pattern-or-practice provision, is cited constantly, so it must not be reported.
fn usc_title_ok(title: u32) -> bool {
    (1..=54).contains(&title) && title != 53
}

fn cfr_title_ok(title: u32) -> bool {
    (1..=50).contains(&title)
}

/// Everything before the section symbol, as the citation would be written: the title
/// number if there is one, the code name, and the chapter, title or article if the code
/// addresses its sections through one. It ends in a space, so a caller can append the
/// symbol straight onto it.
fn head(st: &StatuteCite) -> String {
    let mut out = String::new();
    if let Some(title) = st.title.as_ref() {
        out.push_str(&title.value.to_string());
        out.push(' ');
    }
    out.push_str(&st.code.value);
    out.push(' ');
    if let Some(div) = st.divider.as_ref() {
        out.push_str(&div.word.value);
        out.push(' ');
        out.push_str(&div.number.value);
        // ALWD App. 1 puts a comma between the subdivision and the section in every one
        // of the fifteen templates that carries both.
        out.push_str(", ");
    }
    out
}

fn canonical_code(raw: &str) -> Option<&'static str> {
    match data::abbreviation_key(raw).as_str() {
        "usc" => Some("U.S.C."),
        "usca" => Some("U.S.C.A."),
        "uscs" => Some("U.S.C.S."),
        "cfr" => Some("C.F.R."),
        _ => None,
    }
}

/// The kind of a subdivision, as far as a list item can stand in for it.
///
/// Lower-case Roman numerals are told apart from letters, because a section numbers its
/// levels alternately with both: in `1961(a)(ii), (b)` the `(b)` stands in for the `(a)`,
/// not for the `(ii)`. A lone `i`, `v` or `x` is either, and is read by where it stands:
/// a numeral under a letter, `(h)(i)`, and a letter anywhere else, `1961(h), (i)`. A list
/// item has nowhere to stand, so a lone `(i)` there answers to a letter or a numeral,
/// whichever comes last.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Subdivision {
    Digits,
    Letter {
        upper: bool,
    },
    Roman {
        upper: bool,
    },
    /// A lone `i`, `v` or `x` in a list item.
    Either {
        upper: bool,
    },
}

impl Subdivision {
    /// The subdivision whose parenthesis opens at byte `open` of `s`, read against the one
    /// closed up in front of it.
    fn at(s: &str, open: usize) -> Option<Self> {
        let inner = s.get(open + 1..)?.split(')').next()?;
        let first = inner.chars().next()?;
        if inner.chars().all(|c| c.is_ascii_digit()) {
            return Some(Self::Digits);
        }
        if !inner.chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        let upper = first.is_ascii_uppercase();
        let roman = inner
            .chars()
            .all(|c| matches!(c.to_ascii_lowercase(), 'i' | 'v' | 'x'));
        if !roman {
            return Some(Self::Letter { upper });
        }
        if inner.len() > 1 {
            return Some(Self::Roman { upper });
        }
        if open == 0 {
            return Some(Self::Either { upper });
        }
        // A lone numeral-letter closed up after a letter of the same case is a numeral.
        let before = s[..open]
            .rfind('(')
            .filter(|_| s[..open].ends_with(')'))
            .and_then(|b| Self::at(&s[..open], b));
        Some(match before {
            Some(Self::Letter { upper: u }) if u == upper => Self::Roman { upper },
            _ => Self::Letter { upper },
        })
    }

    /// Can a list item of kind `item` stand in for a subdivision of this kind?
    fn answers(self, item: Option<Self>) -> bool {
        match (self, item) {
            (_, None) => false,
            (Self::Letter { upper } | Self::Roman { upper }, Some(Self::Either { upper: u })) => {
                upper == u
            }
            (k, Some(i)) => k == i,
        }
    }
}

/// The provisions a list of subdivisions goes on to name after its first, each spelled out
/// against the one before it: `250.2(1)(a), (c)` goes on to `250.2(1)(c)`, and
/// `2000e-5(e), (g)(2)(B)` to `2000e-5(g)(2)(B)`.
///
/// They have been given in full too, so a later `Model Penal Code § 250.2(1)(c)` after
/// `Model Penal Code § 250.2(1)(a), (c) (A.L.I. 1962)` is a short form and is not asked
/// for the parenthetical again. A subdivision in the list stands in for the last one
/// before it of the same kind — digits, letters or Roman numerals, in lower or upper case
/// (see [`Subdivision`]) — and one with nothing of its kind to stand in for is not guessed
/// at: a provision wrongly counted as given costs a missed finding, never a false one.
fn further_provisions(number: &str) -> Vec<String> {
    let mut items = number.split(',').map(str::trim);
    let mut prev = items.next().unwrap_or_default().to_string();
    let mut out = Vec::new();
    for item in items {
        // A list of SECTIONS is counted whole, by `parse::first_provision`.
        if !item.starts_with('(') {
            break;
        }
        // Against the start of a span, the `(a)` of `(a)–(c)`.
        let from = prev
            .char_indices()
            .find(|&(i, c)| matches!(c, '-' | '\u{2013}' | '\u{2014}') && prev[..i].ends_with(')'))
            .map_or(prev.as_str(), |(i, _)| &prev[..i]);
        let Some(at) = from.rmatch_indices('(').map(|(i, _)| i).find(|&i| {
            Subdivision::at(from, i).is_some_and(|k| k.answers(Subdivision::at(item, 0)))
        }) else {
            break;
        };
        prev = format!("{}{item}", &from[..at]);
        out.push(prev.clone());
    }
    out
}

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let mut covered: Vec<(usize, usize, usize)> = Vec::new();
    // A provision already given in full is afterwards repeated in short form, and a short
    // form carries no parenthetical of its own. Only the first reference to a given
    // regulation in the document is asked for the edition year.
    let mut seen: HashSet<(u32, String, String, String)> = HashSet::new();
    let mut quotes = HashMap::new();
    for cite in citations {
        let CiteKind::Statute(st) = &cite.kind else {
            continue;
        };
        covered.push((cite.block, cite.start, cite.end));
        // Everything that says which provision it is. The number alone is not enough:
        // `EC 1-1` and `DR 1-1` are different provisions of the Model Code, and so are
        // `ch. 272, § 53` and `ch. 93, § 53` of the Massachusetts General Laws.
        let within = format!(
            "{}|{}",
            st.pinpoint_prefix
                .as_ref()
                .map_or(String::new(), |p| data::abbreviation_key(&p.value)),
            st.divider.as_ref().map_or(String::new(), |d| format!(
                "{}{}",
                data::abbreviation_key(&d.word.value),
                data::abbreviation_key(&d.number.value)
            )),
        );
        let title = st.title.as_ref().map_or(0, |t| t.value);
        let code = data::abbreviation_key(&st.code.value);
        // A model code is keyed by the code alone. ALWD 30.4(b)FN calls for the full
        // citation again only when no citation of the guideline, code or act — full,
        // short or id. — appears in the same footnote or in the five before it. recite
        // does not count footnotes, so it applies the weaker test of whether the code has
        // been cited anywhere earlier in the document. The test is the CODE, not the
        // provision, so after `Model Penal Code § 2.06(3)(a)(ii) (A.L.I. 1962)` a short
        // `Model Penal Code § 2.06(3)(a)(i)`, a different subdivision, takes no
        // parenthetical. Keyed by provision, that short form drew an error.
        // A C.F.R. citation stays keyed by provision: 25.1(d) dates each regulation.
        let provision = if st.kind == CodeKind::Model {
            String::new()
        } else {
            data::abbreviation_key(parse::first_provision(&st.number.value))
        };
        let within_key = if st.kind == CodeKind::Model {
            String::new()
        } else {
            within.clone()
        };
        let first_reference = seen.insert((title, code.clone(), within_key, provision));
        // The rest of a list of subdivisions is given in full as well, but it is the first
        // provision alone that makes this a first reference or a short form.
        for further in further_provisions(&st.number.value) {
            seen.insert((
                title,
                code.clone(),
                within.clone(),
                data::abbreviation_key(&further),
            ));
        }
        // A citation inside a quotation is the source's, reproduced as it stands (ALWD
        // 6.2), whatever its spacing and symbols — the reasoning the stray-symbol pass
        // below already follows. The rules here suggested rewriting quoted text.
        if quoted(ctx, &mut quotes, cite.block, cite.start, cite.end) {
            continue;
        }
        check(ctx, cite.block, st, first_reference);
    }
    check_stray_section_symbols(ctx, &covered, &mut quotes);
    check_at_before_symbol(ctx, &mut quotes);
}

/// Does the paragraph hold a section or paragraph symbol? Asked of every paragraph by
/// each pass over stray symbols. A search for either of two characters decodes the whole
/// text to answer; a search for one is a byte search, and an ASCII paragraph, which most
/// are, says no a word at a time.
fn has_symbol(text: &str) -> bool {
    !text.is_ascii() && (text.contains('\u{a7}') || text.contains('\u{b6}'))
}

/// Whether `start..end` in `block` lies inside a quotation, the quotations of each
/// paragraph found once and only for a paragraph that asks.
fn quoted(
    ctx: &RuleContext,
    cache: &mut HashMap<usize, Vec<Range<usize>>>,
    block: usize,
    start: usize,
    end: usize,
) -> bool {
    cache
        .entry(block)
        .or_insert_with(|| {
            quotes::find_quotes(ctx.block_text(block))
                .into_iter()
                .map(|q| q.start..q.end)
                .collect()
        })
        .iter()
        .any(|r| r.start <= start && end <= r.end)
}

fn check(ctx: &RuleContext, block: usize, st: &StatuteCite, first_reference: bool) {
    // Where the citation itself begins. `42 U.S.C. § 1983` starts at the title number;
    // `Mass. Gen. Laws ch. 272, § 53` has no title number and starts at the name. Every
    // suggestion below that rewrites the whole citation has to span from here, or it
    // splices its replacement in beside what it was meant to replace.
    let cite_start = st.title.as_ref().map_or(st.code.start, |t| t.start);
    // Code abbreviation form.
    if let Some(canonical) = canonical_code(&st.code.value) {
        if st.code.value != canonical {
            ctx.push(
                Finding::new(
                    ids::CODE_ABBREVIATION_FORM,
                    block,
                    st.code.start..st.code.end,
                    format!("{:?} should be written {canonical:?}", st.code.value),
                )
                .suggest(canonical.to_string()),
            );
        }
    }

    // Title validity. Only the two federal codes have a fixed range of titles, and only
    // a citation that gave a title number can be outside it.
    match (&st.kind, st.title.as_ref()) {
        (CodeKind::Usc, Some(title)) if !usc_title_ok(title.value) => {
            let note = if title.value == 53 {
                "Title 53 of the United States Code is reserved and has never been used."
            } else {
                "The United States Code has titles 1 through 54."
            };
            ctx.push(
                Finding::new(
                    ids::USC_TITLE_INVALID,
                    block,
                    title.start..title.end,
                    format!(
                        "there is no title {} of the United States Code",
                        title.value
                    ),
                )
                .note(note),
            );
        }
        (CodeKind::Cfr, Some(title)) if !cfr_title_ok(title.value) => {
            ctx.push(
                Finding::new(
                    ids::CFR_TITLE_INVALID,
                    block,
                    title.start..title.end,
                    format!(
                        "there is no title {} of the Code of Federal Regulations",
                        title.value
                    ),
                )
                .note("The C.F.R. has titles 1 through 50."),
            );
        }
        _ => {}
    }

    // Section symbol.
    //
    // Title 3 of the C.F.R. is the President's, and Rule 25.9(b) makes it the preferred
    // source for executive orders and proclamations — which are cited to a page, not a
    // section: `Exec. Order No. 12,866, 3 C.F.R. 638 (1994)`.
    let executive_document =
        st.kind == CodeKind::Cfr && st.title.as_ref().is_some_and(|t| t.value == 3);
    match st.section_symbol.as_ref() {
        None if executive_document => {}
        // ALWD 30.5(a): the Model Rules of Professional Conduct are pinpointed with `r.`
        // and the Model Code of Professional Responsibility with `EC` or `DR`. Neither
        // takes a section symbol, so neither is missing one.
        None if st.pinpoint_prefix.is_some() => {}
        // Illinois cites by act and section, `720 Ill. Comp. Stat. 5/12-3`, with no
        // symbol (ALWD App. 1).
        None if st.act_section => {}
        None => {
            ctx.push(
                Finding::new(
                    ids::SECTION_SYMBOL_MISSING,
                    block,
                    // The suggestion below rewrites the citation from its own start
                    // onwards, so the span has to start there too. It read `st.code.end..`
                    // — the number alone — while offering `42 U.S.C. § 1983` as its
                    // replacement, which spliced into `42 U.S.C.42 U.S.C. § 1983`. Same
                    // reasoning as CFR_DATE_MISSING below.
                    cite_start..st.number.end,
                    format!(
                        "cite the section with the section symbol: {}\u{a7}{} {}",
                        head(st),
                        if st.multiple { "\u{a7}" } else { "" },
                        st.number.value
                    ),
                )
                .suggest(format!(
                    "{}{} {}",
                    head(st),
                    if st.multiple {
                        "\u{a7}\u{a7}"
                    } else {
                        "\u{a7}"
                    },
                    st.number.value
                )),
            );
        }
        Some(sym) if !sym.value.starts_with('\u{a7}') => {
            ctx.push(
                Finding::new(
                    ids::SECTION_SYMBOL_MISSING,
                    block,
                    sym.start..sym.end,
                    format!("write the section symbol, not {:?}", sym.value),
                )
                .suggest(if st.multiple {
                    "\u{a7}\u{a7}"
                } else {
                    "\u{a7}"
                }),
            );
        }
        Some(sym) => {
            let count = sym.value.chars().filter(|c| *c == '\u{a7}').count();
            // The whole reference, `1981 and 1983` and not its first number: a message
            // that says `"1981" spans more than one section` names one.
            let reference = ctx
                .block_text(block)
                .get(st.number.start..st.pinpoint_end.max(st.number.end))
                .unwrap_or(&st.number.value)
                .trim_end();
            if st.open_ended {
                // Rule 13.2(b): "et seq." is to be avoided, so neither symbol is wrong;
                // what is reported is the idiom itself.
                ctx.push(
                    Finding::new(
                        ids::SECTION_ET_SEQ,
                        block,
                        st.number.start..st.number.end,
                        "set out the actual span of sections rather than \"et seq.\"",
                    )
                    .note("\"Et seq.\" means only \"and the following\"; give the last section."),
                );
            } else if count == 1 && st.multiple {
                ctx.push(
                    Finding::new(
                        ids::SECTION_SYMBOL_PLURAL,
                        block,
                        sym.start..sym.end,
                        format!(
                            "{reference:?} names more than one section, so it takes \u{a7}\u{a7}"
                        ),
                    )
                    .suggest("\u{a7}\u{a7}"),
                );
            } else if count > 1 && !st.multiple {
                ctx.push(
                    Finding::new(
                        ids::SECTION_SYMBOL_PLURAL,
                        block,
                        sym.start..sym.end,
                        format!(
                            "{:?} is a single section, so it takes \u{a7}",
                            st.number.value
                        ),
                    )
                    .suggest("\u{a7}"),
                );
            }
            // Spacing between the symbol and the number. The scan records a symbol only
            // with a number after it, so the gap runs forward; read through `get` all the
            // same, because a slice the wrong way round is a panic in the browser.
            let text = ctx.block_text(block);
            let gap = text.get(sym.end..st.number.start);
            if gap == Some("") {
                ctx.push(
                    Finding::new(
                        ids::SECTION_SYMBOL_SPACING,
                        block,
                        sym.start..st.number.start,
                        "put a space between the section symbol and the section number",
                    )
                    .suggest(format!("{} ", sym.value)),
                );
            }
        }
    }

    check_subdivision_spacing(ctx, block, st);
    check_divider_comma(ctx, block, st);
    check_publisher_comma(ctx, block, st);
    check_model_parenthetical(ctx, block, st, first_reference);
    check_prefer_official(ctx, block, st);

    // ALWD 25.1(d) and Indigo R19.1.1: a C.F.R. citation gives the year of the edition.
    // The United States Code is the other way round — 21.2(f) and R16.1.2 make its
    // publication date optional — so the two codes get opposite rules.
    // A repeat of a regulation already cited is a short form, which drops the
    // parenthetical; asking for the year again would be asking for the full citation back.
    //
    // Title 3 included: 25.9 makes the date a component of an executive order's full
    // citation, and every example it prints has one — as in `Exec. Order No. 12,866, 3
    // C.F.R. 638 (1994)`. What Title 3 is exempt from is the section symbol, above.
    //
    // Not a C.F.R. reference inside a Federal Register citation's codification
    // parenthetical, which says where a rule goes rather than citing an edition of the
    // code. 25.3(e) gives that parenthetical no year: `85 Fed. Reg. 9262 (Feb. 18, 2020)
    // (to be codified at 49 C.F.R. § 271.101)`.
    let codification = {
        let before = ctx
            .block_text(block)
            .get(..cite_start)
            .unwrap_or("")
            .trim_end();
        ["(to be codified at", "(codified at", "(amending"]
            .iter()
            .any(|w| before.ends_with(w))
    };
    if st.kind == CodeKind::Cfr && st.year.is_none() && !codification && first_reference {
        ctx.push(
            Finding::new(
                ids::CFR_DATE_MISSING,
                block,
                // The citation begins at its own start, not at the code abbreviation.
                cite_start..st.number.end,
                "a citation to the Code of Federal Regulations gives the year of the \
                 edition cited",
            )
            .note("For example: 17 C.F.R. \u{a7} 240.10b-5 (2025)."),
        );
    }

    // Date parenthetical on the current code.
    if st.kind == CodeKind::Usc && data::abbreviation_key(&st.code.value) == "usc" {
        if let (Some(year), Some(paren)) = (st.year.as_ref(), st.paren.as_ref()) {
            let has_publisher = ["West", "Lexis", "LexisNexis", "Supp."]
                .iter()
                .any(|p| paren.value.contains(p));
            if !has_publisher {
                ctx.push(
                    Finding::new(
                        ids::USC_DATE_PARENTHETICAL,
                        block,
                        paren.start..paren.end,
                        format!(
                            "a citation to the current United States Code needs no ({}) parenthetical",
                            year.value
                        ),
                    )
                    .suggest("")
                    .note(
                        "The Bluebook gives a year only for a superseded edition of the code. \
                         ALWD 21.2(f) and Indigo R16.1.2 make the year optional.",
                    ),
                );
            }
        }
    }
}

/// ALWD 13.1(b), its second instruction: a subdivision is written closed up to the
/// section number it divides, as in `§ 552(b)`.
///
/// The hard part is not the space, it is telling a subdivision from every other
/// parenthetical a citation ends in. `17 U.S.C. § 107 (2018)` is a publication year and
/// `Mass. Gen. Laws ch. 272, § 53 (West 2026)` is a publisher — both correct, both a
/// space followed by an open parenthesis. What marks a subdivision is its contents: a
/// short run of letters or digits, `(a)`, `(1)`, `(iv)`, and not a four-digit year.
fn check_subdivision_spacing(ctx: &RuleContext, block: usize, st: &StatuteCite) {
    if !ctx.enabled(ids::SECTION_SUBDIVISION_SPACING) {
        return;
    }
    let text = ctx.block_text(block);
    let after = st.number.end.min(text.len());
    let rest = &text[after..];
    let gap = rest.len() - rest.trim_start().len();
    if gap == 0 || !rest[gap..].starts_with('(') {
        return;
    }
    let Some(close) = rest[gap..].find(')') else {
        return;
    };
    let inner = &rest[gap + 1..gap + close];
    if !parse::is_subdivision(inner) {
        return;
    }
    ctx.push(
        Finding::new(
            ids::SECTION_SUBDIVISION_SPACING,
            block,
            st.number.end..after + gap + 1,
            format!(
                "close up \u{a7} {} ({inner}) — a subdivision joins the section it belongs to",
                st.number.value
            ),
        )
        .suggest("(")
        .note(
            "ALWD 13.1(b): a subdivision is closed up to the section number it divides: \u{a7} 552(b), not \u{a7} 552 (b).",
        ),
    );
}

/// ALWD Appendix 1: a comma stands between a code's chapter, title or article and the
/// section symbol.
///
/// Every one of the fifteen appendix templates that gives both a subdivision and a
/// section prints the comma — Massachusetts, Vermont, Maine, Delaware, Oklahoma,
/// Texas, Puerto Rico and the Virgin Islands among them. None omits it.
fn check_divider_comma(ctx: &RuleContext, block: usize, st: &StatuteCite) {
    if !ctx.enabled(ids::CODE_DIVIDER_COMMA) {
        return;
    }
    let Some(div) = st.divider.as_ref() else {
        return;
    };
    // A citation that stops at the article — `Tex. Ins. Code Ann. art. 21.21` — has
    // nothing for the comma to separate it from. Four of the appendix's own templates
    // end that way.
    if div.comma.is_some() || st.section_symbol.is_none() {
        return;
    }
    ctx.push(
        Finding::new(
            ids::CODE_DIVIDER_COMMA,
            block,
            div.number.start..div.number.end,
            format!(
                "put a comma after {} {}",
                div.word.value.trim(),
                div.number.value
            ),
        )
        .suggest(format!("{},", div.number.value))
        .note("ALWD App. 1, e.g. Mass. Gen. Laws ch. 272, \u{a7} 53 (2026)."),
    );
}

/// ALWD 21.2(f): one space between the publisher and the year.
///
/// The same rule's paragraph on commercial databases puts a comma there, and it is a
/// different citation: what follows that comma is the database's name and then its
/// currency, never a bare year. `(West, 2026)` takes the punctuation of the one and the
/// contents of the other.
/// The date, when `rest` is a publication date and nothing else — `2026`, a main volume
/// with its supplement (`2011 & Supp. 2013`), a supplement alone (`Supp. 2016`,
/// `Supp. V 2011`), a cumulative one (`2012 & Cum. Supp. 2015`), and the run of years a
/// spine may carry (`2007–2008`, all of which 21.4(c) has the writer give). `None` for
/// anything else: a database's name and currency, which do belong after the comma, and
/// anything this check could not repair by deleting it — `2024 Supp.`, with the year
/// first, among them.
fn bare_publication_date(rest: &str) -> Option<String> {
    let re = regex!(
        r"^(?:[0-9]{4}(?:\s*[-\u{2013}]\s*[0-9]{4})?(?:\s*[&,]\s*(?:Cum\.\s+)?Supp\.(?:\s+[IVX]+)?\s+[0-9]{4}(?:\s*[-\u{2013}]\s*[0-9]{4})?)?|(?:Cum\.\s+)?Supp\.(?:\s+[IVX]+)?\s+[0-9]{4}(?:\s*[-\u{2013}]\s*[0-9]{4})?)$"
    );
    let rest = rest.trim();
    re.is_match(rest).then(|| rest.to_string())
}

fn check_publisher_comma(ctx: &RuleContext, block: usize, st: &StatuteCite) {
    if !ctx.enabled(ids::CODE_PUBLISHER_COMMA) {
        return;
    }
    let Some(pubr) = st.publisher.as_ref() else {
        return;
    };
    if !pubr.separator.contains(',') {
        return;
    }
    // What follows the comma decides which rule applies, and the test has to be the WHOLE
    // remainder rather than its first four characters.
    //
    // After the comma 21.2(f) puts the database's name, then its currency, which may be a
    // year, a full date, an enactment, a session, a date within a session, or a mix of
    // these: `(West, Westlaw through the 2026 Reg. Sess.)`. Asking only whether four
    // digits followed the comma reported `(West, 2026 through the 2026 Reg. Sess.)`, a
    // database parenthetical missing the database's name, and `(LexisNexis, 2024
    // Supp.)`, a supplement written back to front, as print dates with a stray comma, and
    // its suggestion — delete the comma — left each of them still wrong. Neither is right
    // as written, but neither is the error this check names, so neither is reported here.
    //
    // The comma is wrong only when what follows it is a publication DATE and nothing
    // else: a year, optionally with a supplement's.
    let text = ctx.block_text(block);
    let after = pubr.separator_span.1.min(text.len());
    let Some(close) = text[after..].find(')') else {
        return;
    };
    let rest = text[after..after + close].trim();
    let Some(date) = bare_publication_date(rest) else {
        return;
    };
    ctx.push(
        Finding::new(
            ids::CODE_PUBLISHER_COMMA,
            block,
            pubr.separator_span.0..pubr.separator_span.1,
            format!(
                "write \"{} {date}\", not \"{}, {date}\"",
                pubr.name.value, pubr.name.value
            ),
        )
        .suggest(" ")
        .note(
            "ALWD 21.2(f) separates publisher from year with one space. Its comma is for \
             a commercial database, whose currency follows rather than a year.",
        ),
    );
}

/// ALWD 30.3(a), 30.5(a) and 30.6(a): a model code, uniform law or sentencing guideline
/// carries a publication parenthetical naming its promulgator and the year of adoption.
///
/// First reference only. 30.4(a) makes every short citation after it drop the
/// parenthetical, so asking for it again would be asking for the full citation back —
/// the same reasoning `cfr-date-missing` already follows.
fn check_model_parenthetical(
    ctx: &RuleContext,
    block: usize,
    st: &StatuteCite,
    first_reference: bool,
) {
    if !ctx.enabled(ids::MODEL_CODE_PARENTHETICAL) || st.kind != CodeKind::Model || !first_reference
    {
        return;
    }
    // A parenthetical naming the promulgator is what the rule asks for. An explanatory
    // one is not, and neither is a bare year.
    if st.publisher.is_some() {
        return;
    }
    let entry = ctx.tables.code(&st.code.value);
    // ALWD abbreviates the promulgator to initials; the Bluebook and the Indigo Book
    // spell it out. The suggestion is in the form of the manual in force.
    let alwd = ctx.config.schema == Schema::Alwd;
    let promulgator = entry
        .and_then(|c| {
            if alwd {
                c.promulgator.clone()
            } else {
                c.promulgator_spelled
                    .clone()
                    .or_else(|| c.promulgator.clone())
            }
        })
        .unwrap_or_else(|| if alwd { "A.L.I." } else { "Am. L. Inst." }.to_string());
    // The whole pinpoint, comment and all: the parenthetical follows it (30.3(a)), and a
    // form that dropped the `cmt. 5` of `§ 210.3 cmt. 5` would cite another provision.
    let text = ctx.block_text(block);
    let pinpoint = text
        .get(st.number.start..st.pinpoint_end.max(st.number.end))
        .unwrap_or(&st.number.value);
    ctx.push(
        Finding::new(
            ids::MODEL_CODE_PARENTHETICAL,
            block,
            st.number.start..st.number.end,
            format!(
                "give the publication parenthetical: {} {} {} ({promulgator} <year>)",
                st.code.value.trim(),
                // `r.` for the Model Rules, `EC`/`DR` for the Model Code of Professional
                // Responsibility, the section symbol for everything else (ALWD 30.5(a)).
                // The writer's own symbol where it is one: `§§` before a span.
                st.pinpoint_prefix.as_ref().map_or_else(
                    || {
                        st.section_symbol
                            .as_ref()
                            .map(|s| s.value.as_str())
                            .filter(|s| s.starts_with('\u{a7}'))
                            .unwrap_or("\u{a7}")
                    },
                    |p| p.value.as_str()
                ),
                pinpoint
            ),
        )
        .note(match (alwd, entry.and_then(|c| c.rule.as_deref())) {
            // 30.5(a): the A.B.A. is followed by the year the work was published, not the
            // year it was adopted. 30.6(a), for uniform laws, says the same. Only 30.3(a), for
            // the other model codes and the sentencing guidelines, asks for adoption.
            (true, Some("30.5")) => {
                "ALWD 30.5(a): the parenthetical names the A.B.A. and the year of \
                 publication. Later references drop it (30.5(d))."
            }
            (true, Some("30.6")) => {
                "ALWD 30.6(a): the parenthetical names the uniform law's author and the \
                 year of publication. Later references drop it (30.6(e))."
            }
            (true, _) => {
                "ALWD 30.3(a): the parenthetical names the promulgator and the year of \
                 adoption, not of publication. Later references drop it (30.4(a))."
            }
            (false, _) => {
                "The parenthetical names the promulgator and the year of adoption, not of \
                 publication. Later references drop it."
            }
        }),
    );
}

/// ALWD 21.1: the official code is preferred. Off by default — see the catalogue.
fn check_prefer_official(ctx: &RuleContext, block: usize, st: &StatuteCite) {
    if !ctx.enabled(ids::CODE_PREFER_OFFICIAL) {
        return;
    }
    let Some(entry) = ctx.tables.code(&st.code.value) else {
        return;
    };
    let Some(prefer) = entry.prefer.as_ref() else {
        return;
    };
    // Appendix 1 marks two different things. A red star (★) marks a source as official,
    // which is not the same as preferred; a red asterisk (*) marks the source preferred
    // for a national audience, where there is one. Maine's and West Virginia's
    // starred-for-preference codes carry no ★, and calling them official was wrong.
    let official = ctx.tables.code(prefer).is_some_and(|c| c.official);
    let message = if official {
        format!("{} is the official code for {}", prefer, entry.jurisdiction)
    } else {
        format!(
            "{} is the code ALWD Appendix 1 marks preferred for {}",
            prefer, entry.jurisdiction
        )
    };
    ctx.push(
        Finding::new(
            ids::CODE_PREFER_OFFICIAL,
            block,
            st.code.start..st.code.end,
            message,
        )
        .note(
            "ALWD 21.1 prefers the official code without requiring it; cite the \
             unofficial one where it is what you read.",
        ),
    );
}

/// Rule 13.1(c): the preposition "at" never precedes a section or paragraph symbol.
///
/// In a citation, that is: the rule's heading and both its examples are pinpoints, `Id.
/// § 35` and not `Id. at § 35`. A sentence that refers to a section in text, as 13.6
/// allows — `courts that have looked at § 1983 claims` — uses "at" as a word of the
/// sentence, and deleting it broke the sentence. So the `at` is reported where it stands
/// where a pinpoint's would: after `Id.`, `supra`, or a comma or abbreviation that ends a
/// citation's earlier part (`The Act, at § 12`, `Restatement, supra, at § 5`).
fn check_at_before_symbol(ctx: &RuleContext, quotes: &mut HashMap<usize, Vec<Range<usize>>>) {
    if !ctx.enabled(ids::SECTION_AT_BEFORE_SYMBOL) {
        return;
    }
    let re = at_before_symbol();
    let mut findings = Vec::new();
    for block in &ctx.doc.blocks {
        if !has_symbol(&block.text) {
            continue;
        }
        for m in re.find_iter(&block.text) {
            let at = m.start();
            let before = block.text[..at].trim_end();
            let pinpoint = before.ends_with(['.', ',']) || before.ends_with("supra");
            if !pinpoint || quoted(ctx, quotes, block.index, at, m.end()) {
                continue;
            }
            findings.push(
                Finding::new(
                    ids::SECTION_AT_BEFORE_SYMBOL,
                    block.index,
                    at..m.end(),
                    "drop \"at\" before a section or paragraph symbol",
                )
                .suggest(m.as_str().trim_start_matches("at").trim_start().to_string()),
            );
        }
    }
    for f in findings {
        ctx.push(f);
    }
}

/// `§§ 22(a)–(c)`, `¶¶ 3601(a) to (c)`, `§§ 1961(a), (c)`: a doubled symbol before one
/// section whose span or list is of its own subdivisions.
fn doubled_symbol_for_subdivisions() -> &'static Regex {
    regex!(
        r"(?P<sym>\u{a7}\u{a7}|\u{b6}\u{b6})\s*(?P<num>[0-9][0-9A-Za-z.\-]*(?:\([A-Za-z0-9]+\))+)\s*(?:[-\u{2013}\u{2014}]|to|,)\s*\("
    )
}

/// How many distinct sections or paragraphs a reference names, reading from its first
/// number: `12(a)-(c), 13` names two, while `22(a)–(c)` and `47(c), (m)` name one. A
/// bare subdivision in parentheses belongs to the number before it and adds nothing.
fn sections_named(text: &str) -> usize {
    let re = regex!(
        r"^(?P<item>[0-9][0-9A-Za-z.\-]*(?:\([A-Za-z0-9]+\))*|\([A-Za-z0-9]+\))(?P<sep>\s*(?:[-\x{2013}\x{2014}]|\bto\b|\band\b|&|,)\s*)?"
    );
    let mut rest = text;
    let mut count = 0usize;
    while let Some(caps) = re.captures(rest) {
        let item = caps.name("item").expect("named group");
        if item.as_str().starts_with(|c: char| c.is_ascii_digit()) {
            count += 1;
        }
        let Some(sep) = caps.name("sep") else { break };
        rest = &rest[sep.end()..];
    }
    count
}

fn at_before_symbol() -> &'static Regex {
    regex!(r"\bat\s+[\u{a7}\u{b6}]")
}

/// Section symbols outside a recognised code citation still have to be spaced correctly,
/// and Rule 13.2(c) and 13.3(b) still apply to them: consecutive or scattered subdivisions
/// within one section or paragraph take a single symbol — `§ 22(a)–(c)`, `¶ 47(c), (m)` —
/// and the guide prints `§§ 22(a)–(c)` as Incorrect.
fn check_stray_section_symbols(
    ctx: &RuleContext,
    covered: &[(usize, usize, usize)],
    quotes: &mut HashMap<usize, Vec<Range<usize>>>,
) {
    let mut findings = Vec::new();
    if ctx.enabled(ids::SECTION_SYMBOL_PLURAL) {
        for block in &ctx.doc.blocks {
            // A paragraph with no symbol in it, which is nearly all of them, costs a scan
            // for one rather than setting up a capture search; and the pattern needs a
            // subdivision's opening parenthesis as well.
            if !has_symbol(&block.text) || !block.text.contains('(') {
                continue;
            }
            for caps in doubled_symbol_for_subdivisions().captures_iter(&block.text) {
                let sym = caps.name("sym").expect("named group");
                let num = caps.name("num").expect("named group");
                // §§ 12(a)–(c), 13 runs past the subdivisions of § 12 and names § 13 as
                // well, so it does span more than one section and the doubled symbol is
                // right. Only a reference that never leaves the one section is reported.
                if sections_named(&block.text[num.start()..]) > 1 {
                    continue;
                }
                let inside = covered
                    .iter()
                    .any(|(b, s, e)| *b == block.index && sym.start() >= *s && sym.end() <= *e);
                // Nor inside a quotation, which reproduces its source (6.2).
                if inside || quoted(ctx, quotes, block.index, sym.start(), sym.end()) {
                    continue;
                }
                let single: String = sym.as_str().chars().take(1).collect();
                findings.push(
                    Finding::new(
                        ids::SECTION_SYMBOL_PLURAL,
                        block.index,
                        sym.start()..sym.end(),
                        format!(
                            "subdivisions within a single section or paragraph take one symbol: {single} {}",
                            num.as_str()
                        ),
                    )
                    .suggest(single),
                );
            }
        }
    }
    // 13.1(b)'s ban on a space between a section and its own subdivisions applies to a
    // short form or a bare reference as much as to a code citation:
    // `Id. § 107 (a)` and `See § 250.2 (a)`. The same test of what is a subdivision as
    // `check_subdivision_spacing`, so `§ 1983 (2018)` and `§ 53 (West)` are left alone.
    if ctx.enabled(ids::SECTION_SUBDIVISION_SPACING) {
        let re = regex!(
            r"[\u{a7}\u{b6}]{1,2}\s*[0-9][0-9A-Za-z.\-]*(?P<gap>\s+)\((?P<inner>[A-Za-z0-9]{1,4})\)"
        );
        for block in &ctx.doc.blocks {
            if !has_symbol(&block.text) || !block.text.contains('(') {
                continue;
            }
            for caps in re.captures_iter(&block.text) {
                let gap = caps.name("gap").expect("named group");
                let inner = caps.name("inner").expect("named group");
                let whole = caps.get(0).expect("whole match");
                let inside = covered.iter().any(|(b, s, e)| {
                    *b == block.index && whole.start() >= *s && whole.start() < *e
                });
                if inside
                    || !parse::is_subdivision(inner.as_str())
                    || quoted(ctx, quotes, block.index, whole.start(), whole.end())
                {
                    continue;
                }
                findings.push(
                    Finding::new(
                        ids::SECTION_SUBDIVISION_SPACING,
                        block.index,
                        gap.start()..gap.end() + 1,
                        format!(
                            "close up {} ({}) — a subdivision joins the section it belongs to",
                            block.text[whole.start()..gap.start()].trim(),
                            inner.as_str()
                        ),
                    )
                    .suggest("(")
                    .note(
                        "ALWD 13.1(b): a subdivision is closed up to the section number it divides: \u{a7} 552(b), not \u{a7} 552 (b).",
                    ),
                );
            }
        }
    }
    if !ctx.enabled(ids::SECTION_SYMBOL_SPACING) {
        for f in findings {
            ctx.push(f);
        }
        return;
    }
    for block in &ctx.doc.blocks {
        // A section symbol the writer did not choose is not theirs to space. Inside a web
        // address it is part of the address; inside a quotation the source is reproduced
        // as it stands, whatever spacing the source used.
        //
        // Worked out only for a paragraph that has a symbol to space, which most do not;
        // every paragraph used to pay for both scans.
        if !has_symbol(&block.text) {
            continue;
        }
        let mut untouchable: Option<Vec<Range<usize>>> = None;
        let mut untouched = |at: Range<usize>| {
            let untouchable = untouchable.get_or_insert_with(|| {
                ctx.patterns
                    .url
                    .find_iter(&block.text)
                    .map(|m| m.start()..m.end())
                    .chain(
                        quotes::find_quotes(&block.text)
                            .into_iter()
                            .map(|q| q.start..q.end),
                    )
                    .collect()
            });
            untouchable
                .iter()
                .any(|r| r.start <= at.start && at.end <= r.end)
                || covered
                    .iter()
                    .any(|(b, s, e)| *b == block.index && at.start >= *s && at.end <= *e)
        };
        // 13.1(b): one space between the symbol and the number or letter after it — the
        // paragraph symbol as much as the section symbol, and `¶12` was never looked
        // at.
        let unspaced = ctx
            .patterns
            .section_symbol
            .captures_iter(&block.text)
            .filter(|caps| caps.name("gap").is_some_and(|g| g.as_str().is_empty()))
            .filter_map(|caps| caps.name("sym"))
            .chain(
                regex!(r"(?P<sym>\u{b6}{1,2})[0-9]")
                    .captures_iter(&block.text)
                    .filter_map(|caps| caps.name("sym")),
            )
            .collect::<Vec<_>>();
        for sym in unspaced {
            if untouched(sym.start()..sym.end()) {
                continue;
            }
            let message = if sym.as_str().starts_with('\u{b6}') {
                "put a space between the paragraph symbol and the paragraph number"
            } else {
                "put a space between the section symbol and the section number"
            };
            // The span is the symbol alone, which the suggestion replaces. It took in the
            // first digit of the number as well, so applying `§ ` to `§1983` gave `§ 983`.
            findings.push(
                Finding::new(
                    ids::SECTION_SYMBOL_SPACING,
                    block.index,
                    sym.start()..sym.end(),
                    message,
                )
                .suggest(format!("{} ", sym.as_str())),
            );
        }
        // 13.1(b): a doubled section or paragraph sign is written closed up. A
        // `§ § 2001–2003` is not even read as a citation, so it is reported here.
        for m in regex!(r"\u{a7}\s+\u{a7}|\u{b6}\s+\u{b6}").find_iter(&block.text) {
            if untouched(m.start()..m.end()) {
                continue;
            }
            let symbol = m
                .as_str()
                .chars()
                .next()
                .map(String::from)
                .unwrap_or_default();
            findings.push(
                Finding::new(
                    ids::SECTION_SYMBOL_SPACING,
                    block.index,
                    m.start()..m.end(),
                    "write the doubled symbol closed up, with no space inside it",
                )
                .suggest(format!("{symbol}{symbol}")),
            );
        }
    }
    for f in findings {
        ctx.push(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::plain;
    use crate::{Config, Host, Linter};

    #[test]
    fn a_section_symbol_that_ends_the_paragraph_is_no_panic() {
        // Found linting 20 GB of CourtListener opinions: the scan recorded the symbol with
        // no number after it, the citation's number was the article's, in front of it,
        // and the gap between the two was sliced backwards.
        let linter = Linter::new(Config::default(), Host::in_year(2026));
        for text in [
            "Shock probation. See Tex. Code Crim. Proc. Ann. art. 42.12 \u{a7}\n\nThe next paragraph.",
            "See Tex. Code Crim. Proc. Ann. art. 42.12 \u{a7}",
        ] {
            linter.lint_str(text, None).expect("linted");
            // The symbol is not the citation's: it ends at the article.
            let doc = plain::parse(text, None);
            let parsed = linter.scan(&doc);
            let (cite, st) = parsed
                .citations
                .iter()
                .find_map(|c| match &c.kind {
                    CiteKind::Statute(s) => Some((c, s)),
                    _ => None,
                })
                .expect("the code citation");
            assert!(st.section_symbol.is_none(), "{st:?}");
            assert!(doc.blocks[cite.block].text[..cite.end].ends_with("42.12"));
        }
    }

    #[test]
    fn usc_titles() {
        assert!(usc_title_ok(1));
        assert!(usc_title_ok(42));
        assert!(usc_title_ok(52));
        assert!(usc_title_ok(54));
        // Re-established in 2017 as Crime Control and Law Enforcement; 34 U.S.C. § 12601
        // is a live, frequently cited provision.
        assert!(usc_title_ok(34));
        // Reserved, never used.
        assert!(!usc_title_ok(53));
        assert!(!usc_title_ok(0));
        assert!(!usc_title_ok(55));
        assert!(!usc_title_ok(87));
    }

    #[test]
    fn a_reference_that_names_a_second_section_keeps_the_doubled_symbol() {
        // Subdivisions of one section: one symbol.
        assert_eq!(sections_named("22(a)\u{2013}(c)."), 1);
        assert_eq!(sections_named("3601(a) to (c)."), 1);
        assert_eq!(sections_named("47(c), (m)."), 1);
        // A second section named after them: two symbols.
        assert_eq!(sections_named("12(a)-(c), 13."), 2);
        assert_eq!(sections_named("1961(a), 1962(c)."), 2);
        assert_eq!(sections_named("1997e(d) to 1997e(g)."), 2);
    }

    #[test]
    fn the_rest_of_a_list_of_subdivisions_is_spelled_out() {
        assert_eq!(further_provisions("250.2(1)(a), (c)"), ["250.2(1)(c)"]);
        assert_eq!(
            further_provisions("1961(a), (c), (e)"),
            ["1961(c)", "1961(e)"]
        );
        assert_eq!(
            further_provisions("2000e-5(e), (g)(2)(B)"),
            ["2000e-5(g)(2)(B)"]
        );
        assert_eq!(further_provisions("541.1(f), (g)"), ["541.1(g)"]);
        // A digit stands in for a digit, at whatever depth it was.
        assert_eq!(further_provisions("250.2(1)(a), (2)"), ["250.2(2)"]);
        // Against the start of a span, not its end.
        assert_eq!(
            further_provisions("250.2(1)(a)\u{2013}(c), (e)"),
            ["250.2(1)(e)"]
        );
        // Nothing to stand in for, and a list of sections: no guess.
        assert!(further_provisions("250.2(a), (1)").is_empty());
        assert!(further_provisions("250.2(1)(a), 250.3").is_empty());
        assert!(further_provisions("250.2(1)(a)").is_empty());
    }

    /// A section numbers its levels with letters and Roman numerals in turn, and a list
    /// item stands in for one of its own kind.
    #[test]
    fn a_letter_in_a_list_does_not_stand_in_for_a_numeral() {
        assert_eq!(further_provisions("1961(a)(ii), (b)"), ["1961(b)"]);
        assert_eq!(further_provisions("1961(a)(ii), (iii)"), ["1961(a)(iii)"]);
        // A lone `i` under a letter is a numeral, and the next letter skips it.
        assert_eq!(further_provisions("1961(h)(i), (j)"), ["1961(j)"]);
        assert_eq!(further_provisions("1961(a)(i), (ii)"), ["1961(a)(ii)"]);
        // Standing alone it is a letter, and so is a lone `(i)` after one.
        assert_eq!(further_provisions("1961(i), (j)"), ["1961(j)"]);
        assert_eq!(further_provisions("1961(h), (i)"), ["1961(i)"]);
        assert_eq!(further_provisions("1961(a)(ii), (v)"), ["1961(a)(v)"]);
        // Upper case the same way.
        assert_eq!(further_provisions("1961(a)(A)(II), (B)"), ["1961(a)(B)"]);
    }

    #[test]
    fn cfr_titles() {
        assert!(cfr_title_ok(1) && cfr_title_ok(50));
        assert!(!cfr_title_ok(0) && !cfr_title_ok(51));
    }

    #[test]
    fn code_canonicalisation() {
        assert_eq!(canonical_code("USC"), Some("U.S.C."));
        assert_eq!(canonical_code("U. S. C."), Some("U.S.C."));
        assert_eq!(canonical_code("C.F.R."), Some("C.F.R."));
        assert_eq!(canonical_code("Cal. Rptr."), None);
    }
}
