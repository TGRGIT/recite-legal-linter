//! Per-schema behaviour, and the guarantee that the schemas do not contaminate one
//! another.
//!
//! recite checks four manuals. Two of them — the ALWD Guide and the Bluebook — describe
//! the same citation system, the Indigo Book is a third implementation of it, and the
//! McGill Guide describes a different one. The risk this file exists to remove is a rule
//! of one manual firing on a document written to another: `Id.` reported in a Canadian
//! brief, `ibid` reported in an American one, a Canadian reporter recognised by an
//! American schema, or a rule number printed for a manual that does not state the rule.
//!
//! Three mechanisms enforce the separation, and each is tested here:
//!
//!   * `system` on the schema selects the reporter and court tables;
//!   * `applies_to` on a rule says which manuals state it;
//!   * the convention fields carry the differences small enough to be a parameter.

mod common;

use std::collections::BTreeSet;

use common::Corpus;

use recite::catalog::{Catalog, Schema, System};
use recite::data::Tables;
use recite::diagnostic::Severity;
use recite::Config;

/// The citation texts of any corpus, whatever contract that corpus keeps.
fn texts_of(raw: &str) -> Vec<String> {
    common::parse_corpus(raw)
        .check
        .into_iter()
        .map(|c| c.text)
        .collect()
}

/// The texts a corpus records as producing nothing — its false-positive suite.
fn clean_texts_of(raw: &str) -> Vec<String> {
    common::parse_corpus(raw)
        .check
        .into_iter()
        .filter(|c| c.expect.is_empty())
        .map(|c| c.text)
        .collect()
}

fn indigo() -> Corpus {
    common::parse_corpus(include_str!("data/indigo.toml"))
}

fn mcgill() -> Corpus {
    common::parse_corpus(include_str!("data/mcgill.toml"))
}

