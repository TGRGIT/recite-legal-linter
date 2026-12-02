//! Property tests: invariants that must hold for every input, including inputs no one
//! would write on purpose.

mod common;

use proptest::prelude::{
    any, prop, prop_assert, prop_assert_eq, prop_oneof, proptest, Just, ProptestConfig, Strategy,
};

use recite::source::{markdown, plain, SourceFormat};
use recite_testkit::DocxBuilder;

/// Fragments that appear in real citations, so the generator produces text that actually
/// exercises the scanner rather than random noise it rejects immediately.
fn fragment() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("Roe v. Wade".to_string()),
        Just("In re Grand Jury".to_string()),
        Just("410 U.S. 113".to_string()),
        Just("400 F.2d 100".to_string()),
        Just("F. Supp. 2d".to_string()),
        Just("(7th Cir. 2005)".to_string()),
        Just("(S.D.N.Y. 2015)".to_string()),
        Just("Id.".to_string()),
        Just("supra".to_string()),
        Just("42 U.S.C. \u{a7} 1983".to_string()),
        Just("See, e.g.,".to_string()),
        Just(", at ".to_string()),
        Just("164-70".to_string()),
        Just("\u{201c}quoted\u{201d}".to_string()),
        Just("(".to_string()),
        Just(")".to_string()),
        Just(";".to_string()),
        Just(",".to_string()),
        Just(".".to_string()),
        Just("\n\n".to_string()),
        Just(" ".to_string()),
        Just("\u{4e2d}\u{6587}".to_string()),
        Just("\u{a0}".to_string()),
        Just("*".to_string()),
        Just("\u{a7}".to_string()),
        "[a-zA-Z0-9 .,]{0,12}",
    ]
}

/// Ordinary prose words. Deliberately excludes citation syntax (`id`, `see`, `cf`),
/// which is not "surrounding prose" but a citation in its own right.
fn prose_words() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just("the"),
            Just("court"),
            Just("held"),
            Just("that"),
            Just("statute"),
            Just("record"),
            Just("below"),
            Just("parties"),
            Just("argued"),
            Just("and"),
            Just("agreement"),
            Just("notice"),
            Just("was"),
            Just("not"),
            Just("required"),
        ],
        0..14,
    )
    .prop_map(|v| v.join(" "))
}

/// WordprocessingML fragments, including malformed nesting and tracked-change markers.
fn wordml_soup() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just("<w:p>".to_string()),
            Just("</w:p>".to_string()),
            Just("<w:r>".to_string()),
            Just("</w:r>".to_string()),
            Just("<w:rPr><w:i/></w:rPr>".to_string()),
            Just("<w:rPr><w:vanish/></w:rPr>".to_string()),
            Just("<w:t>Roe v. Wade, 410 U.S. 113 (1973).</w:t>".to_string()),
            Just("<w:t xml:space=\"preserve\"> Id. at 5. </w:t>".to_string()),
            Just("<w:del w:id=\"1\">".to_string()),
            Just("</w:del>".to_string()),
            Just("<w:ins w:id=\"2\">".to_string()),
            Just("</w:ins>".to_string()),
            Just("<w:moveFrom w:id=\"3\">".to_string()),
            Just("</w:moveFrom>".to_string()),
            Just("<w:tbl><w:tr><w:trPr><w:del w:id=\"4\"/></w:trPr><w:tc>".to_string()),
            Just("</w:tc></w:tr></w:tbl>".to_string()),
            Just("<w:pPr><w:rPr><w:del w:id=\"5\"/></w:rPr></w:pPr>".to_string()),
            Just("<w:footnoteReference w:id=\"1\"/>".to_string()),
            Just("<w:footnote w:id=\"1\">".to_string()),
            Just("</w:footnote>".to_string()),
            Just("<w:sym w:font=\"Symbol\" w:char=\"F0A7\"/>".to_string()),
            Just("<w:pict><w:txbxContent>".to_string()),
            Just("</w:txbxContent></w:pict>".to_string()),
            Just("<![CDATA[x]]>".to_string()),
            Just("&amp;&lt;".to_string()),
            Just("&bogus;".to_string()),
            Just("<".to_string()),
            Just(">".to_string()),
            "[a-zA-Z0-9 .,]{0,12}",
        ],
        0..40,
    )
    .prop_map(|v| v.concat())
}

