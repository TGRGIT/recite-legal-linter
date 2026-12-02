//! Short-citation rules: `Id.`, `supra`, and the case short form.
//!
//! These are the only rules that need the whole document at once: whether `Id.` has an
//! antecedent, whether a short form appears before the full citation, and how far back the
//! reader has to look are all questions about document order.

use std::collections::HashSet;

use regex::Regex;

use super::{ids, Finding, RuleContext};
use crate::parse::{CaseCite, Citation, CiteKind, IdCite, PinPart, SupraCite};
use crate::source::{Block, BlockKind};
use crate::{parse, source};

/// A full case citation, indexed for short-form matching.
struct FullCite {
    order: usize,
    volume_key: (u32, String),
    first_page: u32,
    short_names: HashSet<String>,
    /// Each party in full, for [`FullCite::shortened_to`].
    parties: Vec<String>,
}

impl FullCite {
    /// Could `written` be this case's short name, as a short form that drops `at` or
    /// keeps the first page writes it? Besides [`short_names`], ALWD 19.16(b)'s own
    /// `Metro E. Ctr.` — the head of a long party, not its first word — and a distinctive
    /// word from inside one: `Lukumi` for Church of the Lukumi Babalu Aye. Both rules that
    /// ask stand on the volume, reporter and pages matching as well.
    fn shortened_to(&self, written: &str) -> bool {
        let written = written.trim();
        self.short_names.is_empty()
            || self.short_names.contains(written)
            || self.parties.iter().any(|p| {
                p.strip_prefix(written)
                    .is_some_and(|rest| rest.starts_with([' ', ',']))
                    || (!written.contains(' ')
                        && written.chars().count() >= 4
                        && p.split(|c: char| c.is_whitespace() || c == ',')
                            .any(|w| w == written))
            })
    }
}

/// Party names that are too common to identify a case on their own.
const COMMON_PARTIES: &[&str] = &[
    "United States",
    "United States of America",
    "State",
    "People",
    "Commonwealth",
    "Commissioner",
    "Comm'r",
    "Secretary",
    "Sec'y",
    "In re",
    "Estate",
    "Government",
    "City",
    "County",
    "Board",
    "Department",
    "Dep't",
    "Director",
    "Warden",
    "Attorney General",
];

/// Candidate short names for a case, generous enough to match how writers actually
/// shorten citations.
#[must_use]
pub fn short_names(name: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let name = name.trim();
    for prefix in [
        "In re ",
        "Ex parte ",
        "Matter of ",
        "In the Matter of ",
        "Estate of ",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            out.insert(name.to_string());
            let head = rest.split(',').next().unwrap_or(rest).trim();
            if !head.is_empty() {
                out.insert(head.to_string());
                out.insert(format!("{}{}", prefix, head));
            }
            return out;
        }
    }
    // The full name itself: `Roe v. Wade, supra` is the same mistake as `Roe, supra`.
    out.insert(name.to_string());
    let parties: Vec<&str> = split_parties(name);
    for (i, party) in parties.iter().enumerate() {
        let p = party.trim().trim_start_matches("The ").trim();
        if p.is_empty() {
            continue;
        }
        let common = COMMON_PARTIES.iter().any(|c| {
            p.eq_ignore_ascii_case(c) || p.strip_prefix(c).is_some_and(|r| r.starts_with(' '))
        });
        // The first party names the case unless it is a common institutional litigant.
        if !common || i > 0 {
            out.insert(p.to_string());
            if let Some(first_word) = p.split_whitespace().next() {
                out.insert(first_word.trim_end_matches(',').to_string());
            }
            if let Some(last_word) = p.split_whitespace().next_back() {
                out.insert(last_word.trim_end_matches(',').to_string());
            }
        }
    }
    out
}

/// Short names to *offer* for a case, best first.
///
/// [`short_names`] is a matcher and is deliberately generous — it exists to recognise
/// however a writer chose to shorten a citation, so it returns an unordered set with both
/// parties and several words of each in it. Offering one back is the opposite problem: it
/// needs an order, and the first has to be the one a reader would expect.
///
/// The convention is the first party, unless that party is an institutional litigant too
/// common to identify anything — `United States v. Nixon` is *Nixon*. Beyond that the
/// choice is genuinely underdetermined: ALWD 19.16(b) asks only that the reader recognise
/// the case, which is why *Planned Parenthood v. Casey* is *Casey* and no mechanical rule
/// produces that. So this returns the candidates rather than an answer, and a caller that
/// wants one answer takes the first while showing the rest.
#[must_use]
pub fn short_name_candidates(name: &str) -> Vec<String> {
    let name = name.trim();
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let s = s.trim().trim_end_matches(',').trim();
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    };

    // `In re Marriage of Smith` shortens to `In re Marriage of Smith`, not to `Marriage`.
    for prefix in [
        "In re ",
        "Ex parte ",
        "Matter of ",
        "In the Matter of ",
        "Estate of ",
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            let head = rest.split(',').next().unwrap_or(rest).trim();
            if !head.is_empty() {
                add(&format!("{prefix}{head}"));
            }
            add(name);
            return out;
        }
    }

    let is_common = |p: &str| {
        COMMON_PARTIES
            .iter()
            .any(|c| p.eq_ignore_ascii_case(c) || p.starts_with(&format!("{c} ")))
    };

    let parties: Vec<String> = split_parties(name)
        .iter()
        .map(|p| p.trim().trim_start_matches("The ").trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();

    // The distinctive party first, then the other one: both are forms a reader meets.
    let order: Vec<&String> = match parties.as_slice() {
        [first, second] if is_common(first) && !is_common(second) => vec![second, first],
        _ => parties.iter().collect(),
    };
    // Each party whole, and no word of one on its own. Splitting looks tempting — most
    // parties are a single surname already — but it produces `United` for `United
    // States` and `Liberty` for `Liberty Lobby, Inc.`, which name nothing. A party in
    // full is never wrong, only occasionally longer than a writer would have chosen.
    for party in order {
        add(party);
    }
    out
}

