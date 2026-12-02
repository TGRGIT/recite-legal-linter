//! Fixtures for recite's tests.
//!
//! A crate rather than a `tests/common/mod.rs`, because two packages need it: the core's
//! tests build `.docx` documents to lint, and the command line's build them to lint
//! through the binary. Copying it would let the two drift, and the `.docx` writer is the
//! part worth not having twice — it exists so that every docx fixture is assembled in the
//! test that uses it, legibly, rather than checked in as an opaque binary nobody can
//! review.

#![expect(
    clippy::disallowed_methods,
    reason = "builds scratch directories and real files for tests that need them on disk"
)]

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, process};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// One formatted run of text.
pub struct Run {
    /// What the run says, as plain text: `&`, `<` and `>` are escaped when it is written.
    pub text: String,
    /// Italic, written as `w:i` in the run's properties.
    pub italic: bool,
    /// Bold, which no manual uses for any part of a citation, and which outlines use for
    /// the labels in front of them.
    pub bold: bool,
    /// Underlined, written as a single `w:u` in the run's properties.
    pub underline: bool,
    /// A character style id applied through `w:rStyle`.
    pub style: Option<String>,
    /// Wrap the run in `w:ins` (an accepted insertion).
    pub inserted: bool,
    /// Wrap the run in `w:del` (a deletion) and emit `w:delText`.
    pub deleted: bool,
}

/// A run of `text` as it stands: no formatting, no style, and not a tracked change. The
/// other builders start from this.
#[must_use]
pub fn run(text: &str) -> Run {
    Run {
        text: text.into(),
        italic: false,
        bold: false,
        underline: false,
        style: None,
        inserted: false,
        deleted: false,
    }
}

/// A run of `text` in italics: `<w:i/>` in its `w:rPr`, and no other property.
#[must_use]
pub fn italic(text: &str) -> Run {
    Run {
        italic: true,
        ..run(text)
    }
}

/// A run of `text` in bold: `<w:b/>` in its `w:rPr`, and no other property.
#[must_use]
pub fn bold(text: &str) -> Run {
    Run {
        bold: true,
        ..run(text)
    }
}

/// A run of `text` with the character style `style` applied, as `w:rStyle` in its
/// `w:rPr`. The style means nothing until it is defined, by [`DocxBuilder::style`] or in
/// a `word/styles.xml` the test supplies.
#[must_use]
pub fn styled(text: &str, style: &str) -> Run {
    Run {
        style: Some(style.into()),
        ..run(text)
    }
}

/// A run of `text` inside `w:ins`: a tracked insertion, which the reader keeps by
/// default and drops under `[docx] tracked_changes = "reject"`.
#[must_use]
pub fn inserted(text: &str) -> Run {
    Run {
        inserted: true,
        ..run(text)
    }
}

