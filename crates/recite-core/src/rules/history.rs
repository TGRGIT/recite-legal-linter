//! Prior and subsequent history.
//!
//! A full citation may say what became of the decision — `aff'd`, `rev'd`, `cert.
//! denied` — or what it did to an earlier one — `aff'g`, `rev'g`. ALWD 19.8 and 19.9 and
//! Bluebook R10.7 give the phrases and the form; `history-same-year` already reads the
//! years for 19.8(d). Two more things about a history citation can be checked without
//! any database, because they follow from what the words mean:
//!
//! * **The order in time.** What happened to a decision afterwards cannot be dated
//!   before it, and what came before cannot be dated after it. `history-year-order`
//!   reports the pair, as an error: one of the two years is wrong.
//! * **The court.** A decision is affirmed, reversed or vacated, and certiorari or
//!   review is granted or denied, by a court that hears appeals from the one that
//!   decided it. `history-court-mismatch` reports history attributed to a court that
//!   does not — a district court affirming a court of appeals, one circuit affirming
//!   another — as a warning, because a court recite has placed wrongly would draw the
//!   same finding and the hierarchy is the one thing here that is a table rather than a
//!   fact of the citation.
//!
//! Both read the phrase itself. `reh'g denied`, `modified`, `overruled by` and the like
//! say nothing about which court, so they are not put to the second test; and a phrase in
//! the present participle — `aff'g`, `rev'g`, `vacating` — is prior history, which runs
//! the other way in both time and hierarchy (19.9). A citation whose court or year
//! recite cannot resolve draws nothing.

use super::{ids, Finding, ParallelChains, RuleContext};
use crate::data::{ResolvedCourt, Tables};
use crate::parse::{CaseCite, Citation, CiteKind, ParsedDocument};
use crate::source::Document;
use crate::{authority, data};

/// Which way a history phrase runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// What became of the cited decision: `aff'd`, `cert. denied`.
    Subsequent,
    /// What the cited decision did to an earlier one: `aff'g`, `rev'g`.
    Prior,
}

pub fn run(ctx: &RuleContext) {
    if !ctx.enabled(ids::HISTORY_YEAR_ORDER) && !ctx.enabled(ids::HISTORY_COURT_MISMATCH) {
        return;
    }
    let citations = &ctx.parsed.citations;
    let chains = ctx.chains();
    let phrases = &ctx.tables.case_words().history;
    for (idx, cite) in citations.iter().enumerate() {
        let CiteKind::Case(case) = &cite.kind else {
            continue;
        };
        if case.short_form || cite.nested {
            continue;
        }
        // The phrase follows the last member of the decision's parallel chain.
        if chains.has_parallel_successor(idx) {
            continue;
        }
        let after = &ctx.block_text(cite.block)[cite.end..];
        let Some((phrase, phrase_end)) = phrases.phrase_after_span(after) else {
            continue;
        };
        // The history citation is the next one in the block, and it must follow the
        // phrase directly. History the parser does not read as a citation — `perm.
        // app. denied (Tenn. 2005)`, `appeal docketed, No. 05-1234` — leaves the next
        // citation unrelated, and judging it would be wrong twice over.
        let Some(next) = citations.get(idx + 1) else {
            continue;
        };
        if next.block != cite.block || !matches!(next.kind, CiteKind::Case(_)) {
            continue;
        }
        let Some(gap) = next
            .start
            .checked_sub(cite.end + phrase_end)
            .and_then(|n| after.get(phrase_end..phrase_end + n))
        else {
            continue;
        };
        // After `sub nom.` comes the other name, which the scanner may leave outside
        // the citation; a name is words, never a number, a bracket or a semicolon.
        let gap = gap.trim();
        // `sub nom.` may be part of the phrase the table knows (`cert. denied sub
        // nom.`) or follow one it does (`rev'd sub nom.`).
        let under_another_name = sub_nom(phrase) || sub_nom(gap);
        let adjacent = gap.is_empty()
            || gap == ","
            || (under_another_name
                && !gap.contains([';', '(', ')'])
                && !gap.chars().any(|c| c.is_ascii_digit()));
        if !adjacent {
            continue;
        }
        let decision = chain_of(ctx, chains, chains.head[idx]);
        let history = chain_of(ctx, chains, idx + 1);
        let direction = direction_of(phrase);
        check_years(ctx, next, phrase, direction, &decision, &history);
        // `rev'd sub nom.` names a related case under another name, which may have
        // travelled by another route: consolidated appeals reach different circuits
        // from one decision below. The years still run one way; the court is not judged.
        if implies_review(phrase) && !under_another_name {
            check_courts(ctx, next, phrase, direction, &decision, &history);
        }
    }
}

