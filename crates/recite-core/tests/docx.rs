//! `.docx` reading: structure, formatting, footnote ordering, tracked changes, and
//! hostile or malformed archives.

mod common;

use std::io::Cursor;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use recite::source::docx::{DocxOptions, TrackedChanges};
use recite::source::{docx, BlockKind, Document, Emphasis, SourceFormat};
use recite_testkit as testkit;
use recite_testkit::DocxBuilder;

fn parse(bytes: &[u8]) -> Document {
    docx::parse(bytes, None, &DocxOptions::default()).expect("valid docx")
}

fn parse_with(bytes: &[u8], opts: &DocxOptions) -> Document {
    docx::parse(bytes, None, opts).expect("valid docx")
}

fn texts(doc: &Document) -> Vec<String> {
    doc.blocks.iter().map(|b| b.text.clone()).collect()
}

#[test]
fn reads_paragraphs_in_order() {
    let d = parse(&DocxBuilder::new().para("First.").para("Second.").build());
    assert_eq!(texts(&d), vec!["First.", "Second."]);
    assert_eq!(d.format, SourceFormat::Docx);
    assert!(matches!(d.blocks[0].kind, BlockKind::Body { paragraph: 1 }));
    assert!(matches!(d.blocks[1].kind, BlockKind::Body { paragraph: 2 }));
}

#[test]
fn paragraph_numbers_count_the_blank_paragraphs_too() {
    // The number a diagnostic prints has to be the one the writer counts in Word. A
    // worksheet with a blank line between every answer drifts by one per blank if the
    // empty paragraphs are skipped, which put recite eleven out by the end of a real file.
    let d = parse(
        &DocxBuilder::new()
            .para("First.")
            .para("")
            .para("")
            .para("Fourth.")
            .build(),
    );
    assert_eq!(d.blocks.len(), 2, "blank paragraphs carry no text to check");
    assert!(matches!(d.blocks[0].kind, BlockKind::Body { paragraph: 1 }));
    assert!(
        matches!(d.blocks[1].kind, BlockKind::Body { paragraph: 4 }),
        "got {:?}",
        d.blocks[1].kind
    );
}

#[test]
fn joins_runs_within_a_paragraph() {
    let d = parse(
        &DocxBuilder::new()
            .runs(vec![
                testkit::italic("Roe v. Wade"),
                testkit::run(", 410 U.S. 113 (1973)."),
            ])
            .build(),
    );
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113 (1973)."]);
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::All);
    assert_eq!(d.blocks[0].emphasis(13..25), Emphasis::None);
}

#[test]
fn preserves_significant_whitespace() {
    let d = parse(
        &DocxBuilder::new()
            .runs(vec![
                testkit::run("See "),
                testkit::italic("Roe"),
                testkit::run(" at 164."),
            ])
            .build(),
    );
    assert_eq!(texts(&d), vec!["See Roe at 164."]);
}

#[test]
fn character_styles_resolve_through_based_on() {
    let d = parse(
        &DocxBuilder::new()
            .style("CaseName", None, true)
            .style("CaseNameAlt", Some("CaseName"), false)
            .runs(vec![
                testkit::styled("Roe v. Wade", "CaseNameAlt"),
                testkit::run(", 410 U.S. 113 (1973)."),
            ])
            .build(),
    );
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::All);
}

#[test]
fn paragraph_styles_apply_to_every_run() {
    let d = parse(
        &DocxBuilder::new()
            .style("Quote", None, true)
            .para_styled("Roe v. Wade, 410 U.S. 113 (1973).", "Quote")
            .build(),
    );
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::All);
}

#[test]
fn footnotes_follow_the_paragraph_that_cites_them() {
    let bytes = DocxBuilder::new()
        .para("Opening paragraph.")
        .para_with_footnote(
            "The Court so held.",
            "2",
            vec![testkit::run("Roe v. Wade, 410 U.S. 113, 164 (1973).")],
        )
        .para("Closing paragraph.")
        .build();
    let d = parse(&bytes);
    assert_eq!(
        texts(&d),
        vec![
            "Opening paragraph.",
            "The Court so held.",
            "Roe v. Wade, 410 U.S. 113, 164 (1973).",
            "Closing paragraph.",
        ],
        "footnotes must be read where they are referenced"
    );
    // Numbered as the reader sees it — first referenced note is footnote 1 — not by the
    // file's internal id.
    assert!(matches!(&d.blocks[2].kind, BlockKind::Footnote { number } if number == "1"));
    assert_eq!(d.blocks[2].kind.label(), "footnote 1");
}

