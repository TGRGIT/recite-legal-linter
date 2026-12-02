//! Typeface rules. These need character formatting, so they run over `.docx` and
//! Markdown; the same text as plain text must produce nothing.

mod common;

use recite::source::SourceFormat;
use recite::Config;
use recite_testkit as testkit;
use recite_testkit::{DocxBuilder, Run};

fn docx_rules(bytes: &[u8]) -> Vec<String> {
    common::rules_in(&common::linter(), bytes, SourceFormat::Docx)
}

fn md_rules(text: &str) -> Vec<String> {
    common::rules_in(&common::linter(), text.as_bytes(), SourceFormat::Markdown)
}

fn txt_rules(text: &str) -> Vec<String> {
    common::rules_in(&common::linter(), text.as_bytes(), SourceFormat::PlainText)
}

#[test]
fn italicised_case_name_is_accepted() {
    let bytes = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Roe v. Wade"),
            testkit::run(", 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert!(docx_rules(&bytes).is_empty());
}

#[test]
fn roman_case_name_is_reported() {
    let bytes = DocxBuilder::new()
        .runs(vec![testkit::run("Roe v. Wade, 410 U.S. 113, 164 (1973).")])
        .build();
    assert_eq!(docx_rules(&bytes), vec!["case-name-not-italic"]);
}

#[test]
fn partly_italicised_case_name_is_reported() {
    let bytes = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Roe"),
            testkit::run(" v. Wade, 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert_eq!(docx_rules(&bytes), vec!["case-name-not-italic"]);
}

#[test]
fn underlining_counts_as_italics() {
    let bytes = DocxBuilder::new()
        .runs(vec![
            Run {
                underline: true,
                ..testkit::run("Roe v. Wade")
            },
            testkit::run(", 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert!(docx_rules(&bytes).is_empty());
}

#[test]
fn id_must_be_italicised() {
    let good = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Roe v. Wade"),
            testkit::run(", 410 U.S. 113, 152 (1973)."),
        ])
        .runs(vec![testkit::italic("Id."), testkit::run(" at 164.")])
        .build();
    assert!(docx_rules(&good).is_empty());

    let bad = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Roe v. Wade"),
            testkit::run(", 410 U.S. 113, 152 (1973)."),
        ])
        .runs(vec![testkit::run("Id. at 164.")])
        .build();
    assert_eq!(docx_rules(&bad), vec!["id-not-italic"]);
}

#[test]
fn signals_must_be_italicised() {
    let bad = DocxBuilder::new()
        .runs(vec![
            testkit::run("See "),
            testkit::italic("Roe v. Wade"),
            testkit::run(", 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert_eq!(docx_rules(&bad), vec!["signal-not-italic"]);

    let good = DocxBuilder::new()
        .runs(vec![
            testkit::italic("See "),
            testkit::italic("Roe v. Wade"),
            testkit::run(", 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert!(docx_rules(&good).is_empty());
}

#[test]
fn supra_must_be_italicised() {
    let bad = DocxBuilder::new()
        .para("Laurence H. Tribe, American Constitutional Law 42 (3d ed. 2000).")
        .runs(vec![testkit::run("Tribe, supra, at 55.")])
        .build();
    assert_eq!(docx_rules(&bad), vec!["supra-not-italic"]);
}

#[test]
fn markdown_emphasis_satisfies_the_typeface_rules() {
    assert!(md_rules("*Roe v. Wade*, 410 U.S. 113, 164 (1973).").is_empty());
    assert_eq!(
        md_rules("Roe v. Wade, 410 U.S. 113, 164 (1973)."),
        vec!["case-name-not-italic"]
    );
    assert_eq!(
        md_rules("See *Roe v. Wade*, 410 U.S. 113, 164 (1973)."),
        vec!["signal-not-italic"]
    );
    assert!(md_rules("*See* *Roe v. Wade*, 410 U.S. 113, 164 (1973).").is_empty());
}

#[test]
fn plain_text_never_reports_typeface() {
    for text in [
        "Roe v. Wade, 410 U.S. 113, 164 (1973).",
        "See Roe v. Wade, 410 U.S. 113, 152 (1973). Id. at 164.",
    ] {
        let rules = txt_rules(text);
        assert!(
            !rules.iter().any(|r| r.ends_with("not-italic")),
            "plain text reported typeface: {rules:?}"
        );
    }
}

#[test]
fn markdown_columns_point_into_the_original_file() {
    let src = "Intro.\n\n*Roe v. Wade*, 400 F.2d 100 (7th Cir. 2005).\n";
    let report = common::linter()
        .lint_bytes(src.as_bytes(), None, SourceFormat::Markdown)
        .unwrap();
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.rule == "reporter-series-year")
        .expect("series warning");
    let (line, col) = (d.location.line.unwrap(), d.location.column.unwrap());
    assert_eq!(line, 3);
    let line_text = src.lines().nth(line - 1).unwrap();
    assert!(
        line_text[col - 1..].starts_with("F.2d"),
        "column {col} points at {:?}",
        &line_text[col - 1..]
    );
}

/// ALWD 8.3(b): a punctuation mark takes italics (or underlining) only where it sits inside
/// a component set that way, such as a comma within a case name or an abbreviation's
/// period; a mark that comes after the component stays in ordinary type. The comma after
/// `E.g.` is a separator, so the eighth edition leaves it in roman — and recite used to
/// report that form as only partly italicised.
#[test]
fn the_comma_after_a_signal_is_not_part_of_it() {
    assert!(
        !md_rules("*E.g.*, *Terry v. Ohio*, 392 U.S. 1, 30 (1968).")
            .contains(&"signal-not-italic".to_string()),
        "the comma after E.g. is ordinary type under 8.3(b)"
    );
    // Italicising it too is the writer's choice of where the component ends, not an error
    // recite can tell apart, so it passes as well.
    assert!(!md_rules("*E.g.,* *Terry v. Ohio*, 392 U.S. 1, 30 (1968).")
        .contains(&"signal-not-italic".to_string()));
    // A signal in roman type is still reported.
    assert!(md_rules("E.g., *Terry v. Ohio*, 392 U.S. 1, 30 (1968).")
        .contains(&"signal-not-italic".to_string()));
}

/// ALWD 3.4: a signal word doing the work of a verb in a textual sentence stays in roman
/// type.
#[test]
fn a_signal_used_as_a_verb_is_not_italicised() {
    assert!(
        !md_rules("For examples of the doctrine, see *Terry v. Ohio*, 392 U.S. 1, 30 (1968).")
            .contains(&"signal-not-italic".to_string()),
        "`see` is the verb of that sentence, not a signal introducing a citation"
    );
    // A citation clause also follows prose, but is set off with commas and the sentence
    // carries on past it — there the signal is a signal, and is italicised.
    assert!(
        md_rules(
            "Although the rule applies, see *Terry v. Ohio*, 392 U.S. 1, 30 (1968), the \
             court held otherwise."
        )
        .contains(&"signal-not-italic".to_string()),
        "a citation clause takes an italicised signal"
    );
    // And a citation sentence of its own certainly does.
    assert!(md_rules("See *Terry v. Ohio*, 392 U.S. 1, 30 (1968).")
        .contains(&"signal-not-italic".to_string()));
}

/// ALWD 19.2(a)(1): the comma between a case name and the rest of its citation is set in
/// ordinary type, not italics. Every other typeface rule looks for absent emphasis;
/// this one looks for emphasis that should not be there. `tests/corpus.rs` and
/// `tests/schemas.rs` excuse it from their coverage assertions as covered here.
#[test]
fn the_comma_after_a_case_name_is_not_italicised() {
    let italic_comma = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Roe v. Wade,"),
            testkit::run(" 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert_eq!(docx_rules(&italic_comma), vec!["case-name-comma-italic"]);

    let roman_comma = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Roe v. Wade"),
            testkit::run(", 410 U.S. 113, 164 (1973)."),
        ])
        .build();
    assert!(docx_rules(&roman_comma).is_empty());

    assert_eq!(
        md_rules("*Roe v. Wade,* 410 U.S. 113, 164 (1973)."),
        vec!["case-name-comma-italic"]
    );
    assert!(md_rules("*Roe v. Wade*, 410 U.S. 113, 164 (1973).").is_empty());
    // Plain text carries no formatting, so the question is unanswerable and unasked.
    assert!(txt_rules("Roe v. Wade, 410 U.S. 113, 164 (1973).")
        .iter()
        .all(|r| r != "case-name-comma-italic"));
}

/// The comma rule survives `document_type = "academic"`, where the case name of a full
/// citation is itself roman (19.2(a)(2)FN). That subsection repeats the comma requirement
/// verbatim, so a footnote that italicises the comma is still wrong — and recite used to
/// skip the whole check there.
#[test]
fn the_comma_rule_still_runs_in_academic_footnotes() {
    let cfg = Config::parse_str("[general]\ndocument_type = \"academic\"\n", None).unwrap();
    let academic = common::linter_for(cfg);
    let rules = |text: &str| -> Vec<String> {
        let mut v: Vec<String> = academic
            .lint_bytes(text.as_bytes(), None, SourceFormat::Markdown)
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.rule)
            .collect();
        v.sort();
        v.dedup();
        v
    };
    // The name is roman, as the footnote rule requires, but the comma is italicised.
    assert_eq!(
        rules("Roe v. Wade*,* 410 U.S. 113, 164 (1973)."),
        vec!["case-name-comma-italic"]
    );
    // The form the rule asks for reports nothing, and the roman case name is not
    // reported as un-italicised either.
    assert!(rules("Roe v. Wade, 410 U.S. 113, 164 (1973).").is_empty());
}

/// The citation after the name in the label tests: `Commonwealth v. Sinai`.
const SINAI: &str = ", 714 N.E.2d 830 (Mass. App. Ct. 1999).";

fn text_of(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// Outlines and case briefs set a label in front of each citation, and in text a label
/// reads as a party: `Citation Commonwealth v. Sinai` is capitalised words up to a `v.`
/// just as `Citation Oil & Gas Corp. v. Fowler` is. Where the typeface is known it tells
/// them apart, and the label is not part of the name. recite reported the name of every
/// such citation as only partly italicised.
#[test]
fn a_label_set_apart_by_its_typeface_is_not_part_of_the_case_name() {
    let docx = [
        // In bold — Word's Strong style — before the name in italics.
        vec![
            testkit::bold("Citation"),
            testkit::run(" "),
            testkit::italic("Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ],
        // In ordinary type, where the word says nothing but "citation".
        vec![
            testkit::run("Citation "),
            testkit::italic("Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ],
        // A label of two words, before a party name with connectives in it.
        vec![
            testkit::bold("Full Cite"),
            testkit::run(" "),
            testkit::italic("State ex rel. Smith v. Jones"),
            testkit::run(SINAI),
        ],
        // A roman label ending in a period, which before a capital reads as an
        // abbreviation and so does not end the clause.
        vec![
            testkit::run("Citation. "),
            testkit::italic("Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ],
        // A database citation, whose docket number after the name is roman too.
        vec![
            testkit::run("Citation "),
            testkit::italic("Smith v. Jones"),
            testkit::run(", No. 04-1234, 2005 WL 123456, at *2 (D. Mass. Jan. 5, 2005)."),
        ],
    ];
    for runs in docx {
        let text = text_of(&runs);
        let bytes = DocxBuilder::new().runs(runs).build();
        assert!(
            docx_rules(&bytes).is_empty(),
            "{text:?} reported {:?}",
            docx_rules(&bytes)
        );
    }

    // Before a short form, where the label is two words and the name one.
    let short = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ])
        .runs(vec![
            testkit::bold("Short Cite"),
            testkit::run(" "),
            testkit::italic("Sinai"),
            testkit::run(", 714 N.E.2d at 832."),
        ])
        .build();
    assert!(docx_rules(&short).is_empty(), "{:?}", docx_rules(&short));
    // And a short form whose party begins with a small letter.
    let ebay = DocxBuilder::new()
        .runs(vec![
            testkit::italic("eBay Inc. v. MercExchange, L.L.C."),
            testkit::run(", 547 U.S. 388 (2006)."),
        ])
        .runs(vec![
            testkit::bold("Short Cite"),
            testkit::run(" "),
            testkit::italic("eBay"),
            testkit::run(", 547 U.S. at 391."),
        ])
        .build();
    assert!(docx_rules(&ebay).is_empty(), "{:?}", docx_rules(&ebay));

    // Markdown carries the same two typefaces.
    for text in [
        "**Citation** *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).",
        "Citation *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).",
        // A dash against the label goes into the name with it, and comes off with it.
        "Citation\u{2014} *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).",
    ] {
        assert!(md_rules(text).is_empty(), "{text:?}: {:?}", md_rules(text));
    }
}

/// What the label test must leave alone: a name that really is only partly italicised,
/// and a heading in bold throughout. Each of these is reported exactly as before.
#[test]
fn a_name_only_partly_italicised_is_still_reported_beside_a_label() {
    let docx = [
        // `Smith` is in ordinary type but is neither bold nor a label.
        vec![
            testkit::run("Smith "),
            testkit::italic("Corp. v. Jones"),
            testkit::run(SINAI),
        ],
        // `v. Sinai` is not a name by itself, so nothing before it is a label.
        vec![
            testkit::run("Commonwealth "),
            testkit::italic("v. Sinai"),
            testkit::run(SINAI),
        ],
        vec![
            testkit::bold("Commonwealth"),
            testkit::run(" "),
            testkit::italic("v. Sinai"),
            testkit::run(SINAI),
        ],
        vec![
            testkit::italic("Roe"),
            testkit::run(" v. "),
            testkit::italic("Wade"),
            testkit::run(SINAI),
        ],
        // `Case v. L.A. Lumber Prods. Co.` is a case, so `Case` in roman is not a label.
        vec![
            testkit::run("Case "),
            testkit::italic("Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ],
        // A heading in bold throughout has no point where the bold stops.
        vec![testkit::bold(&format!("Commonwealth v. Sinai{SINAI}"))],
        vec![testkit::bold(&format!(
            "Citation Commonwealth v. Sinai{SINAI}"
        ))],
    ];
    for runs in docx {
        let text = text_of(&runs);
        let bytes = DocxBuilder::new().runs(runs).build();
        assert_eq!(
            docx_rules(&bytes),
            vec!["case-name-not-italic"],
            "{text:?} should still be reported"
        );
    }
    assert_eq!(
        md_rules("Smith *Corp. v. Jones*, 714 N.E.2d 830 (Mass. App. Ct. 1999)."),
        vec!["case-name-not-italic"]
    );
    // Plain text has no typeface to tell a label by, and reports none.
    assert!(
        txt_rules("Citation Commonwealth v. Sinai, 714 N.E.2d 830 (Mass. App. Ct. 1999).")
            .iter()
            .all(|r| !r.ends_with("not-italic"))
    );
}

/// A bold label before a name in ordinary type comes off, and what is left is reported
/// for what it is: a case name that is not italicised, with the finding on the name and
/// not on the label.
#[test]
fn a_roman_name_behind_a_bold_label_is_reported_without_the_label() {
    let docx = DocxBuilder::new()
        .runs(vec![
            testkit::bold("Citation"),
            testkit::run(" Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ])
        .build();
    let md = "**Citation** Commonwealth v. Sinai, 714 N.E.2d 830 (Mass. App. Ct. 1999).";
    for (bytes, format) in [
        (docx.as_slice(), SourceFormat::Docx),
        (md.as_bytes(), SourceFormat::Markdown),
    ] {
        let report = common::linter().lint_bytes(bytes, None, format).unwrap();
        let found: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|d| d.rule == "case-name-not-italic")
            .collect();
        assert_eq!(found.len(), 1, "{format:?}: {:?}", report.diagnostics);
        let d = found[0];
        assert_eq!(
            d.message,
            "the case name \"Commonwealth v. Sinai\" is not italicised"
        );
        assert_eq!(d.snippet, "Commonwealth v. Sinai");
        let at = "Citation ".len();
        assert_eq!(
            (d.location.start, d.location.end),
            (at, at + "Commonwealth v. Sinai".len()),
            "{format:?}"
        );
    }
}

/// Taking the label off the name must not leave it in front of the citation as prose.
/// Whether a citation stands as a sentence of its own is read from what precedes it, and a
/// bare `Citation` there read as a textual sentence the citation belonged to: the
/// abbreviations of ALWD 19.2(e)(2), which a name used in a textual sentence does not
/// take, and the final period of 2.1(a), which a citation clause does not take, both went
/// unchecked. Behind a label a citation opens its own sentence, as it does behind
/// `Citation:`, and is checked for both.
#[test]
fn a_citation_behind_a_label_still_opens_its_own_sentence() {
    const CORP: &str = "Smith v. Jones Corporation";
    let unterminated = SINAI.trim_end_matches('.');
    let labels: [fn(&str) -> Run; 2] = [testkit::bold, testkit::run];
    for label in labels {
        for (tail, expected) in [
            (SINAI, vec!["case-name-abbreviation"]),
            (
                unterminated,
                vec!["case-name-abbreviation", "citation-sentence-period"],
            ),
        ] {
            let runs = vec![
                label("Citation"),
                testkit::run(" "),
                testkit::italic(CORP),
                testkit::run(tail),
            ];
            let text = text_of(&runs);
            let bytes = DocxBuilder::new().runs(runs).build();
            assert_eq!(docx_rules(&bytes), expected, "{text:?}");
        }
    }
    // Markdown, beside the colon form it now matches.
    for label in ["**Citation**", "Citation", "**Citation:**", "Citation:"] {
        let full = format!("{label} *{CORP}*{SINAI}");
        assert_eq!(md_rules(&full), vec!["case-name-abbreviation"], "{full:?}");
        let open = format!("{label} *{CORP}*{unterminated}");
        assert_eq!(
            md_rules(&open),
            vec!["case-name-abbreviation", "citation-sentence-period"],
            "{open:?}"
        );
    }
}

/// The table of authorities is alphabetised on the name, and listed `Citation
/// Commonwealth v. Sinai` among the C's. A party whose name begins with the same word,
/// set in italics throughout, keeps it.
#[test]
fn the_table_of_authorities_lists_a_case_without_its_label() {
    let bytes = DocxBuilder::new()
        .runs(vec![
            testkit::bold("Citation"),
            testkit::run(" "),
            testkit::italic("Commonwealth v. Sinai"),
            testkit::run(SINAI),
        ])
        // In bold and italics both, the bold still stops where the name starts. The
        // finding never showed this one, because the whole of it is italic; the table did.
        .runs(vec![
            Run {
                italic: true,
                ..testkit::bold("Citation")
            },
            testkit::run(" "),
            testkit::italic("Commonwealth v. Marcavage"),
            testkit::run(", 918 N.E.2d 855 (Mass. App. Ct. 2009)."),
        ])
        .runs(vec![
            testkit::italic("Citation Oil & Gas Corp. v. Fowler"),
            testkit::run(", 702 N.E.2d 830 (Mass. App. Ct. 1999)."),
        ])
        .build();
    let linter = common::linter();
    let doc = linter.read(&bytes, None, SourceFormat::Docx).unwrap();
    let table = linter.table_of_authorities(&doc);
    let cases: Vec<&str> = table
        .sections
        .iter()
        .find(|s| s.title == "Cases")
        .expect("a Cases section")
        .entries
        .iter()
        .map(|e| e.citation.as_str())
        .collect();
    assert_eq!(
        cases,
        vec![
            "Citation Oil & Gas Corp. v. Fowler, 702 N.E.2d 830 (Mass. App. Ct. 1999)",
            "Commonwealth v. Marcavage, 918 N.E.2d 855 (Mass. App. Ct. 2009)",
            "Commonwealth v. Sinai, 714 N.E.2d 830 (Mass. App. Ct. 1999)",
        ]
    );
    assert!(docx_rules(&bytes).is_empty(), "{:?}", docx_rules(&bytes));
}

// ---------------------------------------------------------------------------
// What the formats say about a block beyond its typeface
// ---------------------------------------------------------------------------

/// ALWD 6.5(b): inside a block, a quotation from another authority takes double quotation
/// marks whatever its length, so (as we read the rule) it is never blocked itself. The
/// block keeps its source's punctuation and the conventions of 6.4(b). Plain text cannot
/// say a paragraph is a block quotation; Markdown and `.docx` can.
#[test]
fn a_long_quotation_inside_a_block_quotation_is_not_told_to_be_blocked() {
    // The inner quotation is Hardy v. Cross, 565 U.S. 65, 71 (2011) (per curiam), word for
    // word. The block around it, and Smith v. Jones as its source, are invented, so the
    // source is dated after Hardy and given a volume of its year.
    let inner = "We have never held that the prosecution must have issued a subpoena if it \
                 wishes to prove that a witness who goes into hiding is unavailable for \
                 Confrontation Clause purposes, and the issuance of a subpoena may do little \
                 good if a sexual assault witness is so fearful of an assailant that she is \
                 willing to risk his acquittal by failing to testify at trial.";
    let passage = format!(
        "Hiding witnesses are a familiar problem, and the Justices have refused to make a \
         subpoena the test: \u{201c}{inner}\u{201d} Reluctant witnesses, though, remain \
         unaddressed."
    );
    // ALWD 5.4(a) gives the inner quotation's source in a `quoting` parenthetical, and
    // 6.5(e) puts the block's citation on the line below it.
    let md = format!(
        "One court read the holding narrowly:\n\n> {passage}\n\n*Smith v. Jones*, 100 F.4th \
         1000, 1005 (9th Cir. 2024) (quoting *Hardy v. Cross*, 565 U.S. 65, 71 (2011) (per \
         curiam)).\n"
    );
    assert!(md_rules(&md).is_empty(), "{:?}", md_rules(&md));
    let bytes = DocxBuilder::new()
        .para("One court read the holding narrowly:")
        .para_styled(&passage, "Quote")
        .build();
    assert!(docx_rules(&bytes).is_empty(), "{:?}", docx_rules(&bytes));
    // Out of the block, the same quotation is long enough to block.
    assert_eq!(txt_rules(&passage), vec!["quotation-block-required"]);
}

/// ALWD 7.8 applies to the ellipses of a block quotation as much as to a quotation in
/// quotation marks, and a block quotation has none to find it by.
#[test]
fn an_ellipsis_in_a_block_quotation_is_checked() {
    let md = "The court explained:\n\n> There is something unsettling about a rule that \
              gives robots free rein...To the extent that it depends on scale, it encourages \
              copying.\n";
    assert_eq!(md_rules(md), vec!["ellipsis-form"]);
}

/// A Markdown backslash escape is the character it escapes. `AT\&T` with the backslash
/// left in was a case name no rule could read.
#[test]
fn backslash_escapes_do_not_break_a_citation() {
    let linter = common::linter();
    let md = "AT\\&T Corp. v. Iowa Utils. Bd., 525 U.S. 366, 370 (1999).\n";
    let doc = linter
        .read(md.as_bytes(), None, SourceFormat::Markdown)
        .unwrap();
    let report = linter.lint_document(&doc);
    let names: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.rule == "case-name-not-italic")
        .map(|d| d.snippet.as_str())
        .collect();
    assert_eq!(names, vec!["AT&T Corp. v. Iowa Utils. Bd."]);
}

/// ALWD 19.16(d): "three underlined spaces" stand for a volume or page not yet known, and
/// in Word that is what they are. Read as text they were nothing, and the blank official
/// cite was not recognised as one. The citation takes ALWD 19.13's form for a decision not
/// yet in its reporter: docket number, blank official cite, database identifier, and the
/// court with the exact date. The case is invented: a real decision's volume and page are
/// blank only until its bound volume appears, so it is dated in the tests' pinned year.
#[test]
fn underlined_spaces_are_the_blank_of_an_official_cite() {
    let underlined = |t: &str| Run {
        underline: true,
        ..testkit::run(t)
    };
    let bytes = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Doe v. Roe"),
            testkit::run(", No. 25-1234, "),
            underlined("   "),
            testkit::run(" U.S. "),
            underlined("   "),
            testkit::run(", 2026 LX 123456 (U.S. June 1, 2026)."),
        ])
        .build();
    let doc = common::linter()
        .read(&bytes, None, SourceFormat::Docx)
        .unwrap();
    let blank = "Doe v. Roe, No. 25-1234, ___ U.S. ___, 2026 LX 123456 (U.S. June 1, 2026).";
    assert_eq!(doc.blocks[0].text, blank);
    assert!(docx_rules(&bytes).is_empty(), "{:?}", docx_rules(&bytes));
    // Spaces that are not underlined are only spaces, so the same runs without underlining
    // read differently.
    let plain = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Doe v. Roe"),
            testkit::run(", No. 25-1234, "),
            testkit::run("   "),
            testkit::run(" U.S. "),
            testkit::run("   "),
            testkit::run(", 2026 LX 123456 (U.S. June 1, 2026)."),
        ])
        .build();
    let doc = common::linter()
        .read(&plain, None, SourceFormat::Docx)
        .unwrap();
    assert_ne!(doc.blocks[0].text, blank);
    // An underlined case name keeps its spaces.
    let bytes = DocxBuilder::new()
        .runs(vec![
            underlined("Roe v. Wade"),
            testkit::run(", 410 U.S. 113 (1973)."),
        ])
        .build();
    let doc = common::linter()
        .read(&bytes, None, SourceFormat::Docx)
        .unwrap();
    assert_eq!(doc.blocks[0].text, "Roe v. Wade, 410 U.S. 113 (1973).");
}

/// A no-break space is a space to every rule, whichever format brings it.
#[test]
fn no_break_spaces_inside_a_citation_are_spaces() {
    let text = "See Bush v. Gore, 531\u{a0}U.S. 98, 104 (2000) (per curiam); Smith v. \
                Jones, 100\u{a0}F.4th 1000, 1005 (9th\u{202f}Cir. 2024).";
    assert!(txt_rules(text).is_empty(), "{:?}", txt_rules(text));
    let md = text
        .replacen("See", "*See*", 1)
        .replace("Bush v. Gore", "*Bush v. Gore*")
        .replace("Smith v. Jones", "*Smith v. Jones*");
    assert!(md_rules(&md).is_empty(), "{md}: {:?}", md_rules(&md));
    let bytes = DocxBuilder::new()
        .runs(vec![
            testkit::italic("Bush v. Gore"),
            testkit::run(", 531\u{a0}U.S. 98, 104 (2000) (per curiam)."),
        ])
        .build();
    assert!(docx_rules(&bytes).is_empty(), "{:?}", docx_rules(&bytes));
}

/// The sentence before a citation is not part of its case name, even when it ends in a
/// short capitalised word that might abbreviate a party's. A quotation can close on the
/// party's own surname with the citation straight after, as the first one here does; a
/// closing quotation mark ends the sentence in any format, and roman type ending in a
/// period before an italic name ends it where the typeface is known.
#[test]
fn the_sentence_before_a_citation_is_not_part_of_its_name() {
    for text in [
        "“The officer checked the motor vehicle registration of the abandoned car and learned that it was registered to the petitioner, Edward G. Welsh.” *Welsh v. Wisconsin*, 466 U.S. 740, 742 (1984).",
        "“The search was conducted by the FBI.” *Terry v. Ohio*, 392 U.S. 1, 30 (1968).",
        "The search violated the Fourth Amendment. *Terry v. Ohio*, 392 U.S. 1, 30 (1968).",
        "The officer then arrested John Smith. *Terry v. Ohio*, 392 U.S. 1, 30 (1968).",
    ] {
        assert!(md_rules(text).is_empty(), "{text}: {:?}", md_rules(text));
    }
    // A roman name is still a roman name.
    assert_eq!(
        md_rules("The officer then arrested John Smith. Terry v. Ohio, 392 U.S. 1 (1968)."),
        vec!["case-name-not-italic"]
    );
}

/// What stands between a case name and its citation, or in front of the name, is not
/// part of it: a docket number and a pending parallel member (19.13, and an official cite
/// whose volume and page are still blank), a court document's title (19.15(b)), a
/// time-marker pinpoint, and a 19.2(p)(2) parenthetical after the name. Each was read into
/// the name, which was then reported as only partly italicised. The cases awaiting a
/// volume are invented, since a real one's blanks are filled once its volume is bound.
#[test]
fn what_surrounds_a_case_name_is_not_part_of_it() {
    for text in [
        "*Doe v. District of Columbia*, No. 26-7015, ___ F.4th ___, 2026 LX 401000 (D.C. Cir. Nov. 3, 2026).",
        "*Doe v. Roe*, No. 25-1234, ___ U.S. ___, 2026 LX 123456 (U.S. June 1, 2026).",
        "Complaint, *Doe v. Roe*, No. 19 CV 2210, 2019 WL 1000000, at *1 (S.D.N.Y. Mar. 4, 2019).",
        "Oral Argument at 13:20, *Torres v. Madrid*, 592 U.S. 306 (2021) (No. 19-292).",
        "*Zebley v. Graff* (*In re Graff*), 457 B.R. 429 (Bankr. W.D. Pa. 2011).",
        // A name that ends in an abbreviation, its period right before the docket's comma.
        // (A private party: ALWD 19.2(j) writes a city's name out in full.)
        "*Doe v. Acme Co.*, No. 26-1000, ___ F.4th ___, 2026 LX 400000 (9th Cir. Oct. 6, 2026).",
        // A party with a comma inside it, then the 19.2(p)(2) parenthetical.
        "*Doe v. Acme Dredging, Inc.* (*In re Doe*), 100 F.3d 1199 (5th Cir. 1996).",
    ] {
        assert!(md_rules(text).is_empty(), "{text}: {:?}", md_rules(text));
    }
    for text in [
        "Zebley v. Graff (*In re Graff*), 457 B.R. 429 (Bankr. W.D. Pa. 2011).",
        "Doe v. Acme Dredging, Inc. (*In re Doe*), 100 F.3d 1199 (5th Cir. 1996).",
    ] {
        assert_eq!(md_rules(text), vec!["case-name-not-italic"], "{text}");
    }
}

/// ALWD 2.1(d)FN and 19.16(g)FN: the sentence that calls a footnote names the case, and
/// the note gives only the rest of the citation — a sentence naming Herring v. United
/// States, say, and a note reading "555 U.S. 135 (2009)." A note whose paragraph names no
/// case is still missing its name.
#[test]
fn a_footnote_takes_its_case_name_from_the_sentence_that_calls_it() {
    let named = DocxBuilder::new()
        .para_with_footnote(
            "The Court took up a police error in a warrant database in Herring v. United States.",
            "2",
            vec![testkit::run("555 U.S. 135 (2009).")],
        )
        .build();
    assert!(docx_rules(&named).is_empty(), "{:?}", docx_rules(&named));
    let unnamed = DocxBuilder::new()
        .para_with_footnote(
            "The Court took up a police error in a warrant database.",
            "2",
            vec![testkit::run("555 U.S. 135 (2009).")],
        )
        .build();
    assert_eq!(docx_rules(&unnamed), vec!["case-name-missing"]);
}