/// The decision the citation at `idx` is the prior or subsequent history of: the head of
/// the parallel chain just before it, followed back through any history that chain is
/// itself part of (`aff'd, 520 U.S. 300 (1997), cert. denied, …`), when all that
/// separates them is a phrase from Chart 19.3 and, for a decision reported under another
/// name, `sub nom.` and that name. The same adjacency [`run`] requires.
///
/// ALWD 4.2(e): a case's place in a string is fixed by the decision itself. Its prior or
/// subsequent history stays attached to that decision's full citation and takes no
/// position of its own, so authorities are ordered by the decisions their histories
/// belong to, and a table of authorities lists the history inside that decision's entry
/// rather than as a decision of its own.
pub(crate) fn history_root(
    doc: &Document,
    parsed: &ParsedDocument,
    tables: &Tables,
    chains: &ParallelChains,
    idx: usize,
) -> Option<usize> {
    let citations = &parsed.citations;
    let phrases = &tables.case_words().history;
    let mut at = chains.head.get(idx).copied()?;
    let mut root = None;
    // Each step moves to an earlier chain, so the walk ends.
    while let Some(prev) = at.checked_sub(1) {
        let (before, cite) = (&citations[prev], &citations[at]);
        if before.block != cite.block
            || !matches!(cite.kind, CiteKind::Case(_))
            || !matches!(&before.kind, CiteKind::Case(c) if !c.short_form)
            || before.nested
        {
            break;
        }
        let Some(between) = doc
            .blocks
            .get(cite.block)
            .and_then(|b| b.text.get(before.end..cite.start))
        else {
            break;
        };
        let Some((phrase, end)) = phrases.phrase_after_span(between) else {
            break;
        };
        let gap = between[end..].trim();
        let renamed = sub_nom(phrase) || sub_nom(gap);
        let adjacent = gap.is_empty()
            || gap == ","
            || (renamed
                && !gap.contains([';', '(', ')'])
                && !gap.chars().any(|c| c.is_ascii_digit()));
        if !adjacent {
            break;
        }
        at = chains.head[prev];
        root = Some(at);
    }
    root
}

/// The members of the parallel chain whose head is `head`.
fn chain_of<'a>(ctx: &'a RuleContext, chains: &ParallelChains, head: usize) -> Vec<&'a CaseCite> {
    ctx.parsed
        .citations
        .iter()
        .enumerate()
        .skip(head)
        .take_while(|(i, _)| chains.head[*i] == head)
        .filter_map(|(_, c)| c.as_case())
        .collect()
}

fn year_of(chain: &[&CaseCite]) -> Option<i32> {
    chain.iter().find_map(|c| c.year.as_ref().map(|y| y.value))
}

fn court_of(ctx: &RuleContext, chain: &[&CaseCite]) -> Option<ResolvedCourt> {
    chain.iter().find_map(|c| ctx.tables.court_of_case(c))
}

/// ALWD 19.9: prior history takes the phrases in the present participle — the cited
/// decision affirming, reversing or vacating an earlier one. Named outright rather than
/// read off the ending, because `reh'g` is a noun and `certifying question to` points
/// at the answer that came later.
fn direction_of(phrase: &str) -> Direction {
    let first = phrase.split_whitespace().next().unwrap_or("");
    let folded = data::fold_apostrophes(first).to_lowercase();
    match folded.as_str() {
        "aff'g" | "rev'g" | "vacating" | "modifying" | "overruling" | "enforcing"
        | "dismissing" => Direction::Prior,
        _ => Direction::Subsequent,
    }
}