fn split_parties(name: &str) -> Vec<&str> {
    for sep in [" v. ", " v ", " vs. ", " vs ", " V. ", " versus "] {
        if let Some(i) = name.find(sep) {
            return vec![&name[..i], &name[i + sep.len()..]];
        }
    }
    vec![name]
}

/// Run the short-citation rules over the document.
///
/// Every `Id.`, `supra` and case short form is checked for an antecedent and for its form,
/// and every citation the scanner read as a full one for being a short form that dropped
/// its `at` or kept its first page. The full case citations are indexed before anything is
/// checked, because each of those questions is about document order. A citation is
/// indexed as full when it has a first page, or the blank of one not yet assigned, and its
/// parallel chain has a year, of its own or from the subsequent history after it (ALWD
/// 19.8(d)).
pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let group_sizes = &ctx.parsed.group_sizes;

    let chains = ctx.chains();
    // ALWD 19.8(d): where a decision and its subsequent history fall in the same year,
    // only the history's parenthetical gives it — `749 F.3d 192 (3d Cir.), rev’d, 574
    // U.S. 13 (2014)`. The decision's year is the
    // history's, and its citation is as full as any.
    let mut dated_by_history = vec![false; citations.len()];
    for (i, cite) in citations.iter().enumerate() {
        if matches!(cite.kind, CiteKind::Case(_)) && chains.chain_has_year[i] {
            if let Some(root) =
                super::history::history_root(ctx.doc, ctx.parsed, ctx.tables, chains, i)
            {
                dated_by_history[root] = true;
            }
        }
    }
    let mut fulls: Vec<FullCite> = Vec::new();
    for (order, cite) in citations.iter().enumerate() {
        if let CiteKind::Case(case) = &cite.kind {
            // A member of a parallel chain is a full citation if the chain has a year;
            // its name lives on the chain's first member. A decision whose page is not
            // yet assigned — `570 U. S. ___ (2013)` — is a full citation too, and a
            // short form that follows it has an antecedent.
            let is_full = !case.short_form
                && (case.page.is_some() || case.page_pending)
                && (chains.chain_has_year[order] || dated_by_history[chains.head[order]]);
            if is_full {
                let head = chains.head[order];
                let name_source = citations[head].as_case().and_then(|c| c.name.as_ref());
                fulls.push(FullCite {
                    order,
                    volume_key: case.volume_key(),
                    first_page: case.page.as_ref().map(|p| p.value).unwrap_or(0),
                    short_names: name_source
                        .map(|n| short_names(&n.value))
                        .unwrap_or_default(),
                    parties: name_source
                        .map(|n| {
                            split_parties(n.value.trim())
                                .iter()
                                .map(|p| p.trim().to_string())
                                .collect()
                        })
                        .unwrap_or_default(),
                });
            }
        }
    }

    for (order, cite) in citations.iter().enumerate() {
        match &cite.kind {
            CiteKind::Case(case) if case.short_form => {
                check_short_form(ctx, order, cite, case, &fulls);
            }
            CiteKind::Case(case) => {
                check_missing_at(ctx, order, cite, case, &fulls);
                check_initial_page(ctx, order, cite, case, &fulls, chains.chain_has_year[order]);
            }
            CiteKind::Id(idc) => {
                check_id(ctx, order, cite, idc, citations, group_sizes);
            }
            CiteKind::Supra(s) => {
                check_supra(ctx, order, cite, s, citations, &fulls);
            }
            _ => {}
        }
    }
}

fn check_short_form(
    ctx: &RuleContext,
    order: usize,
    cite: &Citation,
    case: &CaseCite,
    fulls: &[FullCite],
) {
    let key = case.volume_key();
    let earlier = fulls.iter().any(|f| f.volume_key == key && f.order < order);
    if earlier {
        return;
    }
    // A citation to the same volume that lacks only its date is the antecedent, and
    // `date-missing` already reports what is wrong with it. Saying that no full citation
    // to the volume appears anywhere would report the one defect twice, and wrongly.
    let undated = ctx.parsed.citations[..order].iter().any(|c| {
        c.as_case()
            .is_some_and(|c| !c.short_form && c.page.is_some() && c.volume_key() == key)
    });
    if undated {
        return;
    }
    let later = fulls.iter().any(|f| f.volume_key == key && f.order > order);
    if later {
        ctx.push(Finding::new(
            ids::SHORTFORM_BEFORE_FULL,
            cite.block,
            cite.start..cite.end,
            "short-form citation appears before the case is cited in full",
        ));
    } else {
        ctx.push(Finding::new(
            ids::SHORTFORM_UNKNOWN_ANTECEDENT,
            cite.block,
            cite.start..cite.end,
            format!(
                "no full citation to {} {} appears anywhere in the document",
                case.volume.value, case.reporter.value
            ),
        ));
    }
}

/// `Roe, 410 U.S. 164` — a short form with the `at` left out reads as a first page.
fn check_missing_at(
    ctx: &RuleContext,
    order: usize,
    cite: &Citation,
    case: &CaseCite,
    fulls: &[FullCite],
) {
    if case.year.is_some() || case.court.is_some() || case.pincite.is_some() {
        return;
    }
    let Some(name) = case.name.as_ref() else {
        return;
    };
    // A full citation always carries a versus separator or a procedural phrase.
    if name.value.contains(" v. ") || name.value.contains(" v ") {
        return;
    }
    let Some(page) = case.page.as_ref().map(|p| p.value) else {
        return;
    };
    let key = case.volume_key();
    let matched = fulls
        .iter()
        .find(|f| f.volume_key == key && f.order < order && f.first_page != page);
    let Some(full) = matched else { return };
    if !full.shortened_to(&name.value) {
        return;
    }
    ctx.push(
        Finding::new(
            ids::PINCITE_MISSING_AT,
            cite.block,
            cite.start..cite.end,
            format!(
                "short-form citation needs \"at\" before the pinpoint page: {}, {} {} at {}",
                name.value, case.volume.value, case.reporter.value, page
            ),
        )
        .suggest(format!(
            "{}, {} {} at {}",
            name.value, case.volume.value, case.reporter.value, page
        )),
    );
}