#[test]
fn footnote_separators_are_skipped() {
    let d = parse(
        &DocxBuilder::new()
            .para_with_footnote("Text.", "3", vec![testkit::run("A note.")])
            .build(),
    );
    assert_eq!(d.blocks.len(), 2);
}

#[test]
fn endnotes_are_read() {
    let d = parse(
        &DocxBuilder::new()
            .para_with_endnote("Text.", "4", "An endnote.")
            .build(),
    );
    assert_eq!(texts(&d), vec!["Text.", "An endnote."]);
    assert!(matches!(&d.blocks[1].kind, BlockKind::Endnote { number } if number == "1"));
}

#[test]
fn footnotes_can_be_switched_off() {
    let bytes = DocxBuilder::new()
        .para_with_footnote("Text.", "2", vec![testkit::run("A note.")])
        .build();
    let opts = DocxOptions {
        include_footnotes: false,
        ..Default::default()
    };
    assert_eq!(texts(&parse_with(&bytes, &opts)), vec!["Text."]);
}

#[test]
fn tables_are_read_cell_by_cell() {
    let d = parse(&DocxBuilder::new().table_row(&["Case", "Holding"]).build());
    assert_eq!(texts(&d), vec!["Case", "Holding"]);
    assert!(matches!(
        d.blocks[0].kind,
        BlockKind::TableCell { row: 1, column: 1 }
    ));
    assert!(matches!(
        d.blocks[1].kind,
        BlockKind::TableCell { row: 1, column: 2 }
    ));
}

#[test]
fn tracked_changes_accepted_by_default() {
    let d = parse(
        &DocxBuilder::new()
            .runs(vec![
                testkit::run("kept "),
                testkit::inserted("added "),
                testkit::deleted("removed "),
            ])
            .build(),
    );
    assert_eq!(texts(&d), vec!["kept added "]);
}

#[test]
fn tracked_changes_can_be_rejected() {
    let bytes = DocxBuilder::new()
        .runs(vec![
            testkit::run("kept "),
            testkit::inserted("added "),
            testkit::deleted("removed "),
        ])
        .build();
    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    assert_eq!(texts(&parse_with(&bytes, &opts)), vec!["kept removed "]);
}

#[test]
fn field_instructions_are_not_read_as_text() {
    let d = parse(
        &DocxBuilder::new()
            .para_with_field("Visible.", " HYPERLINK \\l \"bookmark\" ")
            .build(),
    );
    assert_eq!(texts(&d), vec!["Visible."]);
}

#[test]
fn headers_are_off_by_default_and_can_be_enabled() {
    let bytes = DocxBuilder::new()
        .para("Body.")
        .header("Header text.")
        .build();
    assert_eq!(texts(&parse(&bytes)), vec!["Body."]);
    let opts = DocxOptions {
        include_headers: true,
        ..Default::default()
    };
    let d = parse_with(&bytes, &opts);
    assert_eq!(texts(&d), vec!["Body.", "Header text."]);
    assert_eq!(d.blocks[1].kind, BlockKind::Header);
}

#[test]
fn empty_paragraphs_are_dropped() {
    let d = parse(&DocxBuilder::new().para("A.").para("   ").para("B.").build());
    assert_eq!(texts(&d), vec!["A.", "B."]);
}

#[test]
fn xml_entities_are_decoded() {
    let d = parse(
        &DocxBuilder::new()
            .para("Smith & Wesson v. Doe <sic>")
            .build(),
    );
    assert_eq!(texts(&d), vec!["Smith & Wesson v. Doe <sic>"]);
}

// ---------------------------------------------------------------------------
// Hostile and malformed input
// ---------------------------------------------------------------------------

#[test]
fn rejects_a_non_zip() {
    let err = docx::parse(b"this is not a zip file", None, &DocxOptions::default())
        .expect_err("must fail");
    assert!(err.to_string().contains("archive"), "{err}");
}

#[test]
fn rejects_an_archive_without_document_xml() {
    let bytes = DocxBuilder::new().para("x").without_document().build();
    let err = docx::parse(&bytes, None, &DocxOptions::default()).expect_err("must fail");
    assert!(err.to_string().contains("document.xml"), "{err}");
}

#[test]
fn rejects_an_oversized_archive() {
    let bytes = DocxBuilder::new().para("x").build();
    let opts = DocxOptions {
        max_uncompressed_bytes: 10,
        ..Default::default()
    };
    let err = docx::parse(&bytes, None, &opts).expect_err("must fail");
    assert!(err.to_string().contains("limit"), "{err}");
}