/// Is the phrase one of prior history, the cited decision acting on an earlier one?
pub(super) fn is_prior(phrase: &str) -> bool {
    matches!(direction_of(phrase), Direction::Prior)
}

/// `rev'd sub nom.`, `cert. denied sub nom.`: the history is of the same decision under
/// another name.
pub(super) fn sub_nom(text: &str) -> bool {
    text.to_lowercase().starts_with("sub nom") || text.to_lowercase().contains(" sub nom")
}

/// Does the phrase say that one court reviewed the other's decision?
///
/// Affirmance, reversal, vacatur, certiorari, review and appeal do. Rehearing,
/// modification, amendment, withdrawal, acquiescence, an argument, a filing, and being
/// overruled, abrogated, superseded or recognised by a later case do not: those may be
/// the same court, an agency, or an unrelated case.
fn implies_review(phrase: &str) -> bool {
    let folded = data::fold_apostrophes(phrase).to_lowercase();
    let first = folded.split_whitespace().next().unwrap_or("");
    matches!(
        first,
        "aff'd"
            | "aff'g"
            | "rev'd"
            | "rev'g"
            | "vacated"
            | "vacating"
            | "cert."
            | "perm."
            | "prob."
            | "mandamus"
            | "appeal"
            | "dismissing"
            | "review"
    ) && !matches!(
        folded.as_str(),
        // Filings and pending matters name no court's decision.
        "appeal docketed" | "appeal filed" | "cert. pending" | "petition for cert. filed"
    )
}

fn check_years(
    ctx: &RuleContext,
    next: &Citation,
    phrase: &str,
    direction: Direction,
    decision: &[&CaseCite],
    history: &[&CaseCite],
) {
    let (Some(decided), Some(dated)) = (year_of(decision), year_of(history)) else {
        return;
    };
    let backwards = match direction {
        Direction::Subsequent => dated < decided,
        Direction::Prior => dated > decided,
    };
    if !backwards {
        return;
    }
    let message = match direction {
        Direction::Subsequent => format!(
            "{phrase} points at a decision of {dated}, before the {decided} decision it is \
             the subsequent history of"
        ),
        Direction::Prior => format!(
            "{phrase} points at a decision of {dated}, after the {decided} decision it is \
             the prior history of"
        ),
    };
    ctx.push(
        Finding::new(
            ids::HISTORY_YEAR_ORDER,
            next.block,
            next.start..next.end,
            message,
        )
        .note("One of the two years is wrong; check both against the reporters."),
    );
}

