//! An original example for each rule of the ALWD Guide recite answers to, run against it.
//!
//! `tests/data/rule_examples.toml` holds, for each rule an ALWD citation can turn on, one
//! citation or more written for recite — from public sources: decisions on CourtListener,
//! the United States Code and the Code of Federal Regulations, the Free Law Project's
//! reporter and court tables, and the Indigo Book — with the verdict that rule gives it:
//! `correct` where it is the form to follow, `incorrect` where it breaks the rule. None is
//! taken from a manual's own examples.
//!
//! Both directions are pinned. A citation that starts producing a finding fails, and so
//! does one that stops — a gap that closes silently is a gap nobody updates the note for.

mod common;

use std::collections::BTreeSet;

use serde::Deserialize;

#[derive(Deserialize)]
struct Examples {
    #[serde(default)]
    example: Vec<Example>,
}

#[derive(Deserialize)]
struct Example {
    chapter: String,
    rule: String,
    text: String,
    /// `"correct"` where the rule makes this the form to follow, `"incorrect"` where the
    /// citation breaks it.
    verdict: String,
    expect: Vec<String>,
    /// What the example shows, in recite's words. Read by people, not by these tests.
    #[expect(dead_code, reason = "read by people, not by these tests")]
    illustrates: String,
    /// Where the citation's facts come from: a CourtListener cluster, a code section, a
    /// reporter-table key, or `constructed` for an invented source of a real form.
    source: String,
    /// Present only where recite and the rule disagree; says why the disagreement stands.
    #[serde(default)]
    gap: Option<String>,
}

fn examples() -> Examples {
    toml::from_str(include_str!("data/rule_examples.toml")).expect("rule_examples.toml")
}

#[test]
fn every_example_behaves_as_recorded() {
    let linter = common::linter();
    let mut failures = Vec::new();
    for ex in examples().example {
        let want: BTreeSet<String> = ex.expect.iter().cloned().collect();
        let got = common::fired(&linter, &ex.text);
        if got == want {
            continue;
        }
        let missing: Vec<_> = want.difference(&got).collect();
        let extra: Vec<_> = got.difference(&want).collect();
        failures.push(format!(
            "  [{} {}] {}\n    no longer fires: {missing:?}\n    now also fires:  {extra:?}",
            ex.chapter, ex.rule, ex.text
        ));
    }
    assert!(
        failures.is_empty(),
        "{} of the rule examples changed behaviour:\n{}\n\nIf the change is an \
         improvement, update tests/data/rule_examples.toml — and delete the `gap` note \
         for any example that now behaves.",
        failures.len(),
        failures.join("\n")
    );
}

/// Every disagreement with a rule must carry a reason, and every example a source. An
/// unexplained disagreement is a bug somebody meant to come back to; an unsourced
/// citation is one nobody can check.
#[test]
fn every_example_is_accounted_for() {
    let mut faults = Vec::new();
    for ex in examples().example {
        let disagrees = match ex.verdict.as_str() {
            "correct" => !ex.expect.is_empty(),
            "incorrect" => ex.expect.is_empty(),
            other => panic!("unknown verdict {other:?} on {:?}", ex.text),
        };
        match (disagrees, ex.gap.is_some()) {
            (true, false) => faults.push(format!("  needs a `gap` note: {}", ex.text)),
            (false, true) => faults.push(format!("  has a stale `gap` note: {}", ex.text)),
            _ => {}
        }
        if ex.source.trim().is_empty() {
            faults.push(format!("  has no `source`: {}", ex.text));
        }
        if ex.rule.trim().is_empty() || ex.chapter.trim().is_empty() {
            faults.push(format!("  names no rule or chapter: {}", ex.text));
        }
    }
    assert!(
        faults.is_empty(),
        "{} examples are out of step with their notes:\n{}",
        faults.len(),
        faults.join("\n")
    );
}

/// The headline numbers, so that a regression in aggregate is visible even when the
/// per-example diff is noisy. Tighten these as the gaps close; never loosen them.
#[test]
fn agreement_with_the_rules_does_not_regress() {
    let linter = common::linter();
    let all = examples().example;
    let correct: Vec<_> = all.iter().filter(|e| e.verdict == "correct").collect();
    let quiet = correct
        .iter()
        .filter(|e| common::fired(&linter, &e.text).is_empty())
        .count();
    let incorrect: Vec<_> = all.iter().filter(|e| e.verdict == "incorrect").collect();
    let caught = incorrect
        .iter()
        .filter(|e| !common::fired(&linter, &e.text).is_empty())
        .count();

    assert!(
        quiet >= QUIET_FLOOR,
        "recite is silent on {quiet} of the {} correct examples; the floor is {QUIET_FLOOR}",
        correct.len()
    );
    assert!(
        caught >= CAUGHT_FLOOR,
        "recite catches {caught} of the {} incorrect examples; the floor is {CAUGHT_FLOOR}",
        incorrect.len()
    );
}

/// How many correct examples recite must stay silent on.
const QUIET_FLOOR: usize = 715;
/// How many incorrect examples recite must catch.
const CAUGHT_FLOOR: usize = 83;