#[test]
fn survives_truncated_and_unbalanced_xml() {
    for xml in [
        r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Roe"#,
        r#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>A</w:t></w:r></w:p></w:body>"#,
        r#"<w:document xmlns:w="x"><w:body></w:p></w:r></w:t></w:body></w:document>"#,
        "",
    ] {
        let bytes = DocxBuilder::new()
            .without_document()
            .raw_file("word/document.xml", xml)
            .build();
        // Either a clean parse or a clean error, never a panic.
        let _ = docx::parse(&bytes, None, &DocxOptions::default());
    }
}

#[test]
fn survives_deeply_nested_markup() {
    let depth = 5_000;
    let mut xml = String::from(r#"<w:document xmlns:w="x"><w:body><w:p>"#);
    for _ in 0..depth {
        xml.push_str("<w:smartTag>");
    }
    xml.push_str("<w:r><w:t>Roe v. Wade, 410 U.S. 113 (1973).</w:t></w:r>");
    for _ in 0..depth {
        xml.push_str("</w:smartTag>");
    }
    xml.push_str("</w:p></w:body></w:document>");
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", &xml)
        .build();
    let d = parse(&bytes);
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113 (1973)."]);
}

#[test]
fn an_xml_entity_bomb_is_refused_not_expanded() {
    // The entity is referenced, so the reader has to decide what to do with it: it must
    // neither expand it (the bomb) nor panic. A clean error is the right outcome.
    let xml = r#"<?xml version="1.0"?>
<!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;">]>
<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Safe &lol2;</w:t></w:r></w:p></w:body></w:document>"#;
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", xml)
        .build();
    match docx::parse(&bytes, None, &DocxOptions::default()) {
        Ok(d) => assert!(
            d.blocks.iter().all(|b| b.text.len() < 100),
            "entity was expanded: {:?}",
            texts(&d)
        ),
        Err(e) => assert!(
            e.to_string().contains("entity") || e.to_string().contains("text node"),
            "{e}"
        ),
    }
}

#[test]
fn invalid_utf8_is_decoded_lossily_rather_than_failing() {
    let mut xml = br#"<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>ok "#.to_vec();
    xml.extend_from_slice(&[0xff, 0xfe]);
    xml.extend_from_slice(b"</w:t></w:r></w:p></w:body></w:document>");
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", &String::from_utf8_lossy(&xml))
        .build();
    let d = parse(&bytes);
    assert!(d.blocks[0].text.starts_with("ok"));
}

// ---------------------------------------------------------------------------
// End to end
// ---------------------------------------------------------------------------

#[test]
fn lints_a_docx_end_to_end() {
    let bytes = DocxBuilder::new()
        .para("This brief argues the point.")
        .para_with_footnote(
            "The series is wrong below.",
            "2",
            vec![
                testkit::italic("Doe v. Roe"),
                testkit::run(", 400 F.2d 100, 105 (7th Cir. 2005)."),
            ],
        )
        .build();
    let report = common::linter()
        .lint_bytes(&bytes, None, SourceFormat::Docx)
        .unwrap();
    let rules: Vec<&str> = report.diagnostics.iter().map(|d| d.rule.as_str()).collect();
    assert_eq!(rules, vec!["reporter-series-year"]);
    assert_eq!(report.diagnostics[0].location.block_label, "footnote 1");
    // .docx has no line numbers.
    assert_eq!(report.diagnostics[0].location.line, None);
}

/// Between two footnotes the distance an `Id.` travels is in notes. The body paragraphs
/// a reader of the document passes between them are not between the notes, and an
/// `Id.` in the note right after its antecedent's is the guide's own model (18.3).
#[test]
fn an_id_in_the_next_footnote_is_not_stale_however_much_text_lies_between() {
    let mut b = DocxBuilder::new().para_with_footnote(
        "The court affirmed.",
        "1",
        vec![
            testkit::italic("State v. Walters"),
            testkit::run(", 748 P.2d 777, 779 (Ariz. Ct. App. 1987)."),
        ],
    );
    for p in ["One.", "Two.", "Three.", "Four.", "Five.", "Six."] {
        b = b.para(p);
    }
    let bytes = b
        .para_with_footnote(
            "It said so again.",
            "2",
            vec![testkit::italic("Id."), testkit::run(" at 780.")],
        )
        .build();
    let report = common::linter()
        .lint_bytes(&bytes, None, SourceFormat::Docx)
        .unwrap();
    let rules: Vec<&str> = report.diagnostics.iter().map(|d| d.rule.as_str()).collect();
    assert!(!rules.contains(&"id-stale"), "{rules:?}");
}

#[test]
fn docx_typeface_rules_fire_only_on_docx() {
    let roman = DocxBuilder::new()
        .runs(vec![testkit::run("Roe v. Wade, 410 U.S. 113, 164 (1973).")])
        .build();
    let linter = common::linter();

    let report = linter.lint_bytes(&roman, None, SourceFormat::Docx).unwrap();
    let rules: Vec<&str> = report.diagnostics.iter().map(|d| d.rule.as_str()).collect();
    assert_eq!(rules, vec!["case-name-not-italic"]);

    // The same text as plain text says nothing about typeface.
    let report = linter
        .lint_str("Roe v. Wade, 410 U.S. 113, 164 (1973).", None)
        .unwrap();
    assert!(report.diagnostics.is_empty());
}

// ---------------------------------------------------------------------------
// WordprocessingML constructs that silently corrupt the text if mishandled.
// Each of these was a real defect; the hand-written XML is the reproduction.
// ---------------------------------------------------------------------------

fn from_body(body: &str) -> Document {
    let xml = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><w:body>{body}</w:body></w:document>"#
    );
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", &xml)
        .build();
    parse(&bytes)
}

