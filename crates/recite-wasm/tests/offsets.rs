//! Every offset in the wire format is in UTF-16 code units.
//!
//! The page splices with `String.prototype.slice`, which counts UTF-16 code units; Rust
//! hands out byte offsets, and legal prose is full of characters where the two disagree —
//! `§` is two bytes and one unit, a curly quotation mark or an em dash three bytes and
//! one. A citation carrying any of them is spliced at the wrong place if a single field
//! escapes the conversion, and the result is not a visible error: `42 U.S.C. §1983`
//! becomes `42 U.S.C. § 983`, a different statute, written silently into the file the
//! writer downloads.
//!
//! `CitationOut.start/end` and the finding spans were converted from the beginning.
//! `CorrectionOut.edits` and `.choices` were not, and nothing caught it, because the
//! offsets only disagree once a multi-byte character is present. These tests put one
//! there on purpose.

use std::cmp::Reverse;

use serde_json::Value;

fn report(text: &str) -> Value {
    let json = recite_wasm::lint(text.as_bytes(), "brief.txt", "", 2026, "[]")
        .unwrap_or_else(|_| panic!("lint failed for {text:?}"));
    serde_json::from_str(&json).expect("the report is JSON")
}

/// `original.slice(start, end)`, exactly as the browser would do it.
fn utf16_slice(text: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(&units[start.min(units.len())..end.min(units.len())])
        .expect("a slice on code-unit boundaries")
}

/// What `applyEdits` in public/assets/walkthrough.js does: splice right to left.
fn apply_utf16(original: &str, edits: &[(usize, usize, String)]) -> String {
    let mut ordered: Vec<&(usize, usize, String)> = edits.iter().collect();
    ordered.sort_by_key(|e| Reverse(e.0));
    let mut out = original.to_string();
    for (start, end, replacement) in ordered {
        out = format!(
            "{}{replacement}{}",
            utf16_slice(&out, 0, *start),
            utf16_slice(&out, *end, usize::MAX),
        );
    }
    out
}

fn edits_of(correction: &Value) -> Vec<(usize, usize, String)> {
    correction["edits"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|e| {
            (
                e["start"].as_u64().expect("an edit's start") as usize,
                e["end"].as_u64().expect("an edit's end") as usize,
                e["replacement"]
                    .as_str()
                    .expect("an edit's replacement")
                    .to_string(),
            )
        })
        .collect()
}

/// Documents whose citations carry a character that is more than one byte.
const MULTIBYTE: &[&str] = &[
    "See 42 U.S.C. §1983 (1994) for the rule.",
    "See Smith v. Jones Company et al., 12 F.3d 1, 4-19 (2d. Cir. 1990) — and § 2 besides.",
    "In O’Brien v. Ünited States Steel Company, 123 F.3rd 456 (2d Cir. 1920), the ‘orbit’ widened.",
    "Citing Müller v. Böhm Company et al., 248 N.Y. 339, 341 (1928); see also §1983.",
];

#[test]
fn an_edit_splices_where_it_says_it_does() {
    for sample in MULTIBYTE {
        let report = report(sample);
        for correction in report["corrections"].as_array().expect("corrections") {
            let Some(corrected) = correction["corrected"].as_str() else {
                continue;
            };
            let original = correction["original"].as_str().expect("original");
            assert_eq!(
                apply_utf16(original, &edits_of(correction)),
                corrected,
                "splicing the edits of {original:?} must rebuild the corrected text, in {sample:?}",
            );
        }
    }
}

#[test]
fn a_choice_points_at_the_text_it_quotes() {
    for sample in MULTIBYTE {
        let report = report(sample);
        for correction in report["corrections"].as_array().expect("corrections") {
            let original = correction["original"].as_str().expect("original");
            for choice in correction["choices"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                let start = choice["start"].as_u64().unwrap() as usize;
                let end = choice["end"].as_u64().unwrap() as usize;
                assert_eq!(
                    utf16_slice(original, start, end),
                    choice["was"].as_str().unwrap(),
                    "a contested span must cover the text it quotes, in {sample:?}",
                );
            }
        }
    }
}

/// The case from the review, spelled out: one section symbol, one edit, one unit of
/// difference between the two coordinate systems.
#[test]
fn a_section_symbol_does_not_shift_the_edit_after_it() {
    let report = report("See 42 U.S.C. §1983 (1994) for the rule.");
    let correction = &report["corrections"].as_array().expect("corrections")[0];
    assert_eq!(correction["original"], "42 U.S.C. §1983 (1994)");

    let edits = edits_of(correction);
    assert_eq!(edits.len(), 1, "one rule, one edit");
    let (start, end, replacement) = &edits[0];
    assert_eq!(replacement, "§ ");
    // Byte offsets would say 10..12 here: `§` is two bytes and one UTF-16 code unit, and
    // the difference is the `1` of `1983`.
    assert_eq!((*start, *end), (10, 11));
    assert_eq!(utf16_slice("42 U.S.C. §1983 (1994)", *start, *end), "§");
}

