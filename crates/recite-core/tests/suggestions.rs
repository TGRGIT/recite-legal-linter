//! A suggestion has to be a replacement for its own span, and it has to work.
//!
//! `Diagnostic::suggestion` is documented as "a concrete replacement, when one can be
//! derived mechanically", and every consumer reads it that way: splice it over
//! `location.start..location.end` and you have the corrected text. Nothing checked that.
//!
//! Two properties are checked here, over the whole behavioural corpus:
//!
//! 1. **`snippet` is the text the span covers.** Cheap, and it is what lets a consumer
//!    verify a splice before applying it.
//! 2. **Applying a suggestion resolves the finding that offered it.** Splice one
//!    suggestion — on its own, so that two rules competing for the same span cannot mask
//!    each other — re-lint, and that rule must fire strictly less often than it did.
//!
//! Property 2 is what catches a suggestion whose text does not line up with its span.
//! `section-symbol-missing` offered `42 U.S.C. § 1983` for a span covering only ` 1983`,
//! so splicing it produced `42 U.S.C.42 U.S.C. § 1983` — and the rule went on firing,
//! which is exactly the shape this test fails on.

mod common;

use std::collections::BTreeSet;

use common::CORPUS_TOML;

use recite::source::plain;
use recite::Linter;

/// How many times `rule` fires on `text`.
fn count_of(linter: &Linter, text: &str, rule: &str) -> usize {
    linter
        .lint_str(text, None)
        .expect("linting a string cannot fail")
        .diagnostics
        .iter()
        .filter(|d| d.rule == rule)
        .count()
}

#[test]
fn a_snippet_is_exactly_the_text_its_span_covers() {
    let linter = common::linter();
    let mut checked = 0usize;

    for check in common::parse_corpus(CORPUS_TOML).check {
        let doc = plain::parse(&common::expand(&check.text), None);
        for d in linter
            .lint_str(&common::expand(&check.text), None)
            .expect("linting a string cannot fail")
            .diagnostics
        {
            let block = &doc.blocks[d.location.block];
            let covered = &block.text[d.location.start..d.location.end];
            assert_eq!(
                covered, d.snippet,
                "{}: {} reports a snippet that is not the text at {}..{}",
                check.id, d.rule, d.location.start, d.location.end
            );
            checked += 1;
        }
    }

    assert!(checked > 100, "only {checked} diagnostics checked");
}

#[test]
fn applying_a_suggestion_resolves_the_finding_that_offered_it() {
    let linter = common::linter();
    let mut applied = 0usize;
    let mut rules_covered = BTreeSet::new();
    let mut failures = Vec::new();

    for check in common::parse_corpus(CORPUS_TOML).check {
        let doc = plain::parse(&common::expand(&check.text), None);
        // One block, so that splicing into it and re-linting is the same document with
        // one span replaced. The corpus is paragraphs; the handful that are not would
        // need the whole document rebuilt from its blocks to say anything sound.
        if doc.blocks.len() != 1 {
            continue;
        }
        let original = &doc.blocks[0].text;

        for d in linter
            .lint_str(&common::expand(&check.text), None)
            .expect("linting a string cannot fail")
            .diagnostics
        {
            let Some(suggestion) = d.suggestion.as_deref() else {
                continue;
            };
            let before = count_of(&linter, original, &d.rule);
            let mut fixed = String::with_capacity(original.len() + suggestion.len());
            fixed.push_str(&original[..d.location.start]);
            fixed.push_str(suggestion);
            fixed.push_str(&original[d.location.end..]);
            let after = count_of(&linter, &fixed, &d.rule);

            if after >= before {
                failures.push(format!(
                    "  {}: {} fired {before}x, still {after}x after its own suggestion\n    \
                     span {}..{} covers {:?}\n    suggestion {:?}\n    before {:?}\n    after  {:?}",
                    check.id,
                    d.rule,
                    d.location.start,
                    d.location.end,
                    d.snippet,
                    suggestion,
                    original,
                    fixed,
                ));
            }
            rules_covered.insert(d.rule.clone());
            applied += 1;
        }
    }

    assert!(
        failures.is_empty(),
        "{} suggestion(s) did not resolve their own finding:\n{}",
        failures.len(),
        failures.join("\n")
    );
    // Guards against the test quietly becoming vacuous if the corpus or the rules move.
    assert!(
        applied > 50 && rules_covered.len() > 10,
        "only {applied} suggestions across {} rules exercised",
        rules_covered.len()
    );
}