fn citation_soup() -> impl Strategy<Value = String> {
    prop::collection::vec(fragment(), 0..40).prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, max_shrink_iters: 2000, ..ProptestConfig::default() })]

    /// Linting must never panic, whatever the input.
    #[test]
    fn never_panics_on_citation_soup(text in citation_soup()) {
        let _ = common::linter().lint_str(&text, None);
    }

    #[test]
    fn never_panics_on_arbitrary_unicode(text in "\\PC{0,400}") {
        let _ = common::linter().lint_str(&text, None);
    }

    #[test]
    fn never_panics_on_markdown(text in citation_soup()) {
        let doc = markdown::parse(&text, None);
        let _ = common::linter().lint_document(&doc);
    }

    /// Every diagnostic span must be a valid, in-bounds slice of the block it points at.
    #[test]
    fn spans_are_always_valid(text in citation_soup()) {
        let doc = plain::parse(&text, None);
        let diagnostics = common::linter().lint_document(&doc).diagnostics;
        for d in &diagnostics {
            let block = &doc.blocks[d.location.block];
            prop_assert!(d.location.start <= d.location.end);
            prop_assert!(d.location.end <= block.text.len());
            prop_assert!(block.text.is_char_boundary(d.location.start));
            prop_assert!(block.text.is_char_boundary(d.location.end));
            prop_assert_eq!(
                &block.text[d.location.start..d.location.end],
                d.snippet.as_str()
            );
        }
    }

    /// Linting is a pure function: the same input gives the same output.
    #[test]
    fn linting_is_deterministic(text in citation_soup()) {
        let l = common::linter();
        let a = l.lint_str(&text, None).unwrap().diagnostics;
        let b = l.lint_str(&text, None).unwrap().diagnostics;
        prop_assert_eq!(a, b);
    }

    /// Output is always sorted by document position.
    #[test]
    fn diagnostics_are_sorted(text in citation_soup()) {
        let d = common::linter().lint_str(&text, None).unwrap().diagnostics;
        for w in d.windows(2) {
            prop_assert!(w[0] <= w[1]);
        }
    }

    /// Prefixing a document with unrelated prose must not change the findings inside the
    /// original text, beyond shifting their positions.
    #[test]
    fn findings_are_local_to_their_paragraph(text in citation_soup()) {
        let l = common::linter();
        let base: Vec<String> = l.lint_str(&text, None).unwrap()
            .diagnostics.into_iter().map(|d| d.rule).collect();
        let prefixed = format!("Unrelated introductory prose about the record.\n\n{text}");
        let after: Vec<String> = l.lint_str(&prefixed, None).unwrap()
            .diagnostics.into_iter().map(|d| d.rule).collect();
        // `Id.`/`supra` antecedent rules legitimately change; everything else must not.
        let ignore = ["id-no-antecedent", "supra-no-antecedent", "id-stale",
                      "shortform-unknown-antecedent", "shortform-before-full"];
        let f = |v: Vec<String>| -> Vec<String> {
            v.into_iter().filter(|r| !ignore.contains(&r.as_str())).collect()
        };
        prop_assert_eq!(f(base), f(after));
    }

    /// Whitespace at the end of lines must not change what is reported.
    #[test]
    fn trailing_whitespace_is_irrelevant(text in citation_soup()) {
        let l = common::linter();
        let a: Vec<String> = l.lint_str(&text, None).unwrap()
            .diagnostics.into_iter().map(|d| d.rule).collect();
        let padded = text.replace('\n', "   \n");
        let b: Vec<String> = l.lint_str(&padded, None).unwrap()
            .diagnostics.into_iter().map(|d| d.rule).collect();
        prop_assert_eq!(a, b);
    }

    /// Reading the same bytes as `.txt` must never produce a typeface finding.
    #[test]
    fn plain_text_never_reports_typeface(text in citation_soup()) {
        let d = common::linter().lint_str(&text, None).unwrap().diagnostics;
        prop_assert!(!d.iter().any(|d| d.rule.ends_with("not-italic")));
    }

    /// The docx reader must survive arbitrary bytes without panicking — and, since
    /// random bytes never form a zip, arbitrary *XML* inside a valid archive as well, so
    /// the parser, style resolver and tracked-change state machine are actually reached.
    #[test]
    fn docx_reader_survives_arbitrary_bytes(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
        let _ = common::linter().lint_bytes(&bytes, None, SourceFormat::Docx);
    }

    #[test]
    fn docx_reader_survives_arbitrary_xml(body in wordml_soup()) {
        let doc = format!(
            r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#
        );
        let bytes = DocxBuilder::new()
            .without_document()
            .raw_file("word/document.xml", &doc)
            .raw_file("word/footnotes.xml", &format!(r#"<w:footnotes xmlns:w="x">{body}</w:footnotes>"#))
            .build();
        let _ = common::linter().lint_bytes(&bytes, None, SourceFormat::Docx);
    }

    /// Correct citations stay correct however much surrounding prose there is.
    ///
    /// The surrounding text is ordinary prose: words like `Id.` or `see` next to a
    /// citation are citation syntax in their own right, and the linter is supposed to
    /// notice them.
    #[test]
    fn a_correct_citation_stays_clean(before in prose_words(), after in prose_words()) {
        let text = format!("{before} Roe v. Wade, 410 U.S. 113, 164 (1973). {after}");
        let d = common::linter().lint_str(&text, None).unwrap().diagnostics;
        prop_assert!(d.is_empty(), "reported {:?} for {text:?}",
                     d.iter().map(|x| x.rule.as_str()).collect::<Vec<_>>());
    }
}

/// A separate, larger sweep over the scanner alone: it must terminate and stay in bounds
/// on inputs built entirely from citation punctuation.
#[test]
fn pathological_punctuation_terminates() {
    let l = common::linter();
    for pattern in [
        "(", ")", ",", ".", ";", "\u{a7}", "*", "_", "\"", "\u{201c}", "-", "\u{2013}",
    ] {
        for n in [1usize, 2, 10, 100, 1000] {
            let text = pattern.repeat(n);
            let _ = l.lint_str(&text, None);
        }
    }
    // Mixed, and interleaved with a real citation.
    for n in [10usize, 100, 500] {
        let noise: String = "(,.;\u{a7}\"*".repeat(n);
        let _ = l.lint_str(
            &format!("{noise}Roe v. Wade, 410 U.S. 113 (1973).{noise}"),
            None,
        );
    }
}

#[test]
fn very_long_single_paragraph_terminates() {
    let l = common::linter();
    let text = "Roe v. Wade, 410 U.S. 113, 164 (1973); ".repeat(2_000);
    let report = l.lint_str(&text, None).unwrap();
    assert_eq!(report.stats.citations, 2_000);
}

#[test]
fn very_many_paragraphs_terminate() {
    let l = common::linter();
    let text = "Roe v. Wade, 410 U.S. 113, 164 (1973).\n\n".repeat(5_000);
    let report = l.lint_str(&text, None).unwrap();
    assert_eq!(report.stats.blocks, 5_000);
}
