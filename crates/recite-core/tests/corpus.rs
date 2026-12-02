//! The behavioural contract: `tests/data/corpus.toml` states, for each input, the exact
//! set of rules that must fire. Half the corpus is correct ALWD citations that must stay
//! silent, so a rule that grows a false positive fails the build.

mod common;

use std::collections::BTreeSet;

use common::CORPUS_TOML;

use recite::catalog::{Catalog, Schema};
use recite::Config;

#[test]
fn corpus_ids_are_unique_and_rules_exist() {
    let c = common::parse_corpus(CORPUS_TOML);
    let mut seen = BTreeSet::new();
    for check in &c.check {
        assert!(
            seen.insert(check.id.clone()),
            "duplicate check id {}",
            check.id
        );
        for rule in &check.expect {
            assert!(
                Catalog::get().rule(rule).is_some(),
                "check {} expects unknown rule {rule}",
                check.id
            );
        }
    }
    assert!(c.check.len() >= 100, "corpus shrank to {}", c.check.len());
}

#[test]
fn corpus_matches_exactly() {
    let alwd = common::linter();
    let bb = Config::parse_str("[general]\nschema = \"bluebook\"\n", None).unwrap();
    let bluebook = common::linter_for(bb);
    let mut failures = Vec::new();
    for check in common::parse_corpus(CORPUS_TOML).check {
        let expected: BTreeSet<String> = check.expect.iter().cloned().collect();
        let linter = if check.schema.as_deref() == Some("bluebook") {
            &bluebook
        } else {
            &alwd
        };
        let actual = common::fired(linter, &check.text);
        if actual != expected {
            let missing: Vec<_> = expected.difference(&actual).cloned().collect();
            let extra: Vec<_> = actual.difference(&expected).cloned().collect();
            failures.push(format!(
                "  {}\n    text:    {}\n    missing: {:?}\n    extra:   {:?}",
                check.id, check.text, missing, extra
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} corpus checks failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Every correct-citation entry must stay silent under the Bluebook schema too. The
/// schemas differ in what they require, not in what counts as a citation.
#[test]
fn clean_corpus_is_clean_under_bluebook() {
    let cfg = Config::parse_str("[general]\nschema = \"bluebook\"\n", None).unwrap();
    let linter = common::linter_for(cfg);
    for check in common::parse_corpus(CORPUS_TOML).check {
        if !check.expect.is_empty() || check.schema.as_deref() == Some("alwd") {
            continue;
        }
        let actual = common::fired(&linter, &check.text);
        assert!(
            actual.is_empty(),
            "{} produced {actual:?} under the bluebook schema",
            check.id
        );
    }
}

/// Linting is a pure function of the input.
#[test]
fn corpus_results_are_deterministic() {
    let linter = common::linter();
    for check in common::parse_corpus(CORPUS_TOML).check {
        let a = linter
            .lint_str(&common::expand(&check.text), None)
            .unwrap()
            .diagnostics;
        let b = linter
            .lint_str(&common::expand(&check.text), None)
            .unwrap()
            .diagnostics;
        assert_eq!(a, b, "{} is not deterministic", check.id);
    }
}

/// Every diagnostic must point at a real, non-empty slice of the input and carry a rule
/// reference. Aggressively checked because a rule with a bad span is worse than no rule.
#[test]
fn every_diagnostic_is_well_formed() {
    let linter = common::linter();
    for check in common::parse_corpus(CORPUS_TOML).check {
        let report = linter.lint_str(&common::expand(&check.text), None).unwrap();
        for d in &report.diagnostics {
            assert!(
                Catalog::get().rule(&d.rule).is_some(),
                "{}: unknown rule {}",
                check.id,
                d.rule
            );
            assert!(
                !d.message.is_empty(),
                "{}: {} has no message",
                check.id,
                d.rule
            );
            assert!(
                d.schema_rule.starts_with("ALWD"),
                "{}: {} has no manual reference ({:?})",
                check.id,
                d.rule,
                d.schema_rule
            );
            assert!(
                d.location.start <= d.location.end,
                "{}: {} has an inverted span",
                check.id,
                d.rule
            );
            assert!(
                !d.snippet.is_empty() || d.location.start == d.location.end,
                "{}: {} points at nothing",
                check.id,
                d.rule
            );
        }
    }
}

/// Every rule in the catalog must be exercised by at least one corpus entry, under at
/// least one schema — a rule the ALWD profile turns off still has to be reachable.
#[test]
fn every_rule_is_covered_by_the_corpus() {
    let alwd = common::linter();
    let bb = Config::parse_str("[general]\nschema = \"bluebook\"\n", None).unwrap();
    let bluebook = common::linter_for(bb);
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for check in common::parse_corpus(CORPUS_TOML).check {
        covered.extend(common::fired(&alwd, &check.text));
        covered.extend(common::fired(&bluebook, &check.text));
    }
    // Typeface rules need character formatting, which the plain-text corpus cannot carry;
    // they are covered by tests/typography.rs instead.
    let formatting_only: BTreeSet<String> = [
        "case-name-not-italic",
        "case-name-comma-italic",
        "id-not-italic",
        "supra-not-italic",
        "signal-not-italic",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    // Only the rules the American manuals state: this corpus is written to the ALWD
    // Guide. The whole catalog is covered by
    // `schemas::every_rule_is_exercised_under_a_manual_that_states_it`, which runs every
    // corpus under every schema; this narrower check keeps the American rules honest
    // against the American corpus specifically.
    //
    // Rules whose verdict comes from outside the text: the CourtListener rules need a
    // database, and the hierarchy rule needs a forum this corpus does not name. Both are
    // covered against the real thing in tests/cli.rs.
    let external = |id: &str| Catalog::get().rule(id).is_some_and(|r| r.is_external());
    let uncovered: Vec<&str> = Catalog::get()
        .ids_for(Schema::Alwd)
        .chain(Catalog::get().ids_for(Schema::Bluebook))
        .filter(|id| !covered.contains(*id) && !formatting_only.contains(*id) && !external(id))
        .collect();
    assert!(
        uncovered.is_empty(),
        "rules with no corpus coverage: {uncovered:?}"
    );
}

/// Every rule's own documentation must be true: its counter-example must trigger it, and
/// its positive example must not. `--explain` shows these to the user as the definition of
/// the rule, so a catalog example that does not behave as written is a documentation bug
/// and usually a detection gap as well.
#[test]
fn catalog_examples_behave_as_documented() {
    let alwd = common::linter();
    let bb = Config::parse_str("[general]\nschema = \"bluebook\"\n", None).unwrap();
    let bluebook = common::linter_for(bb);

    // Examples that cannot be judged in isolation: they describe document-level context
    // (a preceding string citation, an antecedent many paragraphs back) or a typeface,
    // which plain text carries no information about.
    // Only examples that are prose placeholders (`[full cite] ... 8 paragraphs ...`),
    // describe typeface, or need an antecedent the example itself cannot carry.
    let context_dependent: BTreeSet<&str> = [
        "id-stale",
        "supra-for-case",
        "pincite-missing-at",
        "case-name-not-italic",
        "id-not-italic",
        "supra-not-italic",
        "signal-not-italic",
        "case-name-comma-italic",
        "quotation-block-required",
    ]
    .into_iter()
    .collect();

    let mcgill_cfg = Config::parse_str("[general]\nschema = \"mcgill\"\n", None).unwrap();
    let mcgill = common::linter_for(mcgill_cfg);
    let mut failures = Vec::new();
    for rule in Catalog::get().iter() {
        // An external rule's examples describe what a database would say about them,
        // which no offline linter can check.
        if context_dependent.contains(rule.id.as_str()) || rule.is_external() {
            continue;
        }
        // A rule is judged under a manual that states it: the Canadian rules under
        // McGill, and one an American schema's profile turns off under the other.
        let linter = if !rule.applies(Schema::Alwd) {
            &mcgill
        } else if alwd.config().is_enabled(&rule.id) {
            &alwd
        } else {
            &bluebook
        };
        for bad in &rule.bad {
            // Strip the bracketed annotations some examples carry, and read the
            // `A. ... B.` shorthand for "A, then later, B" as two paragraphs.
            let text = bad
                .split("  [")
                .next()
                .unwrap_or(bad)
                .replace(" ... ", "\n\n");
            let fired = common::fired(linter, &text);
            if !fired.contains(&rule.id) {
                failures.push(format!(
                    "  {}: counter-example does not trigger it\n    {text}\n    fired: {fired:?}",
                    rule.id
                ));
            }
        }
        for good in &rule.good {
            let text = good
                .split("  [")
                .next()
                .unwrap_or(good)
                .replace(" ... ", "\n\n");
            let fired = common::fired(linter, &text);
            if fired.contains(&rule.id) {
                failures.push(format!(
                    "  {}: positive example triggers it\n    {text}",
                    rule.id
                ));
            }
            // A positive example is what `--explain` offers as the form to copy, so it
            // must not break a DIFFERENT rule either. Two kinds of finding are expected
            // on an example and excused: the examples are fragments rather than
            // sentences, and short-form examples carry no antecedent. A Supreme Court
            // case cited to S. Ct. is not excused: ALWD 19.4(b)(3) prefers U.S., so it is
            // not a form to copy.
            let excused = |id: &str| {
                matches!(
                    id,
                    "citation-sentence-period"
                        | "shortform-unknown-antecedent"
                        | "id-no-antecedent"
                )
            };
            let collateral: Vec<&String> = fired
                .iter()
                .filter(|id| *id != &rule.id && !excused(id))
                .collect();
            if !collateral.is_empty() {
                failures.push(format!(
                    "  {}: positive example breaks another rule {collateral:?}\n    {text}",
                    rule.id
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} catalog examples do not behave as documented:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
