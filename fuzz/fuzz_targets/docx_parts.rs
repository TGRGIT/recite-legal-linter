//! One part of a `.docx` — WordprocessingML — inside an archive that is otherwise sound.
//!
//! Damaging the bytes of a deflated zip mostly produces a zip that does not open, so the
//! `docx` target spends little time in the XML reader. This one builds the archive itself,
//! stored rather than deflated, around whatever the input says one part is, and fills the
//! others with a small document that uses everything the reader understands: a character
//! style, italics, a footnote, an endnote, a comment, a table, a field, and an insertion
//! and a deletion. The input's first byte chooses:
//!
//! | bits | chooses |
//! |---|---|
//! | 0–2 | the part: document, footnotes, endnotes, styles, comments, header, footer, document |
//! | 3 | reject tracked changes rather than accept them |
//! | 4 | leave the other parts out, so that the fuzzed one stands alone |
#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use recite::source::docx::{self, DocxOptions, TrackedChanges};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

const PARTS: [&str; 7] = [
    "word/document.xml",
    "word/footnotes.xml",
    "word/endnotes.xml",
    "word/styles.xml",
    "word/comments.xml",
    "word/header1.xml",
    "word/footer1.xml",
];

fn template(part: &str) -> String {
    let body = match part {
        "word/document.xml" => concat!(
            "<w:document W><w:body>",
            r#"<w:p><w:pPr><w:pStyle w:val="BodyText"/></w:pPr>"#,
            r#"<w:r><w:rPr><w:i/></w:rPr><w:t>Roe v. Wade</w:t></w:r>"#,
            r#"<w:r><w:t xml:space="preserve">, 410 U.S. 113, 164 (1973).</w:t></w:r>"#,
            r#"<w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:rPr><w:rStyle w:val="CaseName"/></w:rPr><w:t>Doe v. Roe</w:t></w:r>"#,
            r#"<w:ins w:id="5" w:author="A"><w:r><w:t xml:space="preserve">, 400 F.3d 100</w:t></w:r></w:ins>"#,
            r#"<w:del w:id="6" w:author="A"><w:r><w:delText xml:space="preserve"> (2004)</w:delText></w:r></w:del>"#,
            r#"<w:r><w:t xml:space="preserve"> (7th Cir. 2005).</w:t></w:r>"#,
            r#"<w:r><w:endnoteReference w:id="1"/></w:r>"#,
            r#"<w:commentRangeStart w:id="0"/><w:r><w:t xml:space="preserve"> Id. at 101.</w:t></w:r>"#,
            r#"<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p>"#,
            r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>See 42 U.S.C. § 1983 (2018).</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TA \l "Roe" </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Roe, 410 U.S. at 160.</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            "</w:body></w:document>",
        ),
        "word/footnotes.xml" => concat!(
            "<w:footnotes W>",
            r#"<w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote>"#,
            r#"<w:footnote w:id="1"><w:p><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteRef/></w:r>"#,
            r#"<w:r><w:t xml:space="preserve"> See </w:t></w:r><w:r><w:rPr><w:u w:val="single"/></w:rPr><w:t>Casey</w:t></w:r>"#,
            r#"<w:r><w:t xml:space="preserve">, 505 U.S. at 833; id. at 834.</w:t></w:r></w:p></w:footnote>"#,
            "</w:footnotes>",
        ),
        "word/endnotes.xml" => concat!(
            "<w:endnotes W>",
            r#"<w:endnote w:id="1"><w:p><w:r><w:t>Smith, supra note 1, at 5.</w:t></w:r></w:p></w:endnote>"#,
            "</w:endnotes>",
        ),
        "word/styles.xml" => concat!(
            "<w:styles W>",
            r#"<w:style w:type="character" w:styleId="Emph"><w:rPr><w:i/></w:rPr></w:style>"#,
            r#"<w:style w:type="character" w:styleId="CaseName"><w:basedOn w:val="Emph"/></w:style>"#,
            r#"<w:style w:type="paragraph" w:styleId="BodyText"><w:rPr><w:smallCaps/></w:rPr></w:style>"#,
            "</w:styles>",
        ),
        "word/comments.xml" => concat!(
            "<w:comments W>",
            r#"<w:comment w:id="0" w:author="R. Okafor"><w:p><w:r><w:t>Cite Miranda v. Arizona, 384 U.S. 436 (1966)?</w:t></w:r></w:p></w:comment>"#,
            "</w:comments>",
        ),
        "word/header1.xml" => {
            r#"<w:hdr W><w:p><w:r><w:t>Brief of Appellant, No. 24-1234 (9th Cir.)</w:t></w:r></w:p></w:hdr>"#
        }
        _ => r#"<w:ftr W><w:p><w:r><w:t>Page 2 of 9</w:t></w:r></w:p></w:ftr>"#,
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}"#,
        body.replace(" W>", &format!(" {W}>"))
    )
}

fuzz_target!(|data: &[u8]| {
    use std::io::Write;

    let Some((&bits, part)) = data.split_first() else {
        return;
    };
    let fuzzed = PARTS[usize::from(bits & 7).min(6)];
    let alone = bits & 16 != 0;

    let mut archive = Vec::new();
    {
        let mut zw = ZipWriter::new(Cursor::new(&mut archive));
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let mut add = |name: &str, bytes: &[u8]| {
            zw.start_file(name, stored).expect("a zip entry");
            zw.write_all(bytes).expect("a zip entry's bytes");
        };
        add(
            "[Content_Types].xml",
            br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#,
        );
        for name in PARTS {
            if name == fuzzed {
                add(name, part);
            } else if !alone || (name == "word/document.xml") {
                add(name, template(name).as_bytes());
            }
        }
        zw.finish().expect("a zip");
    }

    let opts = DocxOptions {
        include_footnotes: true,
        include_endnotes: true,
        include_headers: true,
        include_footers: true,
        include_tables: true,
        include_comments: true,
        tracked_changes: if bits & 8 == 0 {
            TrackedChanges::Accept
        } else {
            TrackedChanges::Reject
        },
        max_uncompressed_bytes: 8 << 20,
    };
    if let Ok(doc) = docx::parse(&archive, None, &opts) {
        recite_fuzz::lint(recite_fuzz::linter(), &doc);
    }
});