/// A case citation that this rule reads as a short form that kept its initial page: a
/// bare party name, no court and no year, and no year anywhere in its parallel chain
/// either; a first page and a pinpoint; and none of the things that make the first page
/// belong there after all.
///
/// Shared with `pincite-at-in-full-cite`, which stands down on exactly these citations
/// because `shortform-initial-page` reports them, so that the two cannot come to disagree
/// and leave a citation that neither reports. Everything this leaves out is that rule's,
/// as it was before this one existed.
pub(super) fn keeps_initial_page(ctx: &RuleContext, case: &CaseCite, chain_has_year: bool) -> bool {
    // Under the American tables the scanner reads a court only together with a year, so
    // the court test adds nothing there today.
    if !case.name_is_short || case.court.is_some() || case.year.is_some() || chain_has_year {
        return false;
    }
    // 19.16(e): a database short form keeps its whole identifier — for an unreported
    // decision, `Doe, 2019 U.S. Dist. LEXIS 12345 at *4` — and a public domain or neutral
    // citation's "page" is the decision number, which its short form keeps too. A
    // reporter recite does not know gives no first page it can vouch for; the scanner
    // does not read a short name before one, so this is a guard rather than a case that
    // arises.
    if case.database || case.public_domain || case.neutral || case.reporter_unknown {
        return false;
    }
    // A volume numbered by year is a public domain citation the scanner read through a
    // print reporter's abbreviation — `2013 Ark. App. 760, at 3` shares `Ark. App.` with
    // the bound reports — and its 760 is the decision number the short form keeps. No
    // print reporter's volumes run into the years.
    let year_volume = (1800..=2100).contains(&case.volume.value)
        || ctx
            .tables
            .reporter(&case.reporter.value)
            .is_some_and(|(r, _)| r.volume_is_year);
    if year_volume {
        return false;
    }
    let (Some(name), Some(_), Some(pin)) = (
        case.name.as_ref(),
        case.page.as_ref(),
        case.pincite.as_ref(),
    ) else {
        return false;
    };
    // A paragraph is numbered within the opinion, not the volume, so `¶ 22` alone does not
    // say which case it is in: `Bethke, 345 Wis. 2d 533, ¶ 22` keeps the first page that
    // does, as Wisconsin and Ohio write their short forms.
    if pin.parts.iter().any(|p| matches!(p, PinPart::Paragraph(_))) {
        return false;
    }
    // And the name has to be a name, which begins with a letter once the parenthesis of
    // a parenthetical it opens is set aside: `(McGowan, 69 Ill.2d 73, 75-76)`. In a
    // parallel chain the scanner did not join up, the last reporter's pinpoint is all
    // there is in front of the next — `516 n.9, 20 L. Ed. 2d 776, 781-82 n.9` — and a
    // short name may be read from it; so may the remains of a court-and-date
    // parenthetical, `(6 Cir., 49 F.2d 543, at 547`. The cost is a party whose name opens
    // with a digit, `3M`, which goes unreported and keeps `pincite-at-in-full-cite`.
    name.value
        .trim_start_matches('(')
        .starts_with(char::is_alphabetic)
}

/// `A Juvenile, 334 N.E.2d 617 at 629` and `Lopiano, 805 N.E.2d 522, 525` — a short form
/// that kept the case's initial page beside its pinpoint. ALWD 19.16(b) builds the short
/// form from the party name, the reporter volume, the reporter abbreviation, `at` and the
/// pinpoint reference, and the initial page is not among them; the Indigo Book says it in
/// as many words at R15.2.2, the short form "omits the first page of the case as found in
/// the reporter".
///
/// Recognised by shape, and then by one of two things. The shape is the scanner's: a bare
/// party name and no year, which court_date.rs already reads as a short form, and no year
/// anywhere in the parallel chain either. Then either the writer put `at` before the
/// pinpoint — the short form's word, which a full citation does not take — or an earlier
/// full citation begins at the same page of the same volume under a name this one
/// shortens. Without one of them `Lopiano, 805 N.E.2d 522, 525` could as well be a full
/// citation that lost its name and its parenthetical, and is left alone.
///
/// Only where there is a pinpoint to keep. `Lopiano, 805 N.E.2d 522.` has the same first
/// page and no pinpoint at all; the page it is missing is one only the writer knows, and
/// asking for it is not what this rule is for.
///
/// The shape misses two short forms, and both are read as full citations instead, with a
/// date missing and pincite-at-in-full-cite's comma: `In re Gault, 387 U.S. 1 at 30`,
/// whose procedural phrase the scanner takes for a full case name, and the second member
/// of `Lopiano, 60 Mass. App. Ct. 723 at 726, 805 N.E.2d 522 at 525`, which has no name of
/// its own. docs/rules/pincites.md says so under both rules.
fn check_initial_page(
    ctx: &RuleContext,
    order: usize,
    cite: &Citation,
    case: &CaseCite,
    fulls: &[FullCite],
    chain_has_year: bool,
) {
    if !keeps_initial_page(ctx, case, chain_has_year) {
        return;
    }
    let (Some(name), Some(page), Some(pin)) = (
        case.name.as_ref(),
        case.page.as_ref(),
        case.pincite.as_ref(),
    ) else {
        return;
    };
    let key = case.volume_key();
    let antecedent = || {
        fulls.iter().any(|f| {
            f.volume_key == key
                && f.order < order
                && f.first_page == page.value
                && f.shortened_to(&name.value)
        })
    };
    if !pin.used_at && !antecedent() {
        return;
    }
    // Everything from the first page to the pinpoint gives way to `at `: `617 at ` and
    // `522, ` alike. A `p.` in front of the pinpoint is pincite-page-abbreviation's to
    // delete, so the span stops short of it and the two corrections can both be applied.
    let end = pin.page_abbrev.map_or(pin.start, |(s, _)| s);
    // The message shows the short form whole, so it shows it as the manual writes it. A
    // database citation never reaches here, so an asterisk is one a print reporter's page
    // does not take, and pincite-star-page is deleting it.
    let pinpoint = pin.raw.trim().replace('*', "");
    ctx.push(
        Finding::new(
            ids::SHORTFORM_INITIAL_PAGE,
            cite.block,
            page.start..end,
            format!(
                "a short-form citation drops the initial page and gives the pinpoint after \"at\": {}, {} {} at {}",
                name.value,
                case.volume.value,
                case.reporter.value,
                pinpoint
            ),
        )
        .suggest("at "),
    );
}