/// The swap to a parallel reporter filters corrections by whether they fall inside
/// `tripleStart..tripleEnd`, so those two and the edits have to be counted the same way.
#[test]
fn the_reporter_triple_is_measured_like_the_edits() {
    let report = report("In O’Brien v. Ünited States Steel Company, 123 F.3rd 456 (2d Cir. 1920), the ‘orbit’ widened.");
    let citations = report["citations"].as_array().expect("citations");
    for correction in report["corrections"].as_array().expect("corrections") {
        let citation = &citations[correction["citation"].as_u64().unwrap() as usize];
        let (Some(start), Some(end)) = (
            citation["tripleStart"].as_u64(),
            citation["tripleEnd"].as_u64(),
        ) else {
            continue;
        };
        let original = correction["original"].as_str().expect("original");
        let triple = utf16_slice(original, start as usize, end as usize);
        assert!(
            triple.split_whitespace().count() == 3,
            "`volume reporter page` should be three words, got {triple:?}",
        );
    }
}

/// The page's "accept all": every correction's edits, moved from the citation's
/// coordinates to the block's, as `rebuildEdits` in walkthrough.js moves them.
fn accept_all(report: &Value) -> Vec<(usize, usize, usize, String)> {
    let citations = report["citations"].as_array().expect("citations");
    let mut edits = Vec::new();
    for correction in report["corrections"].as_array().expect("corrections") {
        let c = &citations[correction["citation"]
            .as_u64()
            .expect("a correction's citation") as usize];
        let (block, start) = (
            c["block"].as_u64().expect("a citation's block") as usize,
            c["start"].as_u64().expect("a citation's start") as usize,
        );
        for (s, e, text) in edits_of(correction) {
            edits.push((block, start + s, start + e, text));
        }
    }
    edits
}

/// The `wasm_lint` fuzz target's crashes, minimised: a citation with another inside its
/// parenthetical. Each had a correction, planned on its own, and the outer one rewrote the
/// whole of its span, the inner one included; accepting both was refused with "two edits
/// cover the same text". Corrections are planned a chain at a time now, so no two claim the
/// same text and every one of them can be accepted.
#[test]
fn every_correction_of_a_nested_citation_can_be_accepted() {
    for text in [
        "10 US1(197)4d,10 U.S. 3(1 U.S. 4)",
        "10 US3(193)3d,10 U.S. 1(1 US)3",
        "0 US1(973)3d,0 U.S. 8(1 US)8",
        "10 US6(173)e1,10 U.S. 1(Id)",
    ] {
        let edits = accept_all(&report(text));
        for (i, a) in edits.iter().enumerate() {
            for b in &edits[i + 1..] {
                assert!(
                    a.0 != b.0 || a.2 <= b.1 || b.2 <= a.1,
                    "two corrections claim the same text in {text:?}: {a:?} and {b:?}"
                );
            }
        }
        let json: Vec<Value> = edits
            .iter()
            .map(|(block, start, end, text)| {
                serde_json::json!({ "block": block, "start": start, "end": end, "text": text })
            })
            .collect();
        recite_wasm::rewrite(
            text.as_bytes(),
            "brief.txt",
            &Value::Array(json).to_string(),
        )
        .unwrap_or_else(|_| panic!("accepting every correction in {text:?} was refused"));
    }
}

/// The `reading` fuzz target's crashes, minimised: a deletion at a citation's first word.
/// It closed up with the space in front of the citation, which has no offset in the
/// citation's coordinates, so the edit the page was sent left the space alone and the
/// `corrected` text beside it did not; and that text was cut one character short. A
/// deletion now closes up only inside its own citation.
#[test]
fn a_deletion_at_a_citations_first_word_splices_to_its_correction() {
    for text in [" The ,C v a,4 US1", "of et al,7 A. 7"] {
        let reading = serde_json::json!({ "blocks": [{ "page": 1, "text": text, "spans": [] }] });
        let json = recite_wasm::lint_document(&reading.to_string(), "brief.pdf", "", 2026, "[]")
            .unwrap_or_else(|_| panic!("lint failed for {text:?}"));
        let report: Value = serde_json::from_str(&json).expect("the report is JSON");
        let corrections = report["corrections"].as_array().expect("corrections");
        assert!(
            !corrections.is_empty(),
            "the case needs a correction, in {text:?}"
        );
        for correction in corrections {
            let original = correction["original"].as_str().expect("original");
            if let Some(corrected) = correction["corrected"].as_str() {
                assert_eq!(
                    apply_utf16(original, &edits_of(correction)),
                    corrected,
                    "splicing the edits of {original:?} must rebuild the corrected text, in {text:?}",
                );
            }
        }
    }
}