/// A run of `text` inside `w:del`, its text as `w:delText`: a tracked deletion, which the
/// reader drops by default and keeps under `[docx] tracked_changes = "reject"`.
#[must_use]
pub fn deleted(text: &str) -> Run {
    Run {
        deleted: true,
        ..run(text)
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn render_run(r: &Run) -> String {
    use std::fmt::Write as _;

    let mut props = String::new();
    if let Some(st) = &r.style {
        let _ = write!(props, "<w:rStyle w:val=\"{st}\"/>");
    }
    // In the order ECMA-376 gives the run properties, which is the order Word writes them.
    if r.bold {
        props.push_str("<w:b/>");
    }
    if r.italic {
        props.push_str("<w:i/>");
    }
    if r.underline {
        props.push_str("<w:u w:val=\"single\"/>");
    }
    let props = if props.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{props}</w:rPr>")
    };
    let tag = if r.deleted { "w:delText" } else { "w:t" };
    let body = format!(
        "<w:r>{props}<{tag} xml:space=\"preserve\">{}</{tag}></w:r>",
        escape(&r.text)
    );
    if r.deleted {
        format!("<w:del w:id=\"9\" w:author=\"t\" w:date=\"2024-01-01T00:00:00Z\">{body}</w:del>")
    } else if r.inserted {
        format!("<w:ins w:id=\"8\" w:author=\"t\" w:date=\"2024-01-01T00:00:00Z\">{body}</w:ins>")
    } else {
        body
    }
}

/// A `.docx` put together in memory, a part at a time, for a test to lint.
///
/// Each method adds something — a paragraph, a note, a style, a whole part — and hands
/// the builder back. [`DocxBuilder::build`] then zips the parts: `word/document.xml`,
/// unless [`DocxBuilder::without_document`] left it out; `word/styles.xml`, unless the
/// test supplied its own; the footnote, endnote and header parts when something was put
/// in them; and every [`DocxBuilder::raw_file`] verbatim.
#[derive(Default)]
pub struct DocxBuilder {
    body: String,
    footnotes: Vec<(String, String)>,
    endnotes: Vec<(String, String)>,
    styles: String,
    header: Option<String>,
    extra_files: Vec<(String, String)>,
    omit_document: bool,
}

impl DocxBuilder {
    /// A document with nothing in it yet: no paragraphs, no notes and no styles.
    #[must_use]
    pub fn new() -> DocxBuilder {
        DocxBuilder::default()
    }

    /// A paragraph of plain text.
    #[must_use]
    pub fn para(self, text: &str) -> DocxBuilder {
        self.runs(vec![run(text)])
    }

    /// A paragraph built from formatted runs.
    #[must_use]
    pub fn runs(mut self, runs: Vec<Run>) -> DocxBuilder {
        use std::fmt::Write as _;

        let body: String = runs.iter().map(render_run).collect();
        let _ = write!(self.body, "<w:p>{body}</w:p>");
        self
    }

    /// A paragraph with a paragraph style applied.
    #[must_use]
    pub fn para_styled(mut self, text: &str, style: &str) -> DocxBuilder {
        use std::fmt::Write as _;

        let _ = write!(
            self.body,
            "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{}</w:p>",
            render_run(&run(text))
        );
        self
    }

    /// A paragraph that references a footnote, whose content is `note`.
    #[must_use]
    pub fn para_with_footnote(mut self, text: &str, id: &str, note: Vec<Run>) -> DocxBuilder {
        use std::fmt::Write as _;

        let _ = write!(
            self.body,
            "<w:p>{}<w:r><w:footnoteReference w:id=\"{id}\"/></w:r></w:p>",
            render_run(&run(text))
        );
        let body: String = note.iter().map(render_run).collect();
        self.footnotes
            .push((id.to_string(), format!("<w:p>{body}</w:p>")));
        self
    }

    /// A paragraph of `text` that references endnote `id`, whose content is one plain
    /// paragraph, `note`.
    #[must_use]
    pub fn para_with_endnote(mut self, text: &str, id: &str, note: &str) -> DocxBuilder {
        use std::fmt::Write as _;

        let _ = write!(
            self.body,
            "<w:p>{}<w:r><w:endnoteReference w:id=\"{id}\"/></w:r></w:p>",
            render_run(&run(text))
        );
        self.endnotes.push((
            id.to_string(),
            format!("<w:p>{}</w:p>", render_run(&run(note))),
        ));
        self
    }

    /// A one-row table with the given cell texts.
    #[must_use]
    pub fn table_row(mut self, cells: &[&str]) -> DocxBuilder {
        use std::fmt::Write as _;

        let mut tr = String::from("<w:tr>");
        for c in cells {
            let _ = write!(tr, "<w:tc><w:p>{}</w:p></w:tc>", render_run(&run(c)));
        }
        tr.push_str("</w:tr>");
        let _ = write!(self.body, "<w:tbl>{tr}</w:tbl>");
        self
    }

    /// A paragraph containing a field instruction, which must not be read as text.
    #[must_use]
    pub fn para_with_field(mut self, text: &str, instruction: &str) -> DocxBuilder {
        use std::fmt::Write as _;

        let _ = write!(
            self.body,
            "<w:p>{}<w:r><w:instrText xml:space=\"preserve\">{}</w:instrText></w:r></w:p>",
            render_run(&run(text)),
            escape(instruction)
        );
        self
    }

    /// A page header of one plain paragraph, written as `word/header1.xml`, which the
    /// reader takes in only under `[docx] include_headers`. A second call replaces the
    /// first.
    #[must_use]
    pub fn header(mut self, text: &str) -> DocxBuilder {
        self.header = Some(format!("<w:p>{}</w:p>", render_run(&run(text))));
        self
    }

    /// Define a character style `id` in `word/styles.xml`: italic if `italic` says so, and
    /// based on the style `based_on` when one is given, so that a test can make a run
    /// italic through a style chain rather than its own properties.
    #[must_use]
    pub fn style(mut self, id: &str, based_on: Option<&str>, italic: bool) -> DocxBuilder {
        use std::fmt::Write as _;

        let based = based_on
            .map(|b| format!("<w:basedOn w:val=\"{b}\"/>"))
            .unwrap_or_default();
        let props = if italic { "<w:i/>" } else { "" };
        let _ = write!(self.styles, "<w:style w:type=\"character\" w:styleId=\"{id}\">{based}<w:rPr>{props}</w:rPr></w:style>");
        self
    }

    /// Add a part verbatim, at `name` in the package: a hand-written `word/document.xml`,
    /// say, after [`DocxBuilder::without_document`]. A `word/styles.xml` given here
    /// replaces the generated one; any other part the builder writes itself must not be
    /// named, or [`DocxBuilder::build`] panics on the duplicate.
    #[must_use]
    pub fn raw_file(mut self, name: &str, content: &str) -> DocxBuilder {
        self.extra_files.push((name.into(), content.into()));
        self
    }

    /// Leave `word/document.xml` out: for a test of an archive with no document in it, or
    /// one that supplies its own through [`DocxBuilder::raw_file`].
    #[must_use]
    pub fn without_document(mut self) -> DocxBuilder {
        self.omit_document = true;
        self
    }

    /// The finished package, as the bytes of a `.docx` file: a zip, deflated.
    ///
    /// # Panics
    ///
    /// When the zip writer fails. In memory there is no I/O to go wrong, so in practice
    /// that is a part named twice: a [`DocxBuilder::raw_file`] whose name another raw file
    /// has, or that the builder writes itself — `word/document.xml` without
    /// [`DocxBuilder::without_document`], or a note or header part it was also asked for.
    #[must_use]
    pub fn build(self) -> Vec<u8> {
        use std::fmt::Write as _;

        use std::io::Write;

        let mut buf = Vec::new();
        {
            let mut zw = ZipWriter::new(Cursor::new(&mut buf));
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let add = |zw: &mut ZipWriter<Cursor<&mut Vec<u8>>>, name: &str, content: &str| {
                zw.start_file(name, opts).expect("a zip entry in memory");
                zw.write_all(content.as_bytes())
                    .expect("a zip entry in memory");
            };
            add(
                &mut zw,
                "[Content_Types].xml",
                r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#,
            );
            add(
                &mut zw,
                "_rels/.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#,
            );
            if !self.omit_document {
                add(
                    &mut zw,
                    "word/document.xml",
                    &format!(
                        r#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}</w:body></w:document>"#,
                        self.body
                    ),
                );
            }
            // A test may supply its own styles part verbatim.
            if !self.extra_files.iter().any(|(n, _)| n == "word/styles.xml") {
                add(
                    &mut zw,
                    "word/styles.xml",
                    &format!(
                        r#"<?xml version="1.0"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}</w:styles>"#,
                        self.styles
                    ),
                );
            }
            if !self.footnotes.is_empty() {
                let mut fx = String::from(
                    r#"<w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p/></w:footnote>"#,
                );
                for (id, body) in &self.footnotes {
                    let _ = write!(fx, "<w:footnote w:id=\"{id}\">{body}</w:footnote>");
                }
                add(
                    &mut zw,
                    "word/footnotes.xml",
                    &format!(
                        r#"<?xml version="1.0"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{fx}</w:footnotes>"#
                    ),
                );
            }
            if !self.endnotes.is_empty() {
                let mut ex = String::new();
                for (id, body) in &self.endnotes {
                    let _ = write!(ex, "<w:endnote w:id=\"{id}\">{body}</w:endnote>");
                }
                add(
                    &mut zw,
                    "word/endnotes.xml",
                    &format!(
                        r#"<?xml version="1.0"?><w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{ex}</w:endnotes>"#
                    ),
                );
            }
            if let Some(h) = &self.header {
                add(
                    &mut zw,
                    "word/header1.xml",
                    &format!(
                        r#"<?xml version="1.0"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{h}</w:hdr>"#
                    ),
                );
            }
            for (name, content) in &self.extra_files {
                add(&mut zw, name, content);
            }
            zw.finish().expect("a zip in memory");
        }
        buf
    }
}

/// A long document of `paragraphs` paragraphs, most of them citing something, used by the
/// performance tests and benchmarks.
#[must_use]
pub fn synthetic_document(paragraphs: usize) -> String {
    let templates = [
        "The Court recognized the right in Roe v. Wade, 410 U.S. 113, 164 (1973), and has not retreated from it.",
        "See Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005); Smith v. Jones, 300 F.3d 1, 4 (7th Cir. 2002).",
        "The claim arises under 42 U.S.C. \u{a7} 1983 and is governed by 17 C.F.R. \u{a7} 240.10b-5.",
        "Id. at 106. The panel disagreed with the district court on every point it reached.",
        "But see Nat'l Ass'n of Mfrs. v. SEC, 748 F.3d 359, 370 (D.C. Cir. 2014) (holding otherwise).",
        "Nothing in this paragraph cites anything at all; it is ordinary prose about the record below.",
        "Smith v. Jones, 100 F. Supp. 2d 1, 5 (D. Mass. 2000), was decided on the papers.",
        "In re Grand Jury Subpoena, 100 F.3d 1, 3 (1st Cir. 1996), controls the question of privilege.",
    ];
    let mut out = String::with_capacity(paragraphs * 140);
    for i in 0..paragraphs {
        out.push_str(templates[i % templates.len()]);
        out.push_str("\n\n");
    }
    out
}

// ---------------------------------------------------------------------------
// Scratch directories
// ---------------------------------------------------------------------------

/// A directory that removes itself when it goes out of scope. Avoids a dev-dependency
/// on a temp-file crate for the handful of tests that need real files on disk.
pub struct TempDir(PathBuf);

impl TempDir {
    /// A new, empty directory under the system's temporary directory, named for this
    /// process, `tag` and a counter, so that tests running at once never share one.
    /// Anything left over under the same name is removed first.
    ///
    /// # Panics
    ///
    /// When the directory cannot be created: an I/O failure in the temporary directory.
    pub fn new(tag: &str) -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!("recite-test-{}-{}-{}", process::id(), tag, n));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        TempDir(path)
    }

    /// Where the directory is. It lasts as long as this `TempDir` does.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Write `content` to the file `name` inside the directory, creating any folders
    /// `name` runs through and replacing a file already there, and return its path.
    ///
    /// # Panics
    ///
    /// On an I/O failure creating those folders or writing the file.
    #[expect(
        clippy::must_use_candidate,
        reason = "it writes a file; the path it returns is a convenience"
    )]
    pub fn write(&self, name: &str, content: &str) -> PathBuf {
        let p = self.0.join(name);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&p, content).expect("write file");
        p
    }

    /// Write `content`, as it is, to the file `name` inside the directory, replacing a
    /// file already there, and return its path. Unlike [`TempDir::write`], it creates no
    /// folders.
    ///
    /// # Panics
    ///
    /// On an I/O failure writing the file, which includes a `name` whose folder does not
    /// exist yet.
    #[expect(
        clippy::must_use_candidate,
        reason = "it writes a file; the path it returns is a convenience"
    )]
    pub fn write_bytes(&self, name: &str, content: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, content).expect("write file");
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