/// The applier against the real linter: a plan, applied, must leave the document better
/// than it found it.
///
/// The unit tests in `src/apply.rs` use hand-built diagnostics, which proves the
/// mechanics and nothing about the rules. This runs the actual linter over the whole
/// corpus, applies everything it offers, and re-lints the result.
#[test]
fn applying_a_whole_plan_never_makes_a_document_worse() {
    use recite::apply;

    let linter = common::linter();
    let mut improved = 0usize;
    let mut regressions = Vec::new();

    for check in common::parse_corpus(CORPUS_TOML).check {
        let doc = plain::parse(&common::expand(&check.text), None);
        if doc.blocks.len() != 1 {
            continue;
        }
        let before_report = linter
            .lint_str(&common::expand(&check.text), None)
            .expect("linting a string cannot fail");
        let plan = apply::plan(&before_report.diagnostics);
        if plan.edits.is_empty() {
            continue;
        }

        let fixed = apply::apply_to_block(&doc.blocks[0].text, 0, &plan.edits);
        let before = before_report.diagnostics.len();
        let after = linter
            .lint_str(&fixed, None)
            .expect("linting a string cannot fail")
            .diagnostics
            .len();

        if after > before {
            regressions.push(format!(
                "  {}: {before} finding(s) became {after}\n    before {:?}\n    after  {:?}\n    \
                 edits  {:?}",
                check.id,
                check.text,
                fixed,
                plan.edits.iter().map(|e| &e.rule).collect::<Vec<_>>()
            ));
        }
        if after < before {
            improved += 1;
        }
    }

    assert!(
        regressions.is_empty(),
        "{} document(s) got worse after applying their own corrections:\n{}",
        regressions.len(),
        regressions.join("\n")
    );
    assert!(improved > 20, "only {improved} documents improved");
}

/// An `at` where the manual wants something else, corrected through the real applier.
///
/// The property tests above ask only that a suggestion resolve its own finding, and both of
/// these once did while leaving text no manual writes. `Roe v. Wade, 410 U.S. 113 at 164`
/// lost its `at` and became `113 164`, which no longer reads as a pinpoint, so the next
/// lint reported the date missing instead. `A Juvenile, 334 N.E.2d 617 at 629` is a short
/// form, and the same deletion made it `617 629`; ALWD 19.16(b) wants the first page gone
/// and the `at` kept. So the corrected text is pinned here, whole, along with the fact that
/// it lints clean.
#[test]
fn a_misplaced_at_is_corrected_to_the_form_the_manual_gives() {
    use recite::apply;

    let linter = common::linter();
    for (text, corrected) in [
        (
            "Roe v. Wade, 410 U.S. 113 at 164 (1973).",
            "Roe v. Wade, 410 U.S. 113, 164 (1973).",
        ),
        (
            "Roe v. Wade, 410 U.S. 113, at 164 (1973).",
            "Roe v. Wade, 410 U.S. 113, 164 (1973).",
        ),
        (
            "Commonwealth v. A Juvenile, 334 N.E.2d 617, 621 (Mass. 1975). Section (b) has been \
             overruled. A Juvenile, 334 N.E.2d 617 at 629.",
            "Commonwealth v. A Juvenile, 334 N.E.2d 617, 621 (Mass. 1975). Section (b) has been \
             overruled. A Juvenile, 334 N.E.2d at 629.",
        ),
        (
            "Commonwealth v. Lopiano, 805 N.E.2d 522, 523 (Mass. App. Ct. 2004). The court went \
             further. Lopiano, 805 N.E.2d 522, 525.",
            "Commonwealth v. Lopiano, 805 N.E.2d 522, 523 (Mass. App. Ct. 2004). The court went \
             further. Lopiano, 805 N.E.2d at 525.",
        ),
        // The `p.` is another rule's to delete, and the two corrections must not collide.
        (
            "Commonwealth v. Lopiano, 805 N.E.2d 522, 523 (Mass. App. Ct. 2004). The court went \
             further. Lopiano, 805 N.E.2d 522 at p. 525.",
            "Commonwealth v. Lopiano, 805 N.E.2d 522, 523 (Mass. App. Ct. 2004). The court went \
             further. Lopiano, 805 N.E.2d at 525.",
        ),
        // Nor the asterisk a print reporter's page does not take.
        (
            "Roe v. Wade, 410 U.S. 113, 152 (1973). Roe, 410 U.S. 113 at *164.",
            "Roe v. Wade, 410 U.S. 113, 152 (1973). Roe, 410 U.S. at 164.",
        ),
    ] {
        let doc = plain::parse(text, None);
        assert_eq!(doc.blocks.len(), 1, "{text}");
        let report = linter
            .lint_str(text, None)
            .expect("linting a string cannot fail");
        let plan = apply::plan(&report.diagnostics);
        assert!(
            plan.choices.is_empty() && plan.skipped.is_empty(),
            "{text}\n  {plan:?}"
        );
        let fixed = apply::apply_to_block(&doc.blocks[0].text, 0, &plan.edits);
        assert_eq!(fixed, corrected);
        let left: Vec<String> = linter
            .lint_str(&fixed, None)
            .expect("linting a string cannot fail")
            .diagnostics
            .into_iter()
            .map(|d| d.rule)
            .collect();
        assert!(left.is_empty(), "{fixed}\n  still reports {left:?}");
    }
}