fn check_id(
    ctx: &RuleContext,
    order: usize,
    cite: &Citation,
    idc: &IdCite,
    citations: &[Citation],
    group_sizes: &[usize],
) {
    let block = cite.block;
    let raw = idc.raw.as_str();
    let kw_range = cite.start..cite.start + raw.len();

    // Form. Which word means "the same source again" is the manual's choice: `Id.` in the
    // United States, `ibid` in Canada (McGill 1.4.1). Each schema reports the other's, so
    // neither leaks into a document written under the other.
    let conv = ctx.config.conventions();
    // Every message about the short form names the keyword this manual uses. "Id." in a
    // McGill document, pointing at the word "Ibid", is the wrong manual's vocabulary.
    let keyword = conv.id_capitalised();
    let lower = raw.to_ascii_lowercase();
    let keyword_is_id = conv.id_lowercase().starts_with("id");
    let written_is_ibid = lower.starts_with("ibid");
    let all_capitals = raw.chars().filter(|c| c.is_alphabetic()).count() > 1
        && raw
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase());
    // Whatever else is wrong, the replacement is capitalised as 18.3(b) says: a capital
    // `I` where `id.` opens the short citation, a lower-case `i` anywhere else in it —
    // so `id` after a citation sentence's end becomes `Id.` and `See ID.` becomes
    // `See id.`, and applying the suggestion does not leave a second defect for the next
    // run to report.
    let text = ctx.block_text(block);
    let before = text[..cite.start.min(text.len())].trim_end();
    let sentence_initial = cite.signal.is_none() && super::ends_a_sentence(before);
    let upper = if cite.signal.is_some() {
        false
    } else if sentence_initial {
        true
    } else {
        raw.starts_with(|c: char| c.is_uppercase())
    };
    // McGill's `Ibid` opens its footnote and is always capitalised.
    let cased = || {
        if upper || !keyword_is_id {
            conv.id_capitalised()
        } else {
            conv.id_lowercase()
        }
    };
    if written_is_ibid == keyword_is_id {
        let correct = cased();
        ctx.push(
            Finding::new(
                ids::ID_FORM,
                block,
                kw_range.clone(),
                format!("this manual's short form for the same source is {correct:?}, not {raw:?}"),
            )
            .suggest(correct),
        );
    } else if all_capitals {
        let correct = cased();
        ctx.push(
            Finding::new(
                ids::ID_FORM,
                block,
                kw_range.clone(),
                format!("{raw:?} is written {correct:?}"),
            )
            .suggest(correct),
        );
    } else if conv.abbreviation_periods && !raw.ends_with('.') {
        ctx.push(
            Finding::new(
                ids::ID_FORM,
                block,
                kw_range.clone(),
                format!("{raw:?} is missing its period"),
            )
            .suggest(cased()),
        );
    } else if !conv.abbreviation_periods
        && raw.ends_with('.')
        && !ends_the_sentence(ctx.block_text(block), kw_range.end)
    {
        let correct = if raw.starts_with(|c: char| c.is_uppercase()) {
            conv.id_capitalised()
        } else {
            conv.id_lowercase()
        };
        ctx.push(
            Finding::new(
                ids::ID_FORM,
                block,
                kw_range.clone(),
                format!("{raw:?} takes no period in this manual"),
            )
            .suggest(correct),
        );
    } else if raw.ends_with("..") {
        ctx.push(
            Finding::new(
                ids::ID_FORM,
                block,
                kw_range.clone(),
                format!("{raw:?} has a doubled period"),
            )
            .suggest(cased()),
        );
    } else {
        let starts_upper = raw.starts_with(|c: char| c.is_uppercase());
        if sentence_initial && !starts_upper {
            let correct = conv.id_capitalised();
            ctx.push(
                Finding::new(
                    ids::ID_FORM,
                    block,
                    kw_range.clone(),
                    format!("capitalise {correct:?} when it begins a citation sentence"),
                )
                .suggest(correct),
            );
        } else if !sentence_initial && starts_upper && cite.signal.is_some() {
            let correct = conv.id_lowercase();
            ctx.push(
                Finding::new(
                    ids::ID_FORM,
                    block,
                    kw_range.clone(),
                    format!("{correct:?} is lower case when it follows a signal"),
                )
                .suggest(correct),
            );
        }
    }

    // ALWD 18.3(d) prints `Id. at 321.` and McGill 1.4.2 prints `Ibid at para 9`: in
    // neither manual does anything separate the keyword from "at". The comma is read from
    // the text rather than from the parsed pincite, because a McGill pinpoint is a
    // paragraph rather than a page and does not parse as one — which left the check
    // silent on `Ibid, at para 9`, the very error it exists to report.
    {
        let text = ctx.block_text(block);
        let after = &text[kw_range.end.min(text.len())..];
        if let Some(caps) = comma_before_at().captures(after) {
            let comma = caps.get(1).expect("capture group");
            let at = kw_range.end + comma.start();
            ctx.push(
                Finding::new(
                    ids::ID_FORM,
                    block,
                    at..at + 1,
                    format!("no comma between {keyword:?} and \"at\""),
                )
                .suggest(""),
            );
        }
    }

    // Antecedent: the last authority cited, ignoring anything inside an explanatory
    // parenthetical — `Roe ... (citing A; B). Id.` refers to Roe, unambiguously.
    //
    // An internet source counts. ALWD 38.3(a) gives it a short form and 18.3(c) lets id.
    // stand for it, so excluding it made a document whose only authority was a website
    // report every id. in it as having nothing to refer to.
    let prev = match id_antecedent(&ctx.doc.blocks, citations, group_sizes, order) {
        // The authority is one recite does not read — a constitution, a court rule, a
        // book, a bill — and 18.3(c) lets id. stand for any of them.
        IdAntecedent::Unread => return,
        IdAntecedent::None => {
            ctx.push(Finding::new(
                ids::ID_NO_ANTECEDENT,
                block,
                kw_range,
                format!("{keyword:?} has no preceding authority to refer to"),
            ));
            return;
        }
        IdAntecedent::Ambiguous { at, authorities } => {
            ctx.push(Finding::new(
                ids::ID_AFTER_STRING_CITE,
                block,
                kw_range.clone(),
                format!(
                    "the preceding citation contains {authorities} authorities, so \
                     {keyword:?} is ambiguous"
                ),
            ));
            &citations[at]
        }
        IdAntecedent::At(at) => &citations[at],
    };

    // Between two notes the distance is in notes. A reader of the notes never sees the
    // body paragraphs a document reader puts between them, and an id. in the note right
    // after its antecedent's is the guide's own model (18.3, 19.16(g)FN).
    let note = |k: &BlockKind| matches!(k, BlockKind::Footnote { .. } | BlockKind::Endnote { .. });
    let blocks = &ctx.doc.blocks;
    let gap = match (blocks.get(prev.block), blocks.get(cite.block)) {
        (Some(p), Some(c)) if note(&p.kind) && note(&c.kind) => {
            blocks[prev.block.min(cite.block)..cite.block]
                .iter()
                .skip(1)
                .filter(|b| note(&b.kind))
                .count()
                + usize::from(cite.block > prev.block)
        }
        _ => cite.block.saturating_sub(prev.block),
    };
    if gap > ctx.config.options.id_max_block_gap {
        ctx.push(
            Finding::new(
                ids::ID_STALE,
                block,
                kw_range,
                format!("the authority {keyword:?} refers to was last cited {gap} blocks earlier"),
            )
            .note("Repeat the short form instead so the reader does not have to search."),
        );
    }
}

