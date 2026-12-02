//! The entry point: a PDF in, a [`Reading`] out.

use lopdf::Document as Pdf;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use crate::thresholds::{COLUMN_MIN_LINES, COLUMN_PAGES};
use crate::{blocks, columns, content, furniture};

// `Reading` is `recite-reading`'s, shared with the module that reads it back.
use recite_reading::Reading;

/// Read `bytes` as a PDF. The answer is JSON; `recite-wasm` builds a document from it.
///
/// An error continues the file's name rather than standing on its own — "…is
/// password-protected" — because that is how the page puts it in front of somebody.
///
/// # Errors
///
/// When [`parse`] refuses the file, with its sentence as the message.
#[wasm_bindgen]
pub fn read(bytes: &[u8]) -> Result<String, JsError> {
    let reading = parse(bytes).map_err(|e| JsError::new(&e))?;
    serde_json::to_string(&reading).map_err(|e| JsError::new(&e.to_string()))
}

/// [`read`], before it becomes JSON for the page: the reading, or why there is none.
///
/// Public for a host that is not a page. Off `wasm32` every `JsError` is a call into
/// JavaScript that panics, so [`read`] cannot report a bad file anywhere else, and a
/// fuzzer — whose inputs are almost all bad files — has to come in here instead.
///
/// # Errors
///
/// When the bytes are not a PDF `lopdf` can load, or are encrypted under a password
/// other than the empty one. A page that will not decode is a warning in the reading,
/// not an error.
pub fn parse(bytes: &[u8]) -> Result<Reading, String> {
    // An empty user password is tried before this gives up, which is what "encrypted"
    // means for most of the PDFs a court produces: restricted, not locked.
    let pdf = Pdf::load_mem(bytes).map_err(|e| match e {
        lopdf::Error::InvalidPassword => {
            "is password-protected; recite cannot open it without the password".to_string()
        }
        e => format!("could not be read as a PDF: {e}"),
    })?;

    let mut warnings = Vec::new();
    let mut pages = Vec::new();
    for (number, id) in pdf.get_pages() {
        match content::read_page(&pdf, id, number) {
            Ok(page) => pages.push(page),
            Err(e) => warnings.push(format!("page {number} could not be read: {e}")),
        }
    }

    if pages.is_empty() {
        warnings.push("this PDF has no pages in it.".to_string());
    } else if pages.iter().all(|p| p.lines.is_empty()) {
        warnings.push(
            "no text layer: this PDF holds page images rather than text, so there is \
             nothing here for recite to read. Run it through OCR first."
                .to_string(),
        );
    }

    furniture::drop_furniture(&mut pages);

    // Columns, which this reader does not separate. Counted after the furniture goes:
    // a running header spans the measure and would look like a line crossing a gutter.
    let columned = pages.iter().filter(|p| columns::is_columned(p)).count();
    let judged = pages
        .iter()
        .filter(|p| p.lines.len() >= COLUMN_MIN_LINES)
        .count();
    if judged > 0 && columned as f64 > COLUMN_PAGES * judged as f64 {
        let (subject, those, them) = if columned == 1 {
            ("1 page is".to_string(), "that page", "it")
        } else {
            (format!("{columned} pages are"), "those pages", "them")
        };
        warnings.push(format!(
            "{subject} set in columns, which this reader does not separate: it reads \
             every line straight across the gutter, so the paragraphs it reports from \
             {those} run the columns together. Nothing found on {them} can be relied \
             on — read {those} against the PDF itself."
        ));
    }

    let body = blocks::body_size(&pages);

    Ok(Reading {
        warnings,
        blocks: blocks::assemble(&pages, body),
    })
}

#[cfg(test)]
mod tests {
    use recite_reading::{Emphasis, ReadBlock};

    use super::*;