/// A first page `shortform-initial-page` must leave where it is, each found in a run over
/// several thousand opinions: the decision number of a public domain citation whose volume
/// is a year, the first page in front of a paragraph pinpoint, which alone says which case
/// the paragraph is in, and a "name" that is the pinpoint of the reporter before it. A
/// short form opening a parenthetical is still reported, parenthesis and all.
#[test]
fn a_first_page_that_belongs_is_not_reported_as_kept() {
    let linter = common::linter();
    for text in [
        "Good cause is required. Hill, 2013 Ark. App. 760, at 3.",
        "Bethke v. Auto-Owners Ins. Co., 2013 WI 16, \u{b6}22, 345 Wis. 2d 533, 825 N.W.2d 482. \
         The policy is ambiguous. Bethke, 345 Wis. 2d 533, \u{b6}22.",
        "It cannot be assumed. 516 n.9, 20 L. Ed. 2d 776 at 781.",
        "The court said so. (6 Cir., 49 F.2d 543, at 547.)",
    ] {
        assert_eq!(
            count_of(&linter, text, "shortform-initial-page"),
            0,
            "{text}"
        );
    }
    let text = "The area had been plagued by burglaries. (McGowan, 69 Ill. 2d 73 at 75.)";
    assert_eq!(
        count_of(&linter, text, "shortform-initial-page"),
        1,
        "{text}"
    );
}

/// What one rule offers as the replacement on `text`: `Some(None)` when it fires with no
/// suggestion, `None` when it does not fire.
fn offered(linter: &Linter, text: &str, rule: &str) -> Option<Option<String>> {
    linter
        .lint_str(text, None)
        .expect("linting a string cannot fail")
        .diagnostics
        .into_iter()
        .find(|d| d.rule == rule)
        .map(|d| d.suggestion)
}

/// 19.4(a): the series a decision belongs in is the one whose years hold it. A first
/// series a later one replaced has ended; offered as open-ended, it was the "right"
/// series for every citation to its successors. And where no series of that reporter
/// holds the year — Illinois stopped publishing official reports in 2011 — there is
/// nothing to offer.
#[test]
fn reporter_series_year_offers_the_series_that_holds_the_year() {
    let linter = common::linter();
    for (text, want) in [
        ("Doe v. Roe, 100 Ohio St. 2d 1 (1990).", Some("Ohio St. 3d")),
        ("Doe v. Roe, 100 Ohio St. 3d 1 (1970).", Some("Ohio St. 2d")),
        ("Doe v. Roe, 100 Wash. 2d 1 (2025).", Some("Wash. 3d")),
        ("Doe v. Roe, 1 Wash. 3d 1 (1990).", Some("Wash. 2d")),
        (
            "Doe v. Roe, 50 Ill. App. 3d 123 (1965).",
            Some("Ill. App. 2d"),
        ),
        ("Doe v. Roe, 50 Ill. App. 3d 123 (2015).", None),
        ("Doe v. Roe, 50 Ill. 2d 123 (2015).", None),
        (
            "Doe v. Roe, 4 Am. Samoa 2d 123 (2005).",
            Some("Am. Samoa 3d"),
        ),
        (
            "Doe v. Roe, 4 Am. Samoa 3d 123 (1990).",
            Some("Am. Samoa 2d"),
        ),
    ] {
        assert_eq!(
            offered(&linter, text, "reporter-series-year"),
            Some(want.map(String::from)),
            "{text}"
        );
    }
}