/// What an `Id.` refers to.
pub(crate) enum IdAntecedent {
    /// Nothing is cited before it.
    None,
    /// Something recite does not extract is cited before it, after the last citation
    /// recite did read, so what it stands for is unknown.
    Unread,
    /// The citation before it is a string citation of this many authorities, and it
    /// could mean any of them. `at` is the last of them.
    Ambiguous { at: usize, authorities: usize },
    /// The citation at this index.
    At(usize),
}

/// The antecedent of the `Id.` at `order`: the last authority cited before it, ignoring
/// anything inside an explanatory parenthetical — `Roe ... (citing A; B). Id.` refers
/// to Roe, unambiguously.
///
/// The one reading of it, shared by the `id-*` rules and the table of authorities, so
/// that the table never traces an `Id.` the rules call ambiguous or vice versa.
pub(crate) fn id_antecedent(
    blocks: &[Block],
    citations: &[Citation],
    group_sizes: &[usize],
    order: usize,
) -> IdAntecedent {
    let cite = &citations[order];
    let Some((at, prev)) = citations[..order]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, c)| !c.nested)
    else {
        return if unread_authority(blocks, None, cite) {
            IdAntecedent::Unread
        } else {
            IdAntecedent::None
        };
    };
    // Where the citations before this one end. A nested citation sits inside `prev`'s
    // parenthetical, so the furthest end, not `prev`'s, is where unread text can start.
    let from = citations[at..order]
        .iter()
        .map(|c| (c.block, c.end))
        .max()
        .unwrap_or((prev.block, prev.end));
    let authorities = group_sizes.get(prev.group).copied().unwrap_or(1);
    if unread_authority(blocks, Some(from), cite) {
        // `See Roe v. Wade, …; U.S. Const. amend. XIV, § 1.` — the authority recite does
        // not read is another member of the string, and the string is what id. follows.
        if from.0 == prev.block && starts_string_member(blocks, from) && prev.group != cite.group {
            return IdAntecedent::Ambiguous {
                at,
                authorities: authorities + 1,
            };
        }
        return IdAntecedent::Unread;
    }
    if !matches!(prev.kind, CiteKind::Id(_)) && prev.group != cite.group && authorities == 1 {
        let text = blocks.get(prev.block).map_or("", |b| b.text.as_str());
        let before = text.get(..prev.lead_end().min(text.len())).unwrap_or("");
        let lo = citations[..at]
            .iter()
            .rev()
            .find(|c| c.block == prev.block)
            .map_or(0, |c| c.end.min(before.len()));
        let lead = &before[lo..];
        // The same with the unread member first: `U.S. Const. amend. XIV, § 1; Roe v.
        // Wade, …`.
        let unread_first = lead.trim_end().ends_with(';') && unread_citation_shape(lead);
        // Chart 3.1's `Compare A, with B` cites two authorities, which 4.1 groups no
        // differently from a string: the `with` authority is not the only source.
        let compared = lo > 0 && regex!(r"^[^;]*,\s*(?:and\s+)?with\s*$").is_match(lead);
        if unread_first || compared {
            return IdAntecedent::Ambiguous { at, authorities: 2 };
        }
    }
    // `See supra Part III` and `supra note 14 and accompanying text` point at this
    // document, and 18.3(c) excepts them by name: "Use id. for any source except … an
    // internal cross-reference (Rule 17)." `check_supra` reads them the same way.
    if let CiteKind::Supra(s) = &prev.kind {
        let text = blocks.get(prev.block).map_or("", |b| b.text.as_str());
        if s.name.is_none() && (s.note.is_some() || parse::is_cross_reference(text, s.keyword.end))
        {
            return IdAntecedent::None;
        }
    }
    if !matches!(prev.kind, CiteKind::Id(_)) && authorities > 1 && prev.group != cite.group {
        return IdAntecedent::Ambiguous { at, authorities };
    }
    IdAntecedent::At(at)
}