    /// A PDF, written out here rather than checked in — for the reason recite's own
    /// `.docx` fixtures are built programmatically: what is in the file, down to which
    /// run is italic and where on the page it sits, is the whole substance of the test.
    fn pdf(pages: &[(&str, i64)]) -> Vec<u8> {
        let kids: String = (0..pages.len())
            .map(|i| format!("{} 0 R ", 6 + i * 2))
            .collect();
        let mut objs: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes(),
        ];
        for base in ["Times-Roman", "Times-Italic", "Times-Bold"] {
            objs.push(
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{base} \
                         /Encoding /WinAnsiEncoding >>"
                )
                .into_bytes(),
            );
        }
        for (i, (content, rotate)) in pages.iter().enumerate() {
            objs.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate {rotate} \
                     /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> \
                     /Contents {} 0 R >>",
                    7 + i * 2
                )
                .into_bytes(),
            );
            let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
            stream.extend_from_slice(content.as_bytes());
            stream.extend_from_slice(b"\nendstream");
            objs.push(stream);
        }

        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes(),
        );
        for off in &offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    /// `BT … Td (text) Tj ET`, at a point, in a font, at a size.
    fn at(x: f64, y: f64, size: f64, font: &str, text: &str) -> String {
        format!("BT /{font} {size} Tf {x} {y} Td ({text}) Tj ET\n")
    }

    fn read(pages: &[(&str, i64)]) -> Reading {
        parse(&pdf(pages)).expect("reads")
    }

    fn texts(reading: &Reading) -> Vec<String> {
        reading.blocks.iter().map(|b| b.text.clone()).collect()
    }

    /// The emphasised stretches of a block, as the typeface rules will see them: ALWD
    /// takes italics and underlining as the same instruction.
    fn emphasised(block: &ReadBlock) -> Vec<&str> {
        block
            .spans
            .iter()
            .filter(|&&(_, _, flags)| flags & (Emphasis::ITALIC | Emphasis::UNDERLINE) != 0)
            .map(|&(start, end, _)| &block.text[start..end])
            .collect()
    }

    #[test]
    fn reads_a_line_and_the_italics_in_it() {
        let page = format!(
            "{}{}{}",
            at(90.0, 700.0, 12.0, "F1", "See "),
            at(110.0, 700.0, 12.0, "F2", "Roe v. Wade"),
            at(170.0, 700.0, 12.0, "F1", ", 410 U.S. 113 (1973)."),
        );
        let reading = read(&[(&page, 0)]);
        assert_eq!(texts(&reading), ["See Roe v. Wade, 410 U.S. 113 (1973)."]);
        assert_eq!(emphasised(&reading.blocks[0]), ["Roe v. Wade"]);
        assert_eq!(reading.blocks[0].page, 1);
    }

    #[test]
    fn a_gap_between_runs_is_a_space_and_a_join_is_not() {
        // Times at 12 pt with no `/Widths` advances 6 pt a glyph here, so "Roe" ends at
        // 108: the second run continues it and the third starts a word away.
        let page = format!(
            "{}{}{}",
            at(90.0, 700.0, 12.0, "F1", "Roe"),
            at(108.0, 700.0, 12.0, "F1", "buck"),
            at(160.0, 700.0, 12.0, "F1", "said"),
        );
        assert_eq!(texts(&read(&[(&page, 0)])), ["Roebuck said"]);
    }

    #[test]
    fn a_superscript_marker_is_not_part_of_the_sentence() {
        let page = at(90.0, 700.0, 12.0, "F1", "resolved by the panel.")
            + &at(222.0, 704.0, 7.0, "F1", "12");
        assert_eq!(texts(&read(&[(&page, 0)])), ["resolved by the panel."]);
    }

    #[test]
    fn small_type_at_the_foot_of_the_page_is_a_footnote() {
        let page = format!(
            "{}{}{}{}{}",
            at(
                90.0,
                700.0,
                12.0,
                "F1",
                "The claim is time-barred by the statute",
            ),
            at(
                90.0,
                676.0,
                12.0,
                "F1",
                "of limitations, and no tolling doctrine",
            ),
            at(90.0, 652.0, 12.0, "F1", "reaches it."),
            at(90.0, 130.0, 8.0, "F1", "7"),
            at(
                96.0,
                128.0,
                10.0,
                "F1",
                "See Holland v. Florida, 560 U.S. 631 (2010).",
            ),
        );
        let reading = read(&[(&page, 0)]);
        assert_eq!(
            reading
                .blocks
                .iter()
                .map(|b| b.note.clone())
                .collect::<Vec<_>>(),
            [None, Some("7".to_string())]
        );
        assert_eq!(
            reading.blocks[1].text,
            "See Holland v. Florida, 560 U.S. 631 (2010)."
        );
    }

    #[test]
    fn a_running_header_and_a_page_number_are_furniture() {
        let body = |n: &str| {
            format!(
                "{}{}{}{}",
                at(
                    90.0,
                    750.0,
                    9.0,
                    "F1",
                    "Case 1:24-cv-00817   Document 42   Page 3 of 9",
                ),
                at(
                    90.0,
                    600.0,
                    12.0,
                    "F1",
                    "A line reaching the right-hand margin,",
                ),
                at(90.0, 576.0, 12.0, "F1", n),
                at(300.0, 60.0, 10.0, "F1", "4"),
            )
        };
        let (a, b, c) = (body("first."), body("second."), body("third."));
        assert_eq!(
            texts(&read(&[(&a, 0), (&b, 0), (&c, 0)])),
            [
                "A line reaching the right-hand margin, first.",
                "A line reaching the right-hand margin, second.",
                "A line reaching the right-hand margin, third.",
            ]
        );
    }

    /// The year at the end of a citation, alone on the last line of a footnote, is not
    /// a page number — position is what separates them.
    #[test]
    fn a_year_on_the_last_line_survives() {
        let page = format!(
            "{}{}{}",
            at(90.0, 700.0, 12.0, "F1", "The claim is time-barred."),
            at(
                90.0,
                140.0,
                10.0,
                "F1",
                "7 See Holland v. Florida, 560 U.S. 631,",
            ),
            at(90.0, 128.0, 10.0, "F1", "(2010)."),
        );
        assert!(read(&[(&page, 0)])
            .blocks
            .last()
            .unwrap()
            .text
            .ends_with("(2010)."));
    }

    #[test]
    fn a_paragraph_runs_on_across_the_page_break() {
        // Both lines reach the same right edge, so neither ended its paragraph.
        let first = at(
            90.0,
            100.0,
            12.0,
            "F1",
            "The panel addressed a question which",
        );
        let second = at(
            90.0,
            700.0,
            12.0,
            "F1",
            "this Court has since resolved in full.",
        );
        assert_eq!(
            texts(&read(&[(&first, 0), (&second, 0)])),
            ["The panel addressed a question which this Court has since resolved in full."]
        );
    }

    /// …and it still does when the page it leaves has footnotes on it, which in a brief
    /// is most of them. Closing the paragraph to make room for the notes would cut a
    /// sentence in half at every page break in the document.
    #[test]
    fn a_paragraph_runs_on_past_a_footnote() {
        let first = format!(
            "{}{}{}",
            at(
                90.0,
                300.0,
                12.0,
                "F1",
                "The panel addressed a question which",
            ),
            at(90.0, 130.0, 8.0, "F1", "7"),
            at(
                96.0,
                128.0,
                10.0,
                "F1",
                "See Holland v. Florida, 560 U.S. 631 (2010).",
            ),
        );
        let second = at(
            90.0,
            700.0,
            12.0,
            "F1",
            "this Court has since resolved in full.",
        );
        let reading = read(&[(&first, 0), (&second, 0)]);
        assert_eq!(
            texts(&reading),
            [
                "The panel addressed a question which this Court has since resolved in full.",
                "See Holland v. Florida, 560 U.S. 631 (2010).",
            ]
        );
        // …and the note comes out after the paragraph it hangs off, not before it.
        assert_eq!(reading.blocks[1].note.as_deref(), Some("7"));
    }

    #[test]
    fn an_indent_starts_a_new_paragraph() {
        let page = at(
            90.0,
            700.0,
            12.0,
            "F1",
            "The panel addressed a question which",
        ) + &at(
            126.0,
            676.0,
            12.0,
            "F1",
            "this Court has since resolved in full.",
        );
        assert_eq!(read(&[(&page, 0)]).blocks.len(), 2);
    }

    /// ALWD permits underlining in place of italics, and a PDF underlines by drawing a
    /// line rather than by changing font. Miss it and every case name in a brief that
    /// underlines them is a finding.
    #[test]
    fn a_rule_under_a_case_name_is_emphasis() {
        let page = format!(
            "{}{}{}",
            "90 697 66 0.7 re f\n",
            at(90.0, 700.0, 12.0, "F1", "Roe v. Wade"),
            at(156.0, 700.0, 12.0, "F1", ", 410 U.S. 113 (1973)."),
        );
        assert_eq!(emphasised(&read(&[(&page, 0)]).blocks[0]), ["Roe v. Wade"]);
    }

    /// A page laid out for a display rotation reads in order once the rotation is undone.
    #[test]
    fn a_rotated_page_reads_the_right_way_round() {
        // Set sideways in content space so that it reads across the rotated page:
        // (x, y) displays at (y, 612 - x), so a smaller x is further up the page.
        let page = "BT /F1 12 Tf 0 1 -1 0 62 90 Tm (First line.) Tj ET\n\
                    BT /F1 12 Tf 0 1 -1 0 86 90 Tm (Second line.) Tj ET\n";
        // One paragraph, which is what two consecutive lines are: the order is the point.
        assert_eq!(texts(&read(&[(page, 90)])), ["First line. Second line."]);
    }

    #[test]
    fn a_page_of_pictures_says_so() {
        let reading = read(&[("0 0 612 792 re f\n", 0)]);
        assert!(reading.blocks.is_empty());
        assert!(reading.warnings.iter().any(|w| w.contains("no text layer")));
    }

    #[test]
    fn something_that_is_not_a_pdf_is_an_error() {
        assert!(parse(b"PK\x03\x04 not a pdf at all").is_err());
    }

    // ── columns ──────────────────────────────────────────────────────────

    /// Two columns on one baseline grid. Times with no `/Widths` advances half the type
    /// size a glyph here, so at 10 pt a 39-character line set at x=72 ends at 267 and
    /// the second column, at 290, is an ordinary gutter away.
    fn two_columns() -> String {
        let left = [
            "The panel held that the limitations",
            "period was tolled while the plaintiff",
            "pursued administrative remedies, so the",
            "complaint filed in March was timely.",
            "See Irwin v. Department of Veterans",
            "Affairs, 498 U.S. 89, 95-96 1990.",
            "Nothing in the record suggests that",
            "any other reading is available here.",
        ];
        let right = [
            "The dissent reads the same provision",
            "as jurisdictional, which would put the",
            "question beyond the reach of any court.",
            "See Bowles v. Russell, 551 U.S. 205.",
            "That reading cannot survive Irwin,",
            "which held the presumption runs the",
            "other way where the United States is",
            "the defendant in a civil action.",
        ];
        (0..left.len())
            .map(|i| {
                let y = 660.0 - 14.0 * i as f64;
                at(72.0, y, 10.0, "F1", left[i]) + &at(290.0, y, 10.0, "F1", right[i])
            })
            .collect()
    }

    fn warned_about_columns(reading: &Reading) -> bool {
        reading
            .warnings
            .iter()
            .any(|w| w.contains("set in columns"))
    }

    #[test]
    fn a_document_set_in_columns_says_so_rather_than_reporting_on_the_interleaving() {
        let page = two_columns();
        let reading = read(&[(&page, 0), (&page, 0), (&page, 0)]);
        assert!(warned_about_columns(&reading), "{:?}", reading.warnings);

        // What the warning is about, asserted so that it cannot quietly stop being
        // true: the line is read across the gutter and the two columns run together.
        assert!(
            texts(&reading)[0].contains(
                "The panel held that the limitations The dissent reads the same provision"
            ),
            "{:?}",
            texts(&reading)[0]
        );
    }

    /// A caption is two columns of a sort — party names, a rule of parentheses, and the
    /// case number against it — and every brief filed in a federal court opens with one.
    /// One page, so that the share of the document is not what is doing the work here.
    #[test]
    fn a_court_caption_is_not_a_document_set_in_columns() {
        let rows: [(&str, f64, &str); 9] = [
            ("JANE ROE,", 72.0, ""),
            ("", 0.0, "Case No. 1:24-cv-00817"),
            ("Plaintiff,", 130.0, ""),
            ("", 0.0, "JUDGE MARIA SANTOS"),
            ("v.", 72.0, ""),
            ("", 0.0, ""),
            ("ACME HOLDINGS, INC.,", 72.0, ""),
            ("", 0.0, ""),
            ("Defendant.", 130.0, ""),
        ];
        let page: String = rows
            .iter()
            .enumerate()
            .map(|(i, &(party, x, matter))| {
                let y = 660.0 - 14.0 * i as f64;
                let mut line = at(280.0, y, 10.0, "F1", "\\)");
                if !party.is_empty() {
                    line += &at(x, y, 10.0, "F1", party);
                }
                if !matter.is_empty() {
                    line += &at(310.0, y, 10.0, "F1", matter);
                }
                line
            })
            .collect();
        let reading = read(&[(&page, 0)]);
        // That the page was read at all — so that this cannot pass again for the reason
        // it first did, which was that an unescaped `)` closes a PDF string and the page
        // it left had no lines on it to be in columns or out of them.
        assert!(
            texts(&reading).concat().contains("JANE ROE"),
            "{:?}",
            texts(&reading)
        );
        assert!(!warned_about_columns(&reading), "{:?}", reading.warnings);
    }

    /// One exhibit in a brief is not a brief set in columns, and saying so of a report
    /// that is sound everywhere else would be worse than saying nothing.
    #[test]
    fn one_page_in_columns_among_several_is_not_worth_saying() {
        let prose: String = (0..8)
            .map(|i| {
                at(
                    72.0,
                    660.0 - 14.0 * i as f64,
                    10.0,
                    "F1",
                    "The complaint was filed in March of that year, within the period.",
                )
            })
            .collect();
        let reading = read(&[(&two_columns(), 0), (&prose, 0), (&prose, 0), (&prose, 0)]);
        assert!(
            texts(&reading).concat().contains("filed in March"),
            "{:?}",
            texts(&reading)
        );
        assert!(!warned_about_columns(&reading), "{:?}", reading.warnings);
    }
}