#[test]
fn section_symbol_entered_as_a_symbol_font_character_is_read() {
    // Word writes § from the Symbol font as w:sym. Dropping it turns a correct
    // `42 U.S.C. § 1983` into an error-severity `section-symbol-missing`.
    let d = from_body(
        r#"<w:p><w:r><w:t xml:space="preserve">42 U.S.C. </w:t></w:r>
            <w:r><w:sym w:font="Symbol" w:char="F0A7"/></w:r>
            <w:r><w:t xml:space="preserve"> 1983</w:t></w:r></w:p>"#,
    );
    assert_eq!(texts(&d), vec!["42 U.S.C. \u{a7} 1983"]);

    let report = common::linter()
        .lint_bytes(
            &DocxBuilder::new()
                .without_document()
                .raw_file(
                    "word/document.xml",
                    &format!(
                        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}</w:body></w:document>"#,
                        r#"<w:p><w:r><w:t xml:space="preserve">42 U.S.C. </w:t></w:r><w:r><w:sym w:font="Symbol" w:char="F0A7"/></w:r><w:r><w:t xml:space="preserve"> 1983</w:t></w:r></w:p>"#
                    ),
                )
                .build(),
            None,
            SourceFormat::Docx,
        )
        .unwrap();
    let rules: Vec<&str> = report.diagnostics.iter().map(|d| d.rule.as_str()).collect();
    assert!(!rules.contains(&"section-symbol-missing"), "got {rules:?}");
}

#[test]
fn revision_history_formatting_is_not_applied() {
    // w:rPrChange records the formatting *before* a tracked formatting change. Reading it
    // as current makes a roman case name look italic and silences case-name-not-italic.
    let d = from_body(
        r#"<w:p><w:r><w:rPr><w:rPrChange w:id="1" w:author="a" w:date="2024-01-01T00:00:00Z"><w:rPr><w:i/></w:rPr></w:rPrChange></w:rPr><w:t>Roe v. Wade</w:t></w:r><w:r><w:t xml:space="preserve">, 410 U.S. 113 (1973).</w:t></w:r></w:p>"#,
    );
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::None);
}

#[test]
fn tab_stops_declared_in_paragraph_properties_are_not_characters() {
    let d = from_body(
        r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:t>Roe v. Wade</w:t></w:r></w:p>"#,
    );
    assert_eq!(texts(&d), vec!["Roe v. Wade"], "no leading space");
}