/// Does the text between `from` (a block and offset; the document's start for `None`)
/// and `cite` hold an authority recite does not extract?
///
/// recite reads cases, codes, regulations, periodicals and a few more, but ALWD 18.3(c)
/// lets id. stand for any authority: a constitution (20.3), a court rule (23.1), a bill
/// (22.2), a book (27.6), a deposition (32.6), a film (35.12). An `Id.` after one of those
/// is correct, and reporting it as having nothing to refer to — or tracing it past it to
/// the case before — is wrong. What a citation to any of them carries, and running prose
/// almost never does, is one of: a section or paragraph sign, `Const.`, a court rule's
/// `R.`, a parenthetical closing on a year or on `n.d.` (33.1's speech), a volume-abbreviation-page
/// run, a URL, The Federalist's number (27.5(c)), an
/// ECF number, or a transcript's page:line.
fn unread_authority(blocks: &[Block], from: Option<(usize, usize)>, cite: &Citation) -> bool {
    let (b0, o0) = from.unwrap_or((0, 0));
    let last = cite.block.min(blocks.len().saturating_sub(1));
    let between = blocks.iter().enumerate().take(last + 1).skip(b0);
    for (b, block) in between {
        let text = block.text.as_str();
        let start = if b == b0 { o0.min(text.len()) } else { 0 };
        let end = if b == cite.block {
            cite.start.min(text.len())
        } else {
            text.len()
        };
        if start >= end {
            continue;
        }
        let mut seg = &text[start..end];
        // The explanatory parentheticals of the citation just read belong to it.
        if b == b0 && from.is_some() {
            while let Some(m) = leading_parenthetical().find(seg) {
                seg = &seg[m.end()..];
            }
        }
        if unread_citation_shape(seg) {
            return true;
        }
    }
    false
}

/// Does the text at `from` go on, past the explanatory parentheticals of the citation
/// that ends there, with the semicolon of a string citation?
fn starts_string_member(blocks: &[Block], (b, o): (usize, usize)) -> bool {
    let Some(text) = blocks
        .get(b)
        .and_then(|bl| bl.text.get(o.min(bl.text.len())..))
    else {
        return false;
    };
    let mut seg = text;
    while let Some(m) = leading_parenthetical().find(seg) {
        seg = &seg[m.end()..];
    }
    seg.trim_start().starts_with(';')
}

fn leading_parenthetical() -> &'static Regex {
    regex!(r"^\s*\((?:[^()]|\([^()]*\))*\)")
}