fn check_courts(
    ctx: &RuleContext,
    next: &Citation,
    phrase: &str,
    direction: Direction,
    decision: &[&CaseCite],
    history: &[&CaseCite],
) {
    let (Some(decided_by), Some(history_by)) = (court_of(ctx, decision), court_of(ctx, history))
    else {
        return;
    };
    // Subsequent history is a higher court acting on this decision; prior history is
    // this court acting on a lower one.
    let (higher, lower, higher_chain) = match direction {
        Direction::Subsequent => (&history_by, &decided_by, history),
        Direction::Prior => (&decided_by, &history_by, decision),
    };
    // The court map is today's. Until 1 October 1981 the Fifth Circuit heard the appeals
    // of Georgia, Florida and Alabama, whose districts the table now places in the
    // Eleventh (19.6(c)(2)); a Fifth Circuit decision of that time over one of them is the
    // ordinary history it looks like.
    let higher_year = higher_chain
        .iter()
        .find_map(|c| c.year.as_ref())
        .map(|y| y.value);
    if higher.abbrev == "5th Cir."
        && lower.circuit.as_deref() == Some("11th Cir.")
        && higher_year.is_none_or(|y| y <= 1981)
    {
        return;
    }
    if authority::reviews(higher, lower) != Some(false) {
        return;
    }
    let message = match direction {
        Direction::Subsequent => format!(
            "{phrase} points at a decision of {}, which does not review {}",
            history_by.abbrev, decided_by.abbrev
        ),
        Direction::Prior => format!(
            "{phrase} points at a decision of {}, which {} does not review",
            history_by.abbrev, decided_by.abbrev
        ),
    };
    ctx.push(
        Finding::new(
            ids::HISTORY_COURT_MISMATCH,
            next.block,
            next.start..next.end,
            message,
        )
        .note(
            "Either the history belongs to another case, or one of the two courts is \
             misnamed; check the citation against the reporter.",
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::{Catalog, Diagnostic, Host, Linter, Schema, Severity};

    fn lint(text: &str) -> Vec<Diagnostic> {
        let mut cfg = Config::default();
        cfg.options.current_year = Some(2026);
        Linter::new(cfg, Host::in_year(2026))
            .lint_str(text, None)
            .unwrap()
            .diagnostics
    }

    fn fired(rule: &str, text: &str) -> Vec<Diagnostic> {
        lint(text).into_iter().filter(|d| d.rule == rule).collect()
    }

    #[test]
    fn phrases_know_which_way_they_run() {
        assert_eq!(direction_of("reh'g denied"), Direction::Subsequent);
        assert_eq!(direction_of("reh'g granted"), Direction::Subsequent);
        assert_eq!(
            direction_of("certifying question to"),
            Direction::Subsequent
        );
        assert_eq!(direction_of("aff'd"), Direction::Subsequent);
        assert_eq!(direction_of("cert. denied"), Direction::Subsequent);
        assert_eq!(
            direction_of("aff'd in part, rev'd in part"),
            Direction::Subsequent
        );
        assert_eq!(direction_of("aff'g"), Direction::Prior);
        assert_eq!(direction_of("rev'g"), Direction::Prior);
        assert_eq!(direction_of("vacating as moot"), Direction::Prior);
        assert_eq!(direction_of("overruled by"), Direction::Subsequent);
        assert_eq!(direction_of("overruling"), Direction::Prior);
    }

    #[test]
    fn only_a_reviewing_phrase_is_put_to_the_court_test() {
        for p in [
            "aff'd",
            "rev'd in part",
            "vacated",
            "cert. denied",
            "aff'g",
            "appeal dismissed",
            "perm. app. denied",
        ] {
            assert!(implies_review(p), "{p}");
        }
        for p in [
            "reh'g denied",
            "modified",
            "overruled by",
            "amended by",
            "argued",
            "appeal docketed",
            "cert. pending",
            "acq.",
            "withdrawn",
        ] {
            assert!(!implies_review(p), "{p}");
        }
    }

    #[test]
    fn subsequent_history_dated_before_the_decision_is_an_error() {
        let d = fired(
            "history-year-order",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2003).",
        );
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].severity, Severity::Error);
        assert_eq!(d[0].snippet, "550 U.S. 1 (2003)");
        assert!(
            d[0].message
                .starts_with("aff'd points at a decision of 2003, before the 2005 decision"),
            "{}",
            d[0].message
        );
        // The same year, and a later one, are fine; so is a chain whose year sits on its
        // last member.
        for ok in [
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2007).",
            "Doe v. Roe, 400 F.3d 100 (7th Cir.), aff'd, 550 U.S. 1 (2005).",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 546 U.S. 1, 126 S. Ct. 5 (2007).",
            "Doe v. Roe, 400 F.3d 100, 93 S. Ct. 705 (7th Cir. 2005), aff'd, 550 U.S. 1 (2007).",
        ] {
            assert!(fired("history-year-order", ok).is_empty(), "{ok}");
        }
    }

    #[test]
    fn prior_history_dated_after_the_decision_is_an_error() {
        let bad = "Salinger v. Random House, Inc., 811 F.2d 90 (2d Cir. 1987), rev'g, 650 F. Supp. 413 (S.D.N.Y. 1989).";
        let d = fired("history-year-order", bad);
        assert_eq!(d.len(), 1, "{d:#?}");
        assert!(
            d[0].message.contains("after the 1987 decision"),
            "{}",
            d[0].message
        );
        let ok = "Salinger v. Random House, Inc., 811 F.2d 90 (2d Cir. 1987), rev'g, 650 F. Supp. 413 (S.D.N.Y. 1986).";
        assert!(fired("history-year-order", ok).is_empty());
    }

    #[test]
    fn history_from_a_court_that_does_not_review_the_cited_one() {
        let cases = [
            ("Doe v. Roe, 400 F.3d 100 (9th Cir. 2005), aff'd, 500 F.3d 1 (7th Cir. 2007).", "7th Cir., which does not review 9th Cir."),
            ("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), cert. denied, 300 F. Supp. 2d 1 (N.D. Ill. 2006).", "N.D. Ill., which does not review 7th Cir."),
            ("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 100 N.E.2d 1 (Ill. 2006).", "Ill., which does not review 7th Cir."),
            ("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), rev'g, 300 F. Supp. 2d 1 (N.D. Cal. 2004).", "N.D. Cal., which 7th Cir. does not review"),
        ];
        for (text, expect) in cases {
            let d = fired("history-court-mismatch", text);
            assert_eq!(d.len(), 1, "{text}\n{d:#?}");
            assert!(d[0].message.ends_with(expect), "{}", d[0].message);
            assert_eq!(d[0].severity, Severity::Warning);
        }
    }

    #[test]
    fn history_from_a_court_that_does_review_it_is_silent() {
        for ok in [
            // The Supreme Court, by reporter alone and by name.
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2007).",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), cert. denied, 126 S. Ct. 5 (2006).",
            // A circuit over its district, a district over its bankruptcy court.
            "Doe v. Roe, 300 F. Supp. 2d 1 (N.D. Ill. 2004), aff'd, 400 F.3d 100 (7th Cir. 2005).",
            "In re Doe, 300 B.R. 1 (Bankr. S.D.N.Y. 2003), aff'd, 310 B.R. 1 (S.D.N.Y. 2004).",
            "In re Doe, 300 B.R. 1 (Bankr. S.D.N.Y. 2003), aff'd, 400 F.3d 100 (2d Cir. 2005).",
            // Prior history, the right way round.
            "Salinger v. Random House, Inc., 811 F.2d 90 (2d Cir. 1987), rev'g, 650 F. Supp. 413 (S.D.N.Y. 1986).",
            // A state's court of last resort over its intermediate court; the Supreme
            // Court over a state court; the Federal Circuit over the Court of Federal
            // Claims.
            "Doe v. Roe, 100 Cal. App. 4th 1 (2002), aff'd, 30 Cal. 4th 1 (2003).",
            "Doe v. Roe, 100 Cal. App. 4th 1 (2002), cert. denied, 540 U.S. 1000 (2003).",
            "Doe v. United States, 50 Fed. Cl. 1 (2001), aff'd, 300 F.3d 1 (Fed. Cir. 2002).",
            // The same court, on rehearing.
            "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005), vacated, 420 F.3d 1 (9th Cir. 2006).",
            // Phrases that do not imply review say nothing about the court.
            "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005), overruled by Smith v. Jones, 500 F.3d 1 (7th Cir. 2007).",
            "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005), reh'g denied, 420 F.3d 1 (9th Cir. 2005).",
            // Two decisions of one court in the same year, joined by `and` (ALWD 19.8(c)).
            "Doe v. Kamehameha Sch./Bernice Pauahi Bishop Est., 416 F.3d 1025 (9th Cir. 2005), reh'g granted, 441 F.3d 1029 (9th Cir.), and rev'd on reh'g, 470 F.3d 827 (9th Cir. 2006).",
            // The same across a hierarchy, the second phrase holding a comma of its own:
            // a state's highest court twice over its intermediate court.
            "Doe v. Roe, 680 N.W.2d 100 (Mich. Ct. App. 2004), vacated, 695 N.W.2d 200 (Mich.), and aff'd in part, rev'd in part, 703 N.W.2d 300 (Mich. 2005).",
        ] {
            assert!(fired("history-court-mismatch", ok).is_empty(), "{ok}\n{:#?}", lint(ok));
            assert!(fired("history-year-order", ok).is_empty(), "{ok}");
        }
    }

    #[test]
    fn rehearing_and_a_certified_question_come_after_the_decision() {
        let fine = "Doe v. Roe, 100 Ohio St. 3d 1 (2003), cert. denied, 540 U.S. 1000 (2003), reh'g denied, 541 U.S. 900 (2004).";
        assert!(
            fired("history-year-order", fine).is_empty(),
            "{:#?}",
            lint(fine)
        );
        let backwards = "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2007), reh'g denied, 552 U.S. 1 (2006).";
        assert_eq!(fired("history-year-order", backwards).len(), 1);
        let certified =
            "Doe v. Roe, 100 F.3d 1 (2d Cir. 1996), certifying question to 90 N.Y.2d 1 (1997).";
        assert!(fired("history-year-order", certified).is_empty());
        assert!(fired("history-court-mismatch", certified).is_empty());
    }

    #[test]
    fn a_citation_that_does_not_follow_the_phrase_is_not_the_history() {
        for text in [
            "Doe v. Roe, 100 S.W.3d 1 (Tenn. Ct. App. 2004), perm. app. denied (Tenn. 2005); see Smith v. Jones, 200 S.W.3d 1 (Tenn. 2001).",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), appeal docketed, No. 05-1234 (2d Cir. Jan. 3, 2006); Smith v. Jones, 200 F.3d 1 (9th Cir. 2001).",
        ] {
            assert!(fired("history-year-order", text).is_empty(), "{text}");
            assert!(fired("history-court-mismatch", text).is_empty(), "{text}");
        }
        // Directly after the phrase, with or without the comma, it is.
        for text in [
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd 550 U.S. 1 (2003).",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2003).",
        ] {
            assert_eq!(fired("history-year-order", text).len(), 1, "{text}");
        }
    }

    #[test]
    fn two_courts_of_one_state_at_one_level_are_not_judged() {
        let text = "Doe v. Roe, 100 Misc. 2d 1 (N.Y. App. Term 1979), aff'd, 80 A.D.2d 1 (N.Y. App. Div. 1981).";
        assert!(
            fired("history-court-mismatch", text).is_empty(),
            "{:#?}",
            lint(text)
        );
    }

    #[test]
    fn history_under_another_name_is_not_put_to_the_court_test() {
        let text = "Lerman v. Comm'r, 939 F.2d 44 (3d Cir. 1991), rev'd sub nom. Horn v. Comm'r, 968 F.2d 1229 (D.C. Cir. 1992).";
        assert!(
            fired("history-court-mismatch", text).is_empty(),
            "{:#?}",
            lint(text)
        );
        // The years still run one way.
        let backwards = "Lerman v. Comm'r, 939 F.2d 44 (3d Cir. 1991), rev'd sub nom. Horn v. Comm'r, 968 F.2d 1229 (D.C. Cir. 1989).";
        assert_eq!(fired("history-year-order", backwards).len(), 1);
    }

    #[test]
    fn a_court_recite_cannot_place_draws_nothing() {
        // No parenthetical on a reporter that does not imply the court, and an unknown
        // court.
        for text in [
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 500 F.3d 1 (2007).",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 500 F.3d 1 (Zzz. Ct. 2007).",
        ] {
            assert!(fired("history-court-mismatch", text).is_empty(), "{text}");
        }
    }

    #[test]
    fn the_rules_are_american_only() {
        let bad = "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2003).";
        for schema in [Schema::Alwd, Schema::Bluebook] {
            let mut cfg = Config::default();
            cfg.set_schema(schema);
            cfg.options.current_year = Some(2026);
            let out = Linter::new(cfg, Host::in_year(2026))
                .lint_str(bad, None)
                .unwrap()
                .diagnostics;
            assert!(
                out.iter().any(|d| d.rule == "history-year-order"),
                "{schema:?}"
            );
        }
        assert!(!Catalog::get().applies("history-year-order", Schema::Indigo));
        assert!(!Catalog::get().applies("history-court-mismatch", Schema::McGill));
    }
}