#[test]
fn a_tab_inside_a_run_is_still_a_space() {
    let d = from_body(r#"<w:p><w:r><w:t>a</w:t><w:tab/><w:t>b</w:t></w:r></w:p>"#);
    assert_eq!(texts(&d), vec!["a b"]);
}

#[test]
fn a_text_box_does_not_split_the_paragraph_it_sits_in() {
    // The paragraphs inside w:txbxContent would otherwise be flushed as if they ended the
    // enclosing paragraph, splicing the box's words into the middle of the prose.
    let d = from_body(
        r#"<w:p><w:r><w:t xml:space="preserve">The panel held in </w:t></w:r>
            <w:r><w:pict><v:shape xmlns:v="urn:v"><w:txbxContent><w:p><w:r><w:t>SIDEBAR</w:t></w:r></w:p></w:txbxContent></v:shape></w:pict></w:r>
            <w:r><w:t xml:space="preserve">Roe v. Wade, 410 U.S. 113 (1973).</w:t></w:r></w:p>"#,
    );
    assert_eq!(
        texts(&d),
        vec!["The panel held in Roe v. Wade, 410 U.S. 113 (1973)."]
    );
}

#[test]
fn a_nested_table_restores_the_outer_position() {
    let d = from_body(
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>outer1</w:t></w:r></w:p>
             <w:tbl><w:tr><w:tc><w:p><w:r><w:t>inner</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
           </w:tc><w:tc><w:p><w:r><w:t>outer2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    );
    let labels: Vec<String> = d.blocks.iter().map(|b| b.kind.label()).collect();
    assert_eq!(texts(&d), vec!["outer1", "inner", "outer2"]);
    assert_eq!(labels[0], "table cell r1c1");
    assert_eq!(labels[2], "table cell r1c2", "got {labels:?}");
}

#[test]
fn cdata_inside_a_text_node_is_read() {
    let d = from_body(r#"<w:p><w:r><w:t><![CDATA[Roe v. Wade]]></w:t></w:r></w:p>"#);
    assert_eq!(texts(&d), vec!["Roe v. Wade"]);
}

#[test]
fn a_self_closing_footnote_does_not_swallow_the_next_one() {
    let xml = r#"<?xml version="1.0"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
        <w:footnote w:id="2"/>
        <w:footnote w:id="3"><w:p><w:r><w:t>Roe v. Wade, 410 U.S. 113 (1973).</w:t></w:r></w:p></w:footnote>
      </w:footnotes>"#;
    let body = r#"<w:p><w:r><w:t>Text.</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r><w:r><w:footnoteReference w:id="3"/></w:r></w:p>"#;
    let doc_xml = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    );
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", &doc_xml)
        .raw_file("word/footnotes.xml", xml)
        .build();
    let d = parse(&bytes);
    assert_eq!(
        texts(&d),
        vec!["Text.", "Roe v. Wade, 410 U.S. 113 (1973)."]
    );
    // The empty note is still footnote 1 as the reader counts; this one is footnote 2.
    assert!(matches!(&d.blocks[1].kind, BlockKind::Footnote { number } if number == "2"));
}

// ---------------------------------------------------------------------------
// Constructs that lost, duplicated or misread text.
// ---------------------------------------------------------------------------

#[test]
fn namespace_prefix_other_than_w_is_read() {
    let xml = r#"<?xml version="1.0"?><ns0:document xmlns:ns0="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><ns0:body><ns0:p><ns0:r><ns0:rPr><ns0:i/></ns0:rPr><ns0:t>Roe v. Wade</ns0:t></ns0:r><ns0:r><ns0:t xml:space="preserve">, 410 U.S. 113 (1973).</ns0:t></ns0:r></ns0:p></ns0:body></ns0:document>"#;
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", xml)
        .build();
    let d = parse(&bytes);
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113 (1973)."]);
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::All);
}

#[test]
fn default_namespace_is_read() {
    let xml = r#"<?xml version="1.0"?><document xmlns="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><body><p><r><t>Roe v. Wade, 410 U.S. 113 (1973).</t></r></p></body></document>"#;
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", xml)
        .build();
    assert_eq!(
        texts(&parse(&bytes)),
        vec!["Roe v. Wade, 410 U.S. 113 (1973)."]
    );
}

#[test]
fn a_document_with_markup_but_no_text_is_not_silently_clean() {
    let xml = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{}</w:body></w:document>"#,
        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr></w:p>".repeat(20)
    );
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", &xml)
        .build();
    let d = parse(&bytes);
    assert!(d.blocks.is_empty());
    assert!(
        d.warnings.iter().any(|w| w.contains("no readable text")),
        "{:?}",
        d.warnings
    );
}

#[test]
fn utf16_document_part_is_read() {
    let xml = r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Roe v. Wade, 410 U.S. 113 (1973).</w:t></w:r></w:p></w:body></w:document>"#;
    let mut le = vec![0xffu8, 0xfe];
    for u in xml.encode_utf16() {
        le.extend_from_slice(&u.to_le_bytes());
    }
    let mut buf = Vec::new();
    {
        use std::io::Write;
        let mut zw = ZipWriter::new(Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        zw.start_file("word/document.xml", opts).unwrap();
        zw.write_all(&le).unwrap();
        zw.finish().unwrap();
    }
    assert_eq!(
        texts(&parse(&buf)),
        vec!["Roe v. Wade, 410 U.S. 113 (1973)."]
    );
}

#[test]
fn void_elements_in_open_close_form_are_honoured() {
    let d = from_body(
        r#"<w:p><w:r><w:t>See</w:t><w:br></w:br><w:t>42 U.S.C. </w:t><w:sym w:font="Symbol" w:char="F0A7"></w:sym><w:t xml:space="preserve"> 1983</w:t></w:r></w:p>"#,
    );
    assert_eq!(texts(&d), vec!["See 42 U.S.C. \u{a7} 1983"]);
}

#[test]
fn a_footnote_reference_inside_a_deletion_goes_with_the_deletion() {
    let body = r#"<w:p><w:r><w:t>Text.</w:t></w:r><w:del w:id="5" w:author="a" w:date="2020-01-01T00:00:00Z"><w:r><w:footnoteReference w:id="2"/></w:r></w:del><w:r><w:footnoteReference w:id="3"/></w:r></w:p>"#;
    let notes = r#"<?xml version="1.0"?><w:footnotes xmlns:w="x"><w:footnote w:id="2"><w:p><w:r><w:t>Deleted note.</w:t></w:r></w:p></w:footnote><w:footnote w:id="3"><w:p><w:r><w:t>Kept note.</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let doc_xml = format!(
        r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#
    );
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file("word/document.xml", &doc_xml)
        .raw_file("word/footnotes.xml", notes)
        .build();
    let d = parse(&bytes);
    // Accepted: the deleted reference is gone, and its note goes with it rather than
    // trailing the document as an "unreferenced" note; the kept note is footnote 1.
    assert_eq!(texts(&d), vec!["Text.", "Kept note."]);
    assert_eq!(d.blocks[1].kind.label(), "footnote 1");

    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    let d = parse_with(&bytes, &opts);
    assert_eq!(texts(&d), vec!["Text.", "Deleted note.", "Kept note."]);
}