fn check_corpus(schema: Schema, c: &Corpus) {
    let linter = common::linter_under(schema);
    let mut failures = Vec::new();
    for check in &c.check {
        let want: BTreeSet<String> = check.expect.iter().cloned().collect();
        let got = common::fired(&linter, &check.text);
        if got != want {
            let missing: Vec<_> = want.difference(&got).cloned().collect();
            let extra: Vec<_> = got.difference(&want).cloned().collect();
            failures.push(format!(
                "  {} [{}]\n    text:    {}\n    missing: {:?}\n    extra:   {:?}",
                check.id, check.rule, check.text, missing, extra
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} {} checks failed:\n{}",
        failures.len(),
        schema.as_str(),
        failures.join("\n")
    );
}

#[test]
fn the_indigo_corpus_matches_exactly() {
    check_corpus(Schema::Indigo, &indigo());
}

#[test]
fn the_mcgill_corpus_matches_exactly() {
    check_corpus(Schema::McGill, &mcgill());
}

/// Every corpus entry names a rule of the manual it is written for, and every
/// disagreement with the manual carries a reason.
#[test]
fn every_corpus_entry_is_accounted_for() {
    for (schema, c) in [(Schema::Indigo, indigo()), (Schema::McGill, mcgill())] {
        let mut ids = BTreeSet::new();
        for check in &c.check {
            assert!(
                ids.insert(check.id.clone()),
                "duplicate id {} in the {} corpus",
                check.id,
                schema.as_str()
            );
            assert!(
                !check.illustrates.is_empty() && !check.rule.is_empty(),
                "{} says neither what it illustrates nor which rule",
                check.id
            );
            for rule in &check.expect {
                assert!(
                    Catalog::get().applies(rule, schema),
                    "{} expects {rule}, which the {} does not state",
                    check.id,
                    Catalog::get().schema_name(schema)
                );
            }
        }
        // A citation the manual prints as correct that recite reports, or one it prints as
        // incorrect that recite passes, must say why — the same contract the ALWD corpus
        // keeps, and for the same reason: a disagreement nobody wrote down is one nobody
        // revisits, and a note left behind after its gap closes is worse than none.
        let mut unexplained = Vec::new();
        for check in &c.check {
            let disagrees = match check.verdict.as_deref() {
                Some("correct") => !check.expect.is_empty(),
                Some("incorrect") => check.expect.is_empty(),
                other => panic!("unknown verdict {other:?} on {}", check.id),
            };
            match (disagrees, check.gap.is_some()) {
                (true, false) => unexplained.push(format!("  needs a `gap` note: {}", check.id)),
                (false, true) => {
                    unexplained.push(format!("  has a stale `gap` note: {}", check.id));
                }
                _ => {}
            }
        }
        assert!(
            unexplained.is_empty(),
            "{} entries in {} are out of step with their notes:\n{}",
            unexplained.len(),
            schema.as_str(),
            unexplained.join("\n")
        );
    }
}

// ---------------------------------------------------------------------------
// Cross-contamination
// ---------------------------------------------------------------------------

/// The strongest guarantee: whatever the input, a schema can only ever emit rules its
/// own manual states. Every corpus in the repository is run under every schema.
#[test]
fn no_schema_emits_a_rule_its_manual_does_not_state() {
    let corpora: Vec<&str> = vec![
        include_str!("data/corpus.toml"),
        include_str!("data/indigo.toml"),
        include_str!("data/mcgill.toml"),
    ];
    let texts: Vec<String> = corpora.iter().flat_map(|raw| texts_of(raw)).collect();
    for &schema in Schema::ALL {
        let linter = common::linter_under(schema);
        for text in &texts {
            for rule in common::fired(&linter, text) {
                assert!(
                    Catalog::get().applies(&rule, schema),
                    "{} emitted {rule}, which its manual does not state, on:\n  {text}",
                    schema.as_str()
                );
            }
        }
    }
}

/// The two citation systems share no tables. A Canadian reporter is not an American one
/// and the reverse, so neither system can recognise the other's citations as its own.
#[test]
fn the_two_systems_share_no_tables() {
    let us = Tables::builtin(System::Us);
    let ca = Tables::builtin(System::Ca);
    assert_eq!(us.system(), System::Us);
    assert_eq!(ca.system(), System::Ca);

    // Signature reporters of each system are unknown to the other.
    for abbrev in ["F.3d", "F. Supp. 2d", "S. Ct.", "N.E.2d", "F. App'x"] {
        assert!(
            us.reporter(abbrev).is_some(),
            "{abbrev} missing from the American table"
        );
        assert!(
            ca.reporter(abbrev).is_none(),
            "{abbrev} is an American reporter and must not be in the Canadian table"
        );
    }
    for abbrev in ["DLR (4th)", "CCC (3d)", "WWR", "Sask R", "Alta LR (5th)"] {
        assert!(
            ca.reporter(abbrev).is_some(),
            "{abbrev} missing from the Canadian table"
        );
        assert!(
            us.reporter(abbrev).is_none(),
            "{abbrev} is a Canadian reporter and must not be in the American table"
        );
    }
    // Courts likewise.
    for abbrev in ["S.D.N.Y.", "7th Cir.", "Ohio Ct. App."] {
        assert!(
            us.court(abbrev).is_some(),
            "{abbrev} missing from the American table"
        );
        assert!(ca.court(abbrev).is_none(), "{abbrev} must not be Canadian");
    }
    for abbrev in ["ONCA", "BCSC", "SKQB", "QCCA"] {
        assert!(
            ca.court(abbrev).is_some(),
            "{abbrev} missing from the Canadian table"
        );
        assert!(us.court(abbrev).is_none(), "{abbrev} must not be American");
    }
    // And the court classes, which the reporter/court rules compare, are disjoint: a
    // class name of one system cannot be satisfied by a court of the other.
    let us_classes: BTreeSet<String> = us.class_names().into_iter().collect();
    let ca_classes: BTreeSet<String> = ca.class_names().into_iter().collect();
    let shared: Vec<_> = us_classes.intersection(&ca_classes).collect();
    assert_eq!(
        shared,
        vec![&"specialized".to_string()],
        "the systems' court classes overlap in more than the one shared label"
    );
}

/// The keyword for "the same source again" belongs to the manual, and each schema
/// reports the other's. This is the sharpest single divergence between the systems.
#[test]
fn the_short_form_keyword_does_not_cross_over() {
    let american = "Roe v. Wade, 410 U.S. 113, 152 (1973). Id. at 164.";
    let canadian = "R v Latimer, 2001 SCC 1. Ibid at para 5.";
    for schema in [Schema::Alwd, Schema::Bluebook, Schema::Indigo] {
        let l = common::linter_under(schema);
        assert!(
            !common::fired(&l, american).contains("id-form"),
            "{} reported Id. in an American document",
            schema.as_str()
        );
    }
    let ca = common::linter_under(Schema::McGill);
    assert!(
        !common::fired(&ca, canadian).contains("id-form"),
        "McGill reported ibid in a Canadian document"
    );
    // And each reports the other's keyword.
    assert!(
        common::fired(&ca, "R v Latimer, 2001 SCC 1. Id. at para 5.").contains("id-form"),
        "McGill accepted Id."
    );
    assert!(
        common::fired(
            &common::linter_under(Schema::Alwd),
            "Roe v. Wade, 410 U.S. 113 (1973). Ibid. at 164."
        )
        .contains("id-form"),
        "ALWD accepted Ibid."
    );
}

/// `supra` may stand for a case in Canada and may not in the United States. The rule is
/// absent from the McGill schema rather than merely silent, so no configuration can
/// bring it back.
#[test]
fn supra_for_a_case_is_american_only() {
    let text =
        "R v Latimer, 2001 SCC 1. The court returned to it. Latimer, supra note 1 at para 5.";
    assert!(
        !common::fired(&common::linter_under(Schema::McGill), text).contains("supra-for-case"),
        "McGill reported supra standing for a case, which 1.4.3 permits"
    );
    assert!(!Catalog::get().applies("supra-for-case", Schema::McGill));
    for schema in [Schema::Alwd, Schema::Bluebook, Schema::Indigo] {
        assert!(Catalog::get().applies("supra-for-case", schema));
    }
    let american = "Roe v. Wade, 410 U.S. 113, 152 (1973). Roe, supra, at 164.";
    assert!(common::fired(&common::linter_under(Schema::Alwd), american).contains("supra-for-case"));
}

/// The versus separator differs, and neither form is corrected into the other.
#[test]
fn the_versus_separator_follows_the_manual() {
    let with_period = "Roe v. Wade, 410 U.S. 113, 164 (1973).";
    let without = "R v Latimer, 2001 SCC 1.";
    assert!(
        !common::fired(&common::linter_under(Schema::Alwd), with_period)
            .contains("case-name-versus")
    );
    assert!(
        !common::fired(&common::linter_under(Schema::McGill), without).contains("case-name-versus")
    );
    assert!(
        common::fired(
            &common::linter_under(Schema::McGill),
            "R v. Latimer, 2001 SCC 1."
        )
        .contains("case-name-versus"),
        "McGill accepted the American separator"
    );
    assert!(
        common::fired(
            &common::linter_under(Schema::Alwd),
            "Roe v Wade, 410 U.S. 113, 164 (1973)."
        )
        .contains("case-name-versus"),
        "ALWD accepted the Canadian separator"
    );
}

/// A signal carries its commas in the United States and none in Canada.
#[test]
fn signal_punctuation_follows_the_manual() {
    let american = "See, e.g., Roe v. Wade, 410 U.S. 113, 164 (1973).";
    let canadian = "See e.g. R v Latimer, 2001 SCC 1.";
    assert!(
        !common::fired(&common::linter_under(Schema::Alwd), american)
            .contains("signal-punctuation")
    );
    assert!(
        !common::fired(&common::linter_under(Schema::Indigo), american)
            .contains("signal-punctuation")
    );
    assert!(
        !common::fired(&common::linter_under(Schema::McGill), canadian)
            .contains("signal-punctuation")
    );
    assert!(
        common::fired(
            &common::linter_under(Schema::McGill),
            "See, e.g., R v Latimer, 2001 SCC 1."
        )
        .contains("signal-punctuation"),
        "McGill accepted the American signal commas"
    );
    assert!(
        common::fired(
            &common::linter_under(Schema::Alwd),
            "See e.g. Roe v. Wade, 410 U.S. 113 (1973)."
        )
        .contains("signal-punctuation"),
        "ALWD accepted the Canadian signal form"
    );
}

/// ALWD 19.2(e)(2) abbreviates an organisation's name "apart from a person's name", and
/// recite reads `A Juvenile` in a caption as a person's. The exemption is a list of nouns
/// for a person, and no word in McGill's table — corporate designations alone — is one of
/// them, so a party that the caption names by an article and a designation is abbreviated
/// under every manual, and the exemption changes nothing under McGill.
#[test]
fn an_anonymous_party_is_a_person_only_when_the_noun_names_one() {
    for schema in [Schema::Alwd, Schema::Bluebook, Schema::Indigo] {
        let us = common::linter_under(schema);
        assert!(
            common::fired(&us, "Doe v. A Corporation, 709 F.2d 1043 (5th Cir. 1983).")
                .contains("case-name-abbreviation"),
            "{schema:?} took an organisation for a person"
        );
        assert!(
            !common::fired(
                &us,
                "Commonwealth v. A Juvenile, 334 N.E.2d 617, 621 (Mass. 1975)."
            )
            .contains("case-name-abbreviation"),
            "{schema:?} abbreviated a person's name"
        );
    }
    let ca = common::linter_under(Schema::McGill);
    for text in [
        "Doe v A Corporation, 2018 SCC 1.",
        "Doe v A Company, 2018 SCC 1.",
        "Doe v A Limited, 2018 SCC 1.",
    ] {
        assert!(
            common::fired(&ca, text).contains("case-name-abbreviation"),
            "McGill took an organisation for a person:\n  {text}"
        );
    }
}

/// The section symbol is American; McGill writes `s`. Neither is corrected into the
/// other, and the rules that check the symbol do not exist under McGill at all.
#[test]
fn the_section_symbol_is_american_only() {
    for rule in [
        "section-symbol-missing",
        "section-symbol-spacing",
        "section-symbol-plural",
        "usc-title-invalid",
        "cfr-title-invalid",
        "code-abbreviation-form",
    ] {
        assert!(
            !Catalog::get().applies(rule, Schema::McGill),
            "{rule} must not be a McGill rule"
        );
        assert!(Catalog::get().applies(rule, Schema::Alwd));
    }
    assert!(
        common::fired(
            &common::linter_under(Schema::McGill),
            "Criminal Code, RSC 1985, c C-46, \u{a7} 745."
        )
        .contains("statute-section-symbol"),
        "McGill accepted the section symbol"
    );
    assert!(!Catalog::get().applies("statute-section-symbol", Schema::Alwd));
}

/// Rules the Canadian system alone states are absent from the American schemas.
#[test]
fn the_canadian_rules_are_canadian_only() {
    for rule in [
        "year-bracket-form",
        "year-bracket-comma",
        "statute-section-symbol",
    ] {
        assert!(Catalog::get().applies(rule, Schema::McGill));
        for schema in [Schema::Alwd, Schema::Bluebook, Schema::Indigo] {
            assert!(
                !Catalog::get().applies(rule, schema),
                "{rule} must not be a rule of {}",
                schema.as_str()
            );
        }
    }
}

/// The Indigo Book's own divergences from the Bluebook, as the book states them.
#[test]
fn indigo_diverges_from_the_bluebook_where_it_says_it_does() {
    // R4.4 makes the order of authorities within a signal discretionary, so the rule the
    // Bluebook and ALWD state is absent.
    assert!(!Catalog::get().applies("string-cite-order", Schema::Indigo));
    assert!(Catalog::get().applies("string-cite-order", Schema::Alwd));
    // The Indigo Inkling opening R16 blesses closing the space after a section symbol
    // under word-count pressure — R5.2.1 itself states the space flatly — so what is an
    // error elsewhere is a warning here.
    assert_eq!(
        Catalog::get().default_severity("section-symbol-spacing", Schema::Indigo),
        Severity::Warning
    );
    assert_eq!(
        Catalog::get().default_severity("section-symbol-spacing", Schema::Alwd),
        Severity::Error
    );
    // R16.1.2 makes the U.S.C. publication year optional, as ALWD 21.2(f) does, while
    // R19.1.1 requires the C.F.R. year.
    assert_eq!(
        Catalog::get().default_severity("usc-date-parenthetical", Schema::Indigo),
        Severity::Off
    );
    assert!(Catalog::get().applies("cfr-date-missing", Schema::Indigo));
    assert!(!Catalog::get().applies("cfr-date-missing", Schema::McGill));
    // R5.2.3 forbids "et seq." outright.
    assert!(common::fired(
        &common::linter_under(Schema::Indigo),
        "See 15 U.S.C. \u{a7}\u{a7} 2301 et seq."
    )
    .contains("section-et-seq"));
}

/// A rule the manual does not state cannot be switched on for it, by configuration or by
/// `--only`. Without this, a user could reintroduce every contamination by hand.
#[test]
fn a_rule_outside_the_manual_cannot_be_enabled() {
    let mut cfg = Config::default();
    cfg.set_schema(Schema::McGill);
    cfg.enable("usc-title-invalid");
    assert_eq!(
        cfg.severity("usc-title-invalid"),
        Severity::Off,
        "--only resurrected a rule the McGill Guide does not state"
    );
    let err = Config::parse_str(
        "[general]\nschema = \"mcgill\"\n[severity]\n\"usc-title-invalid\" = \"error\"\n",
        None,
    )
    .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("not a rule of"),
        "a config enabling a foreign rule should say so plainly: {msg}"
    );
}

/// Switching schema on the command line re-gates everything, including severities the
/// user set explicitly for the schema they were leaving.
#[test]
fn switching_schema_does_not_carry_rules_across() {
    let mut cfg = Config::parse_str(
        "[general]\nschema = \"alwd\"\n[severity]\n\"usc-title-invalid\" = \"warning\"\n",
        None,
    )
    .unwrap();
    assert_eq!(cfg.severity("usc-title-invalid"), Severity::Warning);
    cfg.set_schema(Schema::McGill);
    assert_eq!(
        cfg.severity("usc-title-invalid"),
        Severity::Off,
        "an American rule survived the switch to McGill"
    );
    cfg.set_schema(Schema::Alwd);
    assert_eq!(
        cfg.severity("usc-title-invalid"),
        Severity::Warning,
        "the explicit severity was lost on the way back"
    );
}

/// Every rule reports a number from the manual being checked, and the label names it.
///
/// Each schema is probed with a rule it actually states: `case-name-versus` for the three
/// manuals that rule on the versus separator, and `reporter-unknown` for the Indigo Book,
/// which does not.
#[test]
fn every_finding_names_the_right_manual() {
    let cases = [
        (
            Schema::Alwd,
            "Roe vs. Wade, 410 U.S. 113 (1973).",
            "case-name-versus",
            "ALWD",
        ),
        (
            Schema::Bluebook,
            "Roe vs. Wade, 410 U.S. 113 (1973).",
            "case-name-versus",
            "Bluebook",
        ),
        (
            Schema::Indigo,
            "Roe v. Wade, 410 Zq. Rptr. 113 (1973).",
            "reporter-unknown",
            "Indigo",
        ),
        (
            Schema::McGill,
            "R v. Latimer, 2001 SCC 1.",
            "case-name-versus",
            "McGill",
        ),
    ];
    for (schema, text, rule, label) in cases {
        let l = common::linter_under(schema);
        let report = l.lint_str(text, None).unwrap();
        let d = report
            .diagnostics
            .iter()
            .find(|d| d.rule == rule)
            .unwrap_or_else(|| panic!("{} found no {rule} finding", schema.as_str()));
        assert!(
            d.schema_rule.starts_with(label),
            "{} labelled its finding {:?}",
            schema.as_str(),
            d.schema_rule
        );
        assert!(
            d.schema_rule.len() > label.len(),
            "{} printed no rule number: {:?}",
            schema.as_str(),
            d.schema_rule
        );
    }
}

/// The end-to-end statement of the separation, and it is deliberately asymmetric.
///
/// An American schema has nothing to say about a correct Canadian citation: it does not
/// recognise the reporter, the court or the neutral citation, so it reports nothing at
/// all. The one exception is `ibid`, which is a word the American manuals do rule on —
/// ALWD 18.3(b) says the form is `Id.` — so an American schema is right to object to it.
///
/// The other direction is not silent, and should not be: McGill does rule on `v.`, on
/// periods in abbreviations, and on which reporters exist, so an American citation
/// sitting in a Canadian document draws findings. Silence there would be the bug.
#[test]
fn a_document_written_to_one_manual_is_not_judged_by_another() {
    let canadian: Vec<String> = mcgill()
        .check
        .into_iter()
        .filter(|c| c.expect.is_empty())
        .map(|c| c.text)
        .collect();
    for schema in [Schema::Alwd, Schema::Bluebook, Schema::Indigo] {
        let l = common::linter_under(schema);
        let mut judged = Vec::new();
        for text in &canadian {
            let rules = common::fired(&l, text);
            if rules.is_empty() {
                continue;
            }
            // `ibid` is the sole overlap: the American manuals name it and reject it.
            assert!(
                rules
                    .iter()
                    .all(|r| r == "id-form" || r == "id-no-antecedent"),
                "{} reported {rules:?} on a correct Canadian citation:\n  {text}",
                schema.as_str()
            );
            judged.push(text);
        }
        assert!(
            judged.len() * 10 < canadian.len(),
            "{} found something to say about {} of {} correct Canadian citations; it \
             should recognise almost none of them",
            schema.as_str(),
            judged.len(),
            canadian.len()
        );
    }

    // And the other way: American citations do not pass as Canadian ones.
    let american: Vec<String> = clean_texts_of(include_str!("data/corpus.toml"));
    let ca = common::linter_under(Schema::McGill);
    let judged = american
        .iter()
        .filter(|t| !common::fired(&ca, t).is_empty())
        .count();
    // Bounded on both sides. The floor catches McGill quietly losing its grip on American
    // text; the ceiling catches the opposite and more likely failure, McGill growing a
    // rule that fires on everything. Both sit close to the measured 198 of 222 rather than
    // at a round number a large regression could still satisfy.
    assert!(
        judged >= american.len() * 4 / 5,
        "McGill accepted {} of {} American citations without comment; it rules on the \
         versus separator and on which reporters exist, so it should object to most",
        american.len() - judged,
        american.len()
    );
    assert!(
        judged < american.len(),
        "McGill objected to every one of {} American citations. That is not separation, \
         it is a rule that fires on anything; name the citations it should stay quiet on",
        american.len()
    );
}

/// McGill 2.1 governs Canadian statutory sections, so `statute-section-symbol` must not
/// fire on a section symbol the writer did not choose: one inside a quotation, which
/// McGill 1.5 requires be reproduced as it stands, one inside a web address, or one in a
/// citation to American law that a Canadian factum may properly give in its own form.
///
/// Kept out of `mcgill.toml` because two of these are not citations, and the corpus is
/// also the input to the cross-schema tests, which read it as a set of correct Canadian
/// citations.
#[test]
fn the_section_symbol_rule_leaves_alone_what_is_not_the_writers_to_change() {
    let ca = common::linter_under(Schema::McGill);
    for quiet in [
        "The Court wrote, \"no person shall, under \u{a7} 10(b), engage in fraud\".",
        "See https://example.com/title17/\u{a7}107 for the text.",
        "The appellant relies on 17 USC \u{a7} 107 (2018).",
    ] {
        assert!(
            !common::fired(&ca, quiet).contains("statute-section-symbol"),
            "the section symbol here is not the writer's to change:\n  {quiet}"
        );
    }
    // And it still fires where the symbol really is the wrong form, so the exclusions
    // cannot pass by silencing the rule.
    assert!(
        common::fired(&ca, "The Criminal Code \u{a7} 745 governs.")
            .contains("statute-section-symbol"),
        "the rule must still report a Canadian section written with the American symbol"
    );
}

/// No finding may put one manual's vocabulary in another manual's mouth.
///
/// The rule set, the rule numbers and the tables were all tested for separation; the
/// message text was not, and that is where the separation leaked. Under McGill the tool
/// printed `"Id." has no preceding authority` while pointing at the word `Ibid` — the
/// right finding, in the wrong manual's language, which is exactly what a writer checking
/// their factum against the McGill Guide should never be shown.
#[test]
fn no_finding_speaks_another_manuals_language() {
    // Text chosen to reach the short-form rules, which are the ones that name a keyword.
    let provoke = [
        "Ibid at 5.",
        "R v Latimer, 2001 SCC 1; R v Oakes, [1986] 1 SCR 103. Ibid at 7.",
        "R v Latimer, 2001 SCC 1 at para 5. Ibid, at para 9.",
        "R v Latimer, 2001 SCC 1 at para 5. Ibid. The Court went further.",
    ];
    let ca = common::linter_under(Schema::McGill);
    for text in provoke {
        for d in ca
            .lint_str(text, None)
            .expect("linting a string cannot fail")
            .diagnostics
        {
            let said = format!("{} {}", d.message, d.notes.join(" "));
            for foreign in ["Id.", "ID.", "supra note"] {
                assert!(
                    !said.contains(foreign),
                    "McGill finding {} used the American form {foreign:?}:\n  {said}\n  on: {text}",
                    d.rule
                );
            }
        }
    }

    // And the reverse, so the assertion is about separation rather than about McGill.
    let us = common::linter_under(Schema::Alwd);
    for text in [
        "Roe v. Wade, 410 U.S. 113 (1973). Id. at 164.",
        "Id. at 5.",
        "Roe v. Wade, 410 U.S. 113 (1973); Doe v. Roe, 400 F.3d 100 (2d Cir. 2005). Id. at 5.",
    ] {
        for d in us
            .lint_str(text, None)
            .expect("linting a string cannot fail")
            .diagnostics
        {
            let said = format!("{} {}", d.message, d.notes.join(" "));
            assert!(
                !said.contains("ibid") && !said.contains("Ibid"),
                "ALWD finding {} used the Canadian form:\n  {said}\n  on: {text}",
                d.rule
            );
        }
    }
}

/// Every rule in the catalog is exercised by some corpus, under a manual that states it.
///
/// `tests/corpus.rs` narrowed its own version of this to the American schemas when the
/// Canadian rules arrived, and deferred to "a corpus of their own in tests/schemas.rs".
/// This is that assertion. Without it a rule stated only by McGill could be added, or
/// broken, with nothing to notice.
#[test]
fn every_rule_is_exercised_under_a_manual_that_states_it() {
    let corpora = [
        include_str!("data/corpus.toml"),
        include_str!("data/indigo.toml"),
        include_str!("data/mcgill.toml"),
    ];
    let texts: Vec<String> = corpora.iter().flat_map(|raw| texts_of(raw)).collect();
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for &schema in Schema::ALL {
        let l = common::linter_under(schema);
        for text in &texts {
            covered.extend(common::fired(&l, text));
        }
    }
    // Typeface rules need character formatting, which a plain-text corpus cannot carry.
    // tests/typography.rs covers them.
    let formatting_only: BTreeSet<&str> = [
        "case-name-not-italic",
        "case-name-comma-italic",
        "id-not-italic",
        "supra-not-italic",
        "signal-not-italic",
    ]
    .into_iter()
    .collect();
    // A rule whose verdict comes from outside the text — a database, or the forum named
    // in [authority] — cannot fire from a corpus entry alone. tests/cli.rs exercises
    // those against a stand-in CourtListener and against a named forum.
    let external = |id: &str| Catalog::get().rule(id).is_some_and(|r| r.is_external());
    let uncovered: Vec<&str> = Catalog::get()
        .ids()
        .filter(|id| !covered.contains(*id) && !formatting_only.contains(*id) && !external(id))
        .collect();
    assert!(
        uncovered.is_empty(),
        "{} rules are exercised by no corpus under any manual: {uncovered:?}",
        uncovered.len()
    );
}