fn unread_citation_shape(text: &str) -> bool {
    // A sign after a code's name or abbreviation, `U.S.C. §`, `Torts §`, `Compl. ¶` —
    // not `sued under § 1983`, which names a section in prose. A page:line after a
    // transcript's abbreviation, `Tr. 45:3` — not `at 10:30 that morning`. The word
    // boundaries are ASCII ones: a Unicode `\b` sends the regex crate's fast engine to
    // its slowest at the first curly quotation mark or section sign, and this runs over
    // the text before every `Id.`.
    let shape = regex!(
        r"(?x)
          (?:[A-Z][A-Za-z.']*|\))\s?[§¶]
        | (?-u:\b)Const\.
        | (?-u:\b)(?:Fed|Civ|Crim|App|Evid|Bankr|Sup\.\s?Ct)\.\s?R\.
        | (?-u:\b)R\.\s?(?:Civ|Crim|App|Evid|Prof)\.
        | (?-u:\b)\d+\s[A-Z][^,;()\n]{0,80}?\.\s\d+(?-u:\b)
        | https?://
        | \(n\.d\.\)
        | (?-u:\b)The\sFederalist\sNos?\.
        | (?-u:\b)ECF\sNo\.
        | \.\s\d+:\d+(?-u:\b)
        "
    );
    if shape.is_match(text) {
        return true;
    }
    // A parenthetical closing on a year — unless it reads as a sentence: `(after the
    // trial ended in 1989)` has four words a citation's date parenthetical would not,
    // where `(D. Mass. filed Mar. 2, 2020)` has one.
    let dated = regex!(r"\((?:[^()]*[\s,])?(?:1[5-9]|20)\d\d\)");
    let prose = regex!(r"(?-u:\b)[a-z]{3,}(?-u:\b)");
    dated
        .find_iter(text)
        .any(|m| prose.find_iter(m.as_str()).count() < 2)
}

/// Is the period just consumed the full stop of a citation sentence rather than part of
/// the abbreviation? A manual that writes the keyword without a period — McGill's `ibid`
/// — still ends the citation sentence it stands as with one, so `Ibid.` alone is right.
///
/// That sentence need not close the paragraph. `... at 105. Ibid. The Court went further`
/// is three sentences, and reading only the last position of a block made every
/// mid-paragraph `Ibid.` an error whose fix deleted a full stop. What marks the end is a
/// space and then the start of something new; `Ibid. at 107` is the keyword's own period
/// and is still reported.
fn ends_the_sentence(text: &str, at: usize) -> bool {
    let rest = &text[at.min(text.len())..];
    if rest.trim().is_empty() {
        return true;
    }
    let next = rest.trim_start();
    // `Ibid.,` and `Ibid.)` continue the citation; a full stop is followed by a space.
    if next.len() == rest.len() {
        return false;
    }
    next.starts_with(|c: char| c.is_uppercase() || c == '"' || c == '\u{201c}')
}

/// The comma a writer puts between the short-form keyword and its pinpoint — `Id., at
/// 165`, `Ibid, at para 9` — whatever the pinpoint is counted in.
fn comma_before_at() -> &'static Regex {
    regex!(r"^\s*(,)\s*at\b")
}

fn check_supra(
    ctx: &RuleContext,
    order: usize,
    cite: &Citation,
    s: &SupraCite,
    citations: &[Citation],
    fulls: &[FullCite],
) {
    let block = cite.block;
    let kw = s.keyword.start..s.keyword.end;
    let forward = s.keyword.value.eq_ignore_ascii_case("infra");

    // `See supra Part III` points inside this document, not at a cited source.
    if parse::is_cross_reference(ctx.block_text(block), s.keyword.end) {
        return;
    }

    // `42 U.S.C. § 1983, supra, at 5` — the antecedent is the citation immediately before,
    // which carries no name of its own for `find_supra_name` to pick up.
    if s.name.is_none() {
        if let Some(prev) = citations[..order]
            .iter()
            .rev()
            .find(|c| c.block == cite.block)
        {
            let text = ctx.block_text(block);
            let between = &text[prev.end.min(cite.start)..cite.start.min(text.len())];
            let adjacent = between.trim().trim_end_matches(',').is_empty();
            if adjacent && matches!(prev.kind, CiteKind::Case(_) | CiteKind::Statute(_)) {
                ctx.push(
                    Finding::new(
                        ids::SUPRA_FOR_CASE,
                        block,
                        kw,
                        format!(
                            "the authority before \"{}\" is a {}, which takes its own short form",
                            s.keyword.value,
                            match prev.kind {
                                CiteKind::Statute(_) => "statute",
                                _ => "case",
                            }
                        ),
                    )
                    .note(
                        "Cases, statutes, constitutions, regulations, and legislative \
                         materials all take their own short forms rather than supra.",
                    ),
                );
                return;
            }
        }
    }

    if let Some(name) = s.name.as_ref() {
        let n = name.value.trim();
        // `supra` may not stand in for a case, a statute, or a constitution.
        // A constitution is the name ending in `Const.` (20.1), not any name holding the
        // abbreviation: 27.1(b)(3) abbreviates an institutional author, so the American
        // Constitution Society is `Am. Const. Soc’y`, and a supra to it is correct.
        let looks_like_statute = n.contains("U.S.C.")
            || n.contains("C.F.R.")
            || regex!(r"\bConst\.(?:\s+(?:art|amend|pmbl)\.|\s*$)").is_match(n);
        // A name that is a party's is also an author's when a work by someone of that
        // name is cited too — `United States v. Nixon` and `Richard Nixon, RN: The
        // Memoirs` — and supra cannot mean the case, so it means the work.
        let matches_case = fulls
            .iter()
            .any(|f| f.order < order && f.short_names.contains(n))
            && !named_as_author(ctx, cite, n);
        if looks_like_statute || matches_case {
            ctx.push(
                Finding::new(
                    ids::SUPRA_FOR_CASE,
                    block,
                    kw,
                    format!(
                        "{:?} may not be cited with \"{}\"; use the source's own short form",
                        n, s.keyword.value
                    ),
                )
                .note(
                    "Cases, statutes, constitutions, regulations, and legislative materials \
                     all take their own short forms rather than supra.",
                ),
            );
            return;
        }
    }

    if forward || s.note.is_some() {
        return; // `infra` points forward; a note reference names its own antecedent
    }

    // With no source name attached, `supra` is an internal cross-reference — "as noted
    // supra", "see discussion supra" — and there is nothing to look up.
    if s.name.is_none() {
        return;
    }

    let has_antecedent = match s.name.as_ref() {
        Some(name) => {
            let n = name.value.trim();
            if n.is_empty() {
                false
            } else {
                let earlier_in_block =
                    &ctx.block_text(cite.block)[..cite.start.min(ctx.block_text(cite.block).len())];
                let earlier = |needle: &str| {
                    earlier_in_block.contains(needle)
                        || ctx.doc.blocks[..cite.block.min(ctx.doc.blocks.len())]
                            .iter()
                            .any(|b| b.text.contains(needle))
                };
                let parts = supra_name_parts(n);
                earlier(n) || !parts.is_empty() && parts.iter().all(|part| earlier(part))
            }
        }
        None => citations[..order]
            .iter()
            .any(|c| !matches!(c.kind, CiteKind::Id(_))),
    };

    if !has_antecedent {
        ctx.push(Finding::new(
            ids::SUPRA_NO_ANTECEDENT,
            block,
            kw,
            match s.name.as_ref() {
                Some(n) => format!(
                    "{:?} is not cited in full anywhere earlier in the document",
                    n.value
                ),
                None => "\"supra\" has no earlier authority to refer to".to_string(),
            },
        ));
    }
}

/// Is `name` cited before `cite` as an author: a given name or initial before it and a
/// comma after, the way 27.1 opens a book or 28.1 an article (`Richard Nixon, RN`)?
fn named_as_author(ctx: &RuleContext, cite: &Citation, name: &str) -> bool {
    if name.is_empty() || name.contains(" v. ") {
        return false;
    }
    // The workspace's regex has no `\p{..}` tables; a given name opens with a capital
    // and goes on in word characters. The surname and its comma are found as a string,
    // and only the text just before each is matched: a pattern built around the name was
    // a regex compiled for every `supra`, then run over the whole document before it with
    // no literal to look for first.
    let given = regex!(r"(?:^|[\s(])([A-Z][\w’'\-]*\.?(?:\s+[A-Z][\w’'\-]*\.?)*)\s+$");
    let needle = format!("{name},");
    // A party named in full after `v.` — `Doe v. Richard Nixon,` — is not an author.
    let in_text = |text: &str| {
        text.match_indices(&needle).any(|(at, _)| {
            // Far enough back for any run of given names and initials.
            let mut lo = source::floor_char_boundary(text, at.saturating_sub(120));
            if lo > 0 {
                // From a space, so that `^` is not the middle of a word.
                match text[lo..at].find(char::is_whitespace) {
                    Some(i) => lo += i,
                    None => return false,
                }
            }
            given.captures(&text[lo..at]).is_some_and(|c| {
                let start = lo + c.get(1).map_or(0, |g| g.start());
                !text[..start].trim_end().ends_with(" v.") && !text[..start].ends_with("v.")
            })
        })
    };
    let blocks = &ctx.doc.blocks;
    let here = ctx.block_text(cite.block);
    blocks[..cite.block.min(blocks.len())]
        .iter()
        .any(|b| in_text(&b.text))
        || in_text(&here[..cite.start.min(here.len())])
}

/// The surnames a `supra` names, each to be looked for on its own.
///
/// ALWD 27.6(a) shortens a work by two or three authors to their surnames joined by `&`
/// (`Galie & Bopst, supra`), by four or more to the first and `et al.`, and keeps the
/// volume of a multivolume work in front (`1 Owen & Davis, supra`). The full citation
/// spells the authors out — `Peter J. Galie & Christopher Bopst` — so the joined string
/// is never in it, but every surname is. An empty result means the name has no such
/// parts, and the verbatim match is the only test.
fn supra_name_parts(name: &str) -> Vec<&str> {
    let written = name.trim();
    let name = written
        .split_once(' ')
        .filter(|(vol, _)| !vol.is_empty() && vol.chars().all(|c| c.is_ascii_digit()))
        .map_or(written, |(_, rest)| rest.trim());
    let name = name.strip_suffix("et al.").map_or(name, str::trim_end);
    let name = name.trim_end_matches(',').trim();
    let parts: Vec<&str> = name
        .split([',', '&'])
        .flat_map(|p| p.split(" and "))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let says_nothing_new = match parts.as_slice() {
        [] => true,
        [only] => *only == written,
        _ => false,
    };
    if says_nothing_new {
        return Vec::new();
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::{ends_the_sentence, short_names};

    #[test]
    fn a_citation_sentence_may_close_mid_paragraph() {
        // `R v Oakes ... at 105. Ibid. The Court went further in a later case.`
        let text = "at 105. Ibid. The Court went further.";
        assert!(ends_the_sentence(text, "at 105. Ibid.".len()));
        // The same keyword closing the paragraph, which always worked.
        assert!(ends_the_sentence("at 105. Ibid.", "at 105. Ibid.".len()));
        // A quotation may open the sentence that follows.
        assert!(ends_the_sentence(
            "Ibid. \"The rule is settled.\"",
            "Ibid.".len()
        ));
    }

    #[test]
    fn a_period_the_sentence_does_not_need_is_still_reported() {
        // `Ibid. at 107` — the period is the abbreviation's, and McGill drops it.
        assert!(!ends_the_sentence("Ibid. at 107.", "Ibid.".len()));
        // Nothing separates the keyword from what follows it.
        assert!(!ends_the_sentence("Ibid., at para 9.", "Ibid.".len()));
        assert!(!ends_the_sentence("(Ibid.)", "(Ibid.".len()));
    }

    #[test]
    fn short_names_prefer_the_distinctive_party() {
        let n = short_names("United States v. Nixon");
        assert!(n.contains("Nixon"), "{n:?}");
        assert!(!n.contains("United States"), "{n:?}");

        let n = short_names("Roe v. Wade");
        assert!(n.contains("Roe") && n.contains("Wade"));
    }

    #[test]
    fn short_names_handle_procedural_phrases() {
        let n = short_names("In re Grand Jury Subpoena");
        assert!(n.contains("In re Grand Jury Subpoena"));
        assert!(n.contains("Grand Jury Subpoena"));
    }

    #[test]
    fn short_names_use_last_word_of_a_long_party() {
        let n = short_names("Planned Parenthood of Southeastern Pennsylvania v. Casey");
        assert!(n.contains("Casey"));
        assert!(n.contains("Planned"));
    }
}

#[cfg(test)]
mod short_name_tests {
    use super::short_name_candidates;

    #[test]
    fn the_first_party_names_the_case() {
        let c = short_name_candidates("Roe v. Wade");
        assert_eq!(c.first().map(String::as_str), Some("Roe"));
        assert!(c.iter().any(|s| s == "Wade"), "{c:?}");
    }

    #[test]
    fn an_institutional_litigant_yields_to_the_other_party() {
        // `United States, 418 U.S. at 705` identifies nothing.
        assert_eq!(
            short_name_candidates("United States v. Nixon")
                .first()
                .map(String::as_str),
            Some("Nixon")
        );
        assert_eq!(
            short_name_candidates("People v. Anderson")
                .first()
                .map(String::as_str),
            Some("Anderson")
        );
    }

    #[test]
    fn a_party_is_offered_whole_and_never_a_word_of_it() {
        let c = short_name_candidates("Anderson v. Liberty Lobby, Inc.");
        assert_eq!(c.first().map(String::as_str), Some("Anderson"));
        assert!(c.iter().any(|s| s == "Liberty Lobby, Inc."), "{c:?}");
        // `Inc.` and `Liberty` each name nothing.
        assert!(!c.iter().any(|s| s == "Inc." || s == "Liberty"), "{c:?}");
    }

    #[test]
    fn an_institutional_party_is_not_cut_down_to_its_first_word() {
        // `United, 418 U.S. at 705` is not a citation to anything.
        let c = short_name_candidates("United States v. Nixon");
        assert!(!c.iter().any(|s| s == "United"), "{c:?}");
        assert!(c.iter().any(|s| s == "United States"), "{c:?}");
    }

    #[test]
    fn an_in_re_case_keeps_its_prefix() {
        assert_eq!(
            short_name_candidates("In re Marriage of Smith")
                .first()
                .map(String::as_str),
            Some("In re Marriage of Smith")
        );
    }

    #[test]
    fn two_common_parties_still_offer_something_rather_than_nothing() {
        // Neither party distinguishes it, so there is no good answer — but an empty list
        // would mean the caller silently offers no short form at all.
        let c = short_name_candidates("United States v. State of California");
        assert!(!c.is_empty(), "{c:?}");
    }

    #[test]
    fn a_leading_the_is_dropped() {
        let c = short_name_candidates("The Florida Star v. B.J.F.");
        assert_eq!(c.first().map(String::as_str), Some("Florida Star"));
    }
}