#[test]
fn tracked_moves_are_read_once_in_either_mode() {
    let body = r#"<w:p><w:moveFrom w:id="3" w:author="a" w:date="2020-01-01T00:00:00Z"><w:r><w:delText>Doe v. Roe, 400 F.3d 100, 105 (2d Cir. 2005).</w:delText></w:r></w:moveFrom></w:p><w:p><w:moveTo w:id="4" w:author="a" w:date="2020-01-01T00:00:00Z"><w:r><w:t>Doe v. Roe, 400 F.3d 100, 105 (2d Cir. 2005).</w:t></w:r></w:moveTo></w:p>"#;
    let d = from_body(body);
    assert_eq!(
        texts(&d).len(),
        1,
        "accepted: destination only, got {:?}",
        texts(&d)
    );
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file(
            "word/document.xml",
            &format!(r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#),
        )
        .build();
    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    let d = parse_with(&bytes, &opts);
    assert_eq!(
        texts(&d).len(),
        1,
        "rejected: origin only, got {:?}",
        texts(&d)
    );
}

#[test]
fn hidden_text_is_not_read() {
    let d = from_body(
        r#"<w:p><w:r><w:t xml:space="preserve">Roe v. Wade, 410 U.S. 113, </w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t xml:space="preserve">[CHECK PIN] </w:t></w:r><w:r><w:t>164 (1973).</w:t></w:r></w:p><w:p><w:r><w:rPr><w:vanish/></w:rPr><w:t>Hidden: Doe v. Roe, 400 F.3d 100 (S.D.N.Y. 2005).</w:t></w:r></w:p>"#,
    );
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113, 164 (1973)."]);
}

#[test]
fn a_style_revision_does_not_override_the_current_style() {
    let styles = r#"<?xml version="1.0"?><w:styles xmlns:w="x"><w:style w:type="character" w:styleId="Changed"><w:rPr><w:i/><w:rPrChange w:id="9" w:author="a" w:date="2020-01-01T00:00:00Z"><w:rPr><w:i w:val="0"/></w:rPr></w:rPrChange></w:rPr></w:style></w:styles>"#;
    let body = r#"<w:p><w:r><w:rPr><w:rStyle w:val="Changed"/></w:rPr><w:t>Roe v. Wade</w:t></w:r><w:r><w:t xml:space="preserve">, 410 U.S. 113 (1973).</w:t></w:r></w:p>"#;
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file(
            "word/document.xml",
            &format!(r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#),
        )
        .raw_file("word/styles.xml", styles)
        .build();
    let d = parse(&bytes);
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::All);
}

#[test]
fn a_note_cited_from_a_note_follows_it_immediately() {
    let body = r#"<w:p><w:r><w:t>Held.</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p><w:p><w:r><w:t>Filler one.</w:t></w:r></w:p><w:p><w:r><w:t>Filler two.</w:t></w:r></w:p><w:p><w:r><w:t>Last.</w:t></w:r><w:r><w:footnoteReference w:id="4"/></w:r></w:p>"#;
    let notes = r#"<?xml version="1.0"?><w:footnotes xmlns:w="x"><w:footnote w:id="2"><w:p><w:r><w:t>Roe v. Wade, 410 U.S. 113, 164 (1973).</w:t></w:r><w:r><w:footnoteReference w:id="3"/></w:r></w:p></w:footnote><w:footnote w:id="3"><w:p><w:r><w:t>Id. at 165.</w:t></w:r></w:p></w:footnote><w:footnote w:id="4"><w:p><w:r><w:t>Fourth.</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file(
            "word/document.xml",
            &format!(r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#),
        )
        .raw_file("word/footnotes.xml", notes)
        .build();
    let d = parse(&bytes);
    assert_eq!(
        texts(&d),
        vec![
            "Held.",
            "Roe v. Wade, 410 U.S. 113, 164 (1973).",
            "Id. at 165.",
            "Filler one.",
            "Filler two.",
            "Last.",
            "Fourth.",
        ]
    );
    let labels: Vec<String> = d.blocks.iter().map(|b| b.kind.label()).collect();
    assert_eq!(labels[1], "footnote 1");
    assert_eq!(labels[2], "footnote 2");
    assert_eq!(labels[6], "footnote 3");
}

#[test]
fn footnotes_are_numbered_by_reference_order_not_file_id() {
    let body = r#"<w:p><w:r><w:t>First.</w:t></w:r><w:r><w:footnoteReference w:id="5"/></w:r></w:p><w:p><w:r><w:t>Second.</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p>"#;
    let notes = r#"<?xml version="1.0"?><w:footnotes xmlns:w="x"><w:footnote w:id="2"><w:p><w:r><w:t>Note with id 2.</w:t></w:r></w:p></w:footnote><w:footnote w:id="5"><w:p><w:r><w:t>Note with id 5.</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let bytes = DocxBuilder::new()
        .without_document()
        .raw_file(
            "word/document.xml",
            &format!(r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>{body}</w:body></w:document>"#),
        )
        .raw_file("word/footnotes.xml", notes)
        .build();
    let d = parse(&bytes);
    assert_eq!(
        texts(&d),
        vec!["First.", "Note with id 5.", "Second.", "Note with id 2."]
    );
    assert_eq!(d.blocks[1].kind.label(), "footnote 1");
    assert_eq!(d.blocks[3].kind.label(), "footnote 2");
}

// ---------------------------------------------------------------------------
// Parts, styles and footnotes assembled by hand.
// ---------------------------------------------------------------------------

fn with_parts(body: &str, footnotes: Option<&str>, styles: Option<&str>) -> Vec<u8> {
    let mut b = DocxBuilder::new().without_document().raw_file(
        "word/document.xml",
        &format!(
            r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
        ),
    );
    if let Some(f) = footnotes {
        b = b.raw_file("word/footnotes.xml", f);
    }
    if let Some(s) = styles {
        b = b.raw_file("word/styles.xml", s);
    }
    b.build()
}

#[test]
fn footnotes_with_single_quoted_attributes_and_comments_are_read() {
    let notes = "<w:footnotes xmlns:w='x'><!-- <w:footnote w:id=\"9\"> --><w:footnote w:type='separator' w:id='-1'><w:p/></w:footnote><w:footnote\n\tw:id = '1'><w:p><w:r><w:t>Roe v. Wade, 410 U.S. 113, 164 (1973).</w:t></w:r></w:p></w:footnote></w:footnotes>";
    let body =
        r#"<w:p><w:r><w:t>Held.</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#;
    let d = parse(&with_parts(body, Some(notes), None));
    assert_eq!(
        texts(&d),
        vec!["Held.", "Roe v. Wade, 410 U.S. 113, 164 (1973)."]
    );
    assert_eq!(d.blocks[1].kind.label(), "footnote 1");
}

#[test]
fn hidden_text_applied_through_a_style_is_not_read() {
    let styles = r#"<?xml version="1.0"?><w:styles xmlns:w="x"><w:style w:type="character" w:styleId="HiddenChar"><w:rPr><w:vanish/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="HiddenPara"><w:rPr><w:vanish/></w:rPr></w:style></w:styles>"#;
    let body = r#"<w:p><w:r><w:t xml:space="preserve">Roe v. Wade, 410 U.S. 113, 164 (1973). </w:t></w:r><w:r><w:rPr><w:rStyle w:val="HiddenChar"/></w:rPr><w:t>[HIDDEN NOTE: Doe v. Roe, 400 F.3d 100 (S.D.N.Y. 2005).]</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="HiddenPara"/></w:pPr><w:r><w:t>Hidden paragraph: Doe v. Roe, 400 F.3d 100 (S.D.N.Y. 2005).</w:t></w:r></w:p>"#;
    let d = parse(&with_parts(body, None, Some(styles)));
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113, 164 (1973). "]);
}

#[test]
fn a_deleted_paragraph_mark_joins_the_paragraphs_when_accepted() {
    let body = r#"<w:p><w:pPr><w:rPr><w:del w:id="1" w:author="a" w:date="2020-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t xml:space="preserve">Roe v. Wade, 410 U.S. </w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">113, 164 (1973).</w:t></w:r></w:p>"#;
    let d = parse(&with_parts(body, None, None));
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113, 164 (1973)."]);
    // Rejected, the mark stays and so do the two paragraphs.
    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    let d = parse_with(&with_parts(body, None, None), &opts);
    assert_eq!(d.blocks.len(), 2);
}

#[test]
fn an_inserted_paragraph_mark_joins_the_paragraphs_when_rejected() {
    let body = r#"<w:p><w:pPr><w:rPr><w:ins w:id="1" w:author="a" w:date="2020-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t xml:space="preserve">Roe v. Wade, 410 U.S. </w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">113, 164 (1973).</w:t></w:r></w:p>"#;
    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    let d = parse_with(&with_parts(body, None, None), &opts);
    assert_eq!(texts(&d), vec!["Roe v. Wade, 410 U.S. 113, 164 (1973)."]);
    assert_eq!(parse(&with_parts(body, None, None)).blocks.len(), 2);
}

#[test]
fn a_deleted_table_row_or_cell_is_not_read_when_accepted() {
    let body = r#"<w:tbl><w:tr><w:trPr><w:del w:id="1" w:author="a" w:date="2020-01-01T00:00:00Z"/></w:trPr><w:tc><w:p><w:r><w:t>Deleted row: Doe v. Roe, 400 F.3d 100 (S.D.N.Y. 2005).</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:cellDel w:id="2" w:author="a" w:date="2020-01-01T00:00:00Z"/></w:tcPr><w:p><w:r><w:t>Deleted cell.</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Kept cell.</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let d = parse(&with_parts(body, None, None));
    assert_eq!(texts(&d), vec!["Kept cell."]);
    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    let d = parse_with(&with_parts(body, None, None), &opts);
    assert_eq!(
        d.blocks.len(),
        3,
        "rejected: everything stays, got {:?}",
        texts(&d)
    );
}

#[test]
fn a_note_whose_only_reference_was_deleted_is_not_linted() {
    let body = r#"<w:p><w:r><w:t>Kept text.</w:t></w:r><w:del w:id="5" w:author="a" w:date="2020-01-01T00:00:00Z"><w:r><w:delText>deleted sentence.</w:delText></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:del></w:p>"#;
    let notes = r#"<?xml version="1.0"?><w:footnotes xmlns:w="x"><w:footnote w:id="1"><w:p><w:r><w:t>Doe v. Roe, 400 F.3d 100, 105 (S.D.N.Y. 2005).</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let d = parse(&with_parts(body, Some(notes), None));
    assert_eq!(
        texts(&d),
        vec!["Kept text."],
        "the deleted note must not trail the document"
    );
    let opts = DocxOptions {
        tracked_changes: TrackedChanges::Reject,
        ..Default::default()
    };
    let d = parse_with(&with_parts(body, Some(notes), None), &opts);
    assert_eq!(d.blocks.len(), 2);
    assert_eq!(d.blocks[1].kind.label(), "footnote 1");
}

#[test]
fn an_alignment_tab_is_a_space() {
    let d = from_body(
        r#"<w:p><w:r><w:t>Id.</w:t><w:ptab w:relativeTo="margin" w:alignment="left" w:leader="none"/><w:t>at 450.</w:t></w:r></w:p>"#,
    );
    assert_eq!(texts(&d), vec!["Id. at 450."]);
}

#[test]
fn italic_character_style_inside_an_italic_paragraph_style_is_upright() {
    // Toggle properties combine by exclusive or (ECMA-376 §17.7.3): Word's Emphasis style
    // inside an italic paragraph prints roman, so the case name here is NOT italicised.
    let styles = r#"<?xml version="1.0"?><w:styles xmlns:w="x"><w:style w:type="paragraph" w:styleId="Quote"><w:rPr><w:i/></w:rPr></w:style><w:style w:type="character" w:styleId="Emphasis"><w:rPr><w:i/></w:rPr></w:style></w:styles>"#;
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Quote"/></w:pPr><w:r><w:rPr><w:rStyle w:val="Emphasis"/></w:rPr><w:t xml:space="preserve">Roe v. Wade</w:t></w:r><w:r><w:t xml:space="preserve">, 410 U.S. 113, 164 (1973).</w:t></w:r></w:p>"#;
    let d = parse(&with_parts(body, None, Some(styles)));
    assert_eq!(d.blocks[0].emphasis(0..11), Emphasis::None);
    assert_eq!(
        d.blocks[0].emphasis(13..25),
        Emphasis::All,
        "the rest of the paragraph is italic"
    );
}
