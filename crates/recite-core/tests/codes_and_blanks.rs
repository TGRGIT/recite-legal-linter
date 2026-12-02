//! Citations that were read wrongly or not at all: a decision whose page and pinpoint are
//! both still blank, the Illinois act-and-section form, a code subject joined by `&`, a
//! code citation inside a parenthetical, the Model Code's `EC` and `DR`, and a model
//! code's publication parenthetical as the Bluebook and the Indigo Book write it.
//!
//! Each is checked end to end, through the linter and the table of authorities, because
//! every one of them was a scanner or rule fault that surfaced as a finding on a correct
//! citation or as an authority missing from, or misspelled in, the table.

use recite::source::plain;
use recite::table_of_authorities::TableOfAuthorities;
use recite::{Config, Host, Linter};

fn linter(config: &str) -> Linter {
    let mut cfg = Config::parse_str(config, None).expect("config");
    cfg.options.current_year = Some(2026);
    Linter::new(cfg, Host::in_year(2026))
}

fn rules(config: &str, text: &str) -> Vec<String> {
    let mut v: Vec<String> = linter(config)
        .lint_str(text, None)
        .expect("plain text always lints")
        .diagnostics
        .into_iter()
        .map(|d| d.rule)
        .collect();
    v.sort();
    v
}

fn messages(config: &str, text: &str) -> Vec<String> {
    linter(config)
        .lint_str(text, None)
        .expect("plain text always lints")
        .diagnostics
        .into_iter()
        .map(|d| d.message)
        .collect()
}

fn table_for(text: &str) -> TableOfAuthorities {
    let doc = plain::parse(text, None);
    linter("").table_of_authorities(&doc)
}

fn section<'a>(t: &'a TableOfAuthorities, title: &str) -> Vec<&'a str> {
    t.sections
        .iter()
        .find(|s| s.title == title)
        .map(|s| s.entries.iter().map(|e| e.citation.as_str()).collect())
        .unwrap_or_default()
}

const BLUEBOOK: &str = "[general]\nschema = \"bluebook\"\n";
const INDIGO: &str = "[general]\nschema = \"indigo\"\n";

/// `570 U.S. ___, ___ (2013)` leaves the pinpoint blank as well as the page. The scanner
/// stopped at the second blank and never reached the parenthetical.
#[test]
fn a_blank_pinpoint_does_not_hide_the_parenthetical() {
    let text = "Shelby County v. Holder, 570 U.S. ___, ___ (2013). \
                Shelby County, 570 U.S. at 5. Shelby County, 570 U.S., at ___.";
    assert_eq!(rules("", text), Vec::<String>::new());
    assert_eq!(
        section(&table_for(text), "Cases"),
        ["Shelby County v. Holder, 570 U.S. ___ (2013)"]
    );
}

/// A decision with no page yet is a full citation, and needs its name like any other.
#[test]
fn a_nameless_citation_with_no_page_yet_is_reported() {
    let text = "The Court so held. 570 U.S. ___ (2013). Later, 570 U.S. ___ (2013).";
    assert_eq!(rules("", text), ["case-name-missing", "case-name-missing"]);
    // Nothing tells the two apart, so neither is folded into the other.
    assert_eq!(section(&table_for(text), "Cases").len(), 2);
}

/// `EC 1-1` and `DR 1-101` are different provisions of one code, and what the first
/// citation brought in is the CODE. Under ALWD 30.5(d), where id. will not serve, a short
/// citation is the full one less its `(A.B.A. <year>)` parenthetical; under 30.5(e)FN the
/// full form comes back only for a code left uncited (in full, in short form or by id.) in
/// that footnote and the five before it. So the third is a short form: a Model Rules
/// citation sits between the two Model Code ones, so id. is unavailable.
#[test]
fn a_second_provision_of_a_cited_model_code_is_a_short_form() {
    let text = "See Model Code of Pro. Resp. EC 1-1 (A.B.A. 1980). \
                See also Model Rules of Pro. Conduct r. 1.1 (A.B.A. 1983). \
                See Model Code of Pro. Resp. DR 1-101.";
    assert_eq!(rules("", text), Vec::<String>::new());
    // A code not yet cited still needs its parenthetical.
    let first = "See Model Code of Pro. Resp. DR 1-101. \
                 See Model Rules of Pro. Conduct r. 1.1 (A.B.A. 1983).";
    assert_eq!(rules("", first), ["model-code-parenthetical"]);
}

/// Illinois cites by act and section with no section symbol (ALWD 21.4(a)).
#[test]
fn the_illinois_act_and_section_form_is_read() {
    let text = "See 735 Ill. Comp. Stat. 5/2-619 (2024).";
    assert_eq!(rules("", text), Vec::<String>::new());
    assert_eq!(
        section(&table_for(text), "Statutes and Regulations"),
        ["735 Ill. Comp. Stat. 5/2-619 (2024)"]
    );
    // Prose naming the code is not a citation.
    let prose = "The 3 Ill. Comp. Stat. provisions differ.";
    assert!(table_for(prose).is_empty());
}

#[test]
fn a_code_subject_joined_by_an_ampersand_is_read() {
    let text = "See Tex. Bus. & Com. Code Ann. \u{a7} 17.46 (West 2020).";
    assert_eq!(rules("", text), Vec::<String>::new());
    // With its publisher, as ALWD 21.2(f) and the appendix's Texas template have it.
    assert_eq!(
        section(&table_for(text), "Statutes and Regulations"),
        ["Tex. Bus. & Com. Code Ann. \u{a7} 17.46 (West 2020)"]
    );
}

/// A code citation inside a parenthetical used to take the closing `)` as part of its
/// section number, so one provision was listed twice.
#[test]
fn a_parenthetical_keeps_its_closing_parenthesis() {
    let text = "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005) \
                (citing Mass. Gen. Laws ch. 272, \u{a7} 53). \
                See Mass. Gen. Laws ch. 272, \u{a7} 53. \
                Also (citing 42 U.S.C. \u{a7} 1983(a)(1)).";
    assert_eq!(
        section(&table_for(text), "Statutes and Regulations"),
        // Federal before state: ALWD 4.3(b).
        [
            "42 U.S.C. \u{a7} 1983(a)(1)",
            "Mass. Gen. Laws ch. 272, \u{a7} 53"
        ]
    );
}

/// The Bluebook and the Indigo Book spell the promulgator out.
#[test]
fn a_spelled_out_promulgator_is_a_publication_parenthetical() {
    for config in [BLUEBOOK, INDIGO] {
        for text in [
            "Model Penal Code \u{a7} 2.02 (Am. L. Inst. 1962).",
            "Model Rules of Pro. Conduct r. 1.7 (Am. Bar Ass'n 2020).",
            "Model Rules of Pro. Conduct r. 1.7 (Am. Bar Ass\u{2019}n 2020).",
            "U.C.C. \u{a7} 2-201 (Am. L. Inst. & Unif. L. Comm'n 2002).",
        ] {
            assert_eq!(rules(config, text), Vec::<String>::new(), "{config} {text}");
        }
    }
    // And what is suggested is in the form of the manual in force.
    let missing = "Model Penal Code \u{a7} 2.02.";
    assert!(messages(BLUEBOOK, missing)[0].contains("(Am. L. Inst. <year>)"));
    assert!(messages("", missing)[0].contains("(A.L.I. <year>)"));
}
