//! What the fuzz targets share: one linter, the invariants every report keeps, the checks
//! on the page's wire format, and the plain-text input format the protocol targets read.
//!
//! The invariants are the project's own, not new ones. `spans_are_always_valid` and
//! `diagnostics_are_sorted` in `crates/recite-core/tests/property.rs` ask them of what a
//! proptest strategy can generate; `crates/recite-wasm/tests/offsets.rs` asks the UTF-16
//! ones of four hand-picked sentences. A fuzzer asks the same questions of whatever it
//! can find, and keeps what reached new code.
//!
//! A panic anywhere is a finding, so every check here is an `assert!` with a message that
//! says which promise was broken — the artifact is a reproduction, and the message is
//! what makes it readable without a debugger.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use serde_json::Value;

use recite::apply::Edit;
use recite::diagnostic::Location;
use recite::report::{self, Format, Style};
use recite::source::Document;
use recite::{apply, Config, Host, LintReport, Linter, Timings};

/// The year every target lints in: the corpus's and the goldens'.
pub const YEAR: i32 = 2026;

/// The default linter, built once. Compiling the patterns is most of the cost of a small
/// lint, and a target that paid it per input would spend its time there.
pub fn linter() -> &'static Linter {
    static LINTER: LazyLock<Linter> =
        LazyLock::new(|| Linter::new(Config::default(), Host::in_year(YEAR)));
    &LINTER
}

// ---------------------------------------------------------------------------
// The linter
// ---------------------------------------------------------------------------

/// Lint `doc` the way both hosts do — read is done, so scan, check, assemble — and then
/// everything else a host asks of the same document: the table of authorities, the
/// citation list, every report format, and the fixes. Checks all of it.
pub fn lint(linter: &Linter, doc: &Document) -> LintReport {
    let parsed = linter.scan(doc);
    let diagnostics = linter.check(doc, &parsed);
    let report = linter.assemble(doc, &parsed, diagnostics, Timings::default());
    check_report(doc, &report);

    let table = linter.table_of_authorities(doc);
    let citations = linter.citations(doc);
    let style = Style { color: true };
    for format in [Format::Human, Format::Json, Format::Github] {
        let r = report::render_report(&report, format, style, true).expect("a report renders");
        let t = report::render_table_of_authorities(&table, format, style)
            .expect("a table of authorities renders");
        let c =
            report::render_citations(&citations, format, style).expect("a citation list renders");
        if format == Format::Json {
            for (what, json) in [
                ("report", r),
                ("table of authorities", t),
                ("citation list", c),
            ] {
                if let Err(e) = serde_json::from_str::<Value>(&json) {
                    panic!("the JSON {what} does not parse: {e}\n{json}");
                }
            }
        }
    }

    fix(doc, &report);
    report
}

/// The invariants of a lint report, as `property.rs` states them: every span a valid,
/// in-bounds slice of the block it names, that slice being the snippet, and the
/// diagnostics in document order.
pub fn check_report(doc: &Document, report: &LintReport) {
    for d in &report.diagnostics {
        check_location(doc, &d.location, &d.snippet, &d.rule);
    }
    for w in report.diagnostics.windows(2) {
        assert!(
            w[0] <= w[1],
            "diagnostics out of order: {:?} before {:?}",
            w[0].sort_key(),
            w[1].sort_key()
        );
    }
    for c in &report.case_refs {
        check_location(doc, &c.location, &c.snippet, "a case reference");
        if let Some(year) = &c.year_location {
            check_location(doc, year, &c.year_snippet, "a case reference's year");
        }
    }
}

fn check_location(doc: &Document, loc: &Location, snippet: &str, what: &str) {
    let Some(block) = doc.blocks.get(loc.block) else {
        panic!(
            "{what} names block {} of a document with {}",
            loc.block,
            doc.blocks.len()
        );
    };
    let text = &block.text;
    assert!(
        loc.start <= loc.end && loc.end <= text.len(),
        "{what} spans {}..{} of a {}-byte block",
        loc.start,
        loc.end,
        text.len()
    );
    assert!(
        text.is_char_boundary(loc.start) && text.is_char_boundary(loc.end),
        "{what} spans {}..{}, inside a character of {text:?}",
        loc.start,
        loc.end
    );
    assert_eq!(
        &text[loc.start..loc.end],
        snippet,
        "{what}'s snippet is not the text its span covers"
    );
}

/// Plan the fixes the report suggests and apply them, as `recite --fix` and the
/// walkthrough do. `plan` promises edits that do not overlap and `effective` promises the
/// ranges application really uses; a range off a character boundary is a panic waiting
/// in `apply_to_block`, so it is caught here by name instead.
pub fn fix(doc: &Document, report: &LintReport) {
    let plan = apply::plan(&report.diagnostics);
    for (i, block) in doc.blocks.iter().enumerate() {
        let text = &block.text;
        let mine: Vec<&Edit> = plan.edits.iter().filter(|e| e.block == i).collect();
        for (n, a) in mine.iter().enumerate() {
            for b in &mine[n + 1..] {
                assert!(
                    a.end <= b.start || b.end <= a.start,
                    "the plan holds overlapping edits {a:?} and {b:?}"
                );
            }
        }
        for e in apply::effective(text, i, &plan.edits) {
            assert!(
                e.start <= e.end
                    && e.end <= text.len()
                    && text.is_char_boundary(e.start)
                    && text.is_char_boundary(e.end),
                "an effective edit {e:?} is not a slice of block {i}, {text:?}"
            );
        }
        let _ = apply::apply_to_block(text, i, &plan.edits);
    }
    let _ = apply::rewrite(doc, &plan.edits);
}

// ---------------------------------------------------------------------------
// The page's wire format
// ---------------------------------------------------------------------------

/// The invariants of `recite-wasm`'s report, which the page splices with
/// `String.prototype.slice` and so trusts to be in UTF-16 code units and to point at what
/// they say they point at. Returns the parsed report.
///
/// Bounds are not asserted for a correction's edits, because the page's splice clamps,
/// as `slice` does, and `tests/offsets.rs` holds them to that and no more; what is
/// asserted is that splicing them rebuilds `corrected`.
pub fn check_wire(json: &str) -> Value {
    let v: Value = serde_json::from_str(json).expect("the page's report is JSON");
    let blocks: Vec<Vec<u16>> = array(&v, "blocks")
        .iter()
        .enumerate()
        .map(|(i, b)| {
            assert_eq!(
                b["index"].as_u64(),
                Some(i as u64),
                "block {i} is out of place"
            );
            str_of(b, "text").encode_utf16().collect()
        })
        .collect();
    let block = |b: &Value, what: &str| -> &[u16] {
        let i = usize_of(b, "block");
        blocks
            .get(i)
            .unwrap_or_else(|| panic!("{what} names block {i} of {}", blocks.len()))
    };

    for (i, b) in array(&v, "blocks").iter().enumerate() {
        for span in b["emphasis"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let (s, e) = (as_usize(&span[0]), as_usize(&span[1]));
            check_units(&blocks[i], s, e, "an emphasis span");
        }
    }

    let diagnostics = array(&v, "diagnostics");
    for d in diagnostics {
        let units = block(d, "a finding");
        let (s, e) = (usize_of(d, "start"), usize_of(d, "end"));
        check_units(units, s, e, str_of(d, "rule"));
        assert_eq!(
            utf16(units, s, e),
            str_of(d, "snippet"),
            "finding {} does not cover its snippet",
            str_of(d, "rule")
        );
    }

    let citations = array(&v, "citations");
    for c in citations {
        let units = block(c, "a citation");
        let (s, e) = (usize_of(c, "start"), usize_of(c, "end"));
        check_units(units, s, e, "a citation");
        if let (Some(ts), Some(te)) = (c["tripleStart"].as_u64(), c["tripleEnd"].as_u64()) {
            assert!(
                ts <= te && s + te as usize <= e,
                "a citation's triple {ts}..{te} is not inside its {s}..{e}"
            );
        }
    }

    for k in array(&v, "corrections") {
        let ci = usize_of(k, "citation");
        let c = citations
            .get(ci)
            .unwrap_or_else(|| panic!("a correction names citation {ci} of {}", citations.len()));
        for f in array(k, "findings") {
            assert!(
                as_usize(f) < diagnostics.len(),
                "a correction names a finding that does not exist"
            );
        }
        let original = str_of(k, "original");
        assert_eq!(
            utf16(
                block(c, "a citation"),
                usize_of(c, "start"),
                usize_of(c, "end")
            ),
            original,
            "a correction's original is not the text of its citation"
        );
        let original16: Vec<u16> = original.encode_utf16().collect();
        if let Some(corrected) = k["corrected"].as_str() {
            assert_eq!(
                splice(original, &edits_of(k)),
                corrected,
                "splicing the edits of {original:?} does not rebuild its correction"
            );
        }
        for choice in k["choices"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let (s, e) = (usize_of(choice, "start"), usize_of(choice, "end"));
            check_units(&original16, s, e, "a contested span");
            assert_eq!(
                utf16(&original16, s, e),
                str_of(choice, "was"),
                "a contested span does not cover the text it quotes"
            );
        }
    }

    let sections = v["authorities"]["sections"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    for s in sections {
        for entry in array(s, "entries") {
            for a in array(entry, "appearances") {
                assert!(
                    usize_of(a, "citation") < citations.len(),
                    "an authority appears at a citation that does not exist"
                );
            }
        }
    }
    for c in citations {
        if let Some(at) = c["authority"].as_array() {
            let (s, e) = (as_usize(&at[0]), as_usize(&at[1]));
            assert!(
                sections
                    .get(s)
                    .is_some_and(|sec| array(sec, "entries").len() > e),
                "a citation points at authority [{s}, {e}], which does not exist"
            );
        }
    }
    v
}

/// What the page does on "accept all": every correction's edits, moved from the
/// citation's coordinates to the block's, which is `rebuildEdits` in walkthrough.js.
pub fn accept_all(report: &Value) -> String {
    let citations = array(report, "citations");
    let mut edits = Vec::new();
    for k in array(report, "corrections") {
        let c = &citations[usize_of(k, "citation")];
        let (block, start) = (usize_of(c, "block"), usize_of(c, "start"));
        for (s, e, text) in edits_of(k) {
            edits.push(serde_json::json!({
                "block": block, "start": start + s, "end": start + e, "text": text,
            }));
        }
    }
    Value::Array(edits).to_string()
}

fn check_units(units: &[u16], start: usize, end: usize, what: &str) {
    assert!(
        start <= end && end <= units.len(),
        "{what} spans {start}..{end} of a {}-unit text",
        units.len()
    );
    // A UTF-16 offset that lands on a low surrogate splits a character in two, and the
    // page would splice half of it.
    let splits = |i: usize| units.get(i).is_some_and(|u| (0xdc00..=0xdfff).contains(u));
    assert!(
        !splits(start) && !splits(end),
        "{what} spans {start}..{end}, inside a surrogate pair"
    );
}

/// `text.slice(start, end)`, as JavaScript does it: clamped, in code units.
fn utf16(units: &[u16], start: usize, end: usize) -> String {
    let end = end.min(units.len());
    let start = start.min(end);
    String::from_utf16_lossy(&units[start..end])
}

/// `applyEdits` from walkthrough.js: right to left, through `slice`.
fn splice(original: &str, edits: &[(usize, usize, String)]) -> String {
    let mut ordered: Vec<&(usize, usize, String)> = edits.iter().collect();
    ordered.sort_by_key(|e| Reverse(e.0));
    let mut out: Vec<u16> = original.encode_utf16().collect();
    for (start, end, replacement) in ordered {
        let s = (*start).min(out.len());
        let e = (*end).min(out.len()).max(s);
        out.splice(s..e, replacement.encode_utf16());
    }
    String::from_utf16_lossy(&out)
}

fn edits_of(correction: &Value) -> Vec<(usize, usize, String)> {
    correction["edits"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|e| {
            (
                usize_of(e, "start"),
                usize_of(e, "end"),
                str_of(e, "replacement").to_string(),
            )
        })
        .collect()
}

fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("the report's {key} is not an array"))
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string in {v}"))
}

fn usize_of(v: &Value, key: &str) -> usize {
    as_usize(&v[key])
}

fn as_usize(v: &Value) -> usize {
    v.as_u64().unwrap_or_else(|| panic!("{v} is not an offset")) as usize
}

// ---------------------------------------------------------------------------
// The protocol targets' input
// ---------------------------------------------------------------------------

/// Between the parts of a protocol target's input: a header, then one answer each.
///
/// Text rather than `arbitrary`'s binary encoding, so that the seeds are written by
/// `tools/fuzz-seed.py` from recorded JSON, the dictionaries' tokens land somewhere they
/// mean something, and a crash artifact can be read in a text editor.
pub const SEPARATOR: &str = "\n=====\n";

/// The input as text, split on [`SEPARATOR`].
pub fn chunks(data: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(data)
        .split(SEPARATOR)
        .map(str::to_string)
        .collect()
}

/// One answer: a first line of `STATUS [retry=VALUE] [bytes=N] [over]`, and a body.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    pub status: u16,
    pub retry_after: Option<String>,
    pub bytes_read: Option<u64>,
    pub over_limit: bool,
    pub body: String,
}

impl Answer {
    pub fn parse(chunk: &str) -> Answer {
        let (head, body) = chunk.split_once('\n').unwrap_or((chunk, ""));
        let words = Words::new(head);
        Answer {
            status: head
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(200),
            retry_after: words.get("retry").map(str::to_string),
            bytes_read: words.get("bytes").and_then(|s| s.parse().ok()),
            over_limit: words.has("over"),
            body: body.to_string(),
        }
    }
}

/// `key=value` and bare words, from a header line.
pub struct Words<'line>(BTreeMap<&'line str, &'line str>);

impl<'line> Words<'line> {
    pub fn new(line: &'line str) -> Words<'line> {
        Words(
            line.split_whitespace()
                .map(|w| w.split_once('=').unwrap_or((w, "")))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&'line str> {
        self.0.get(key).copied()
    }

    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// A number, clamped into `range` so that a header cannot ask for a limit that
    /// makes the target slow rather than interesting.
    pub fn num(&self, key: &str, default: u64, range: RangeInclusive<u64>) -> u64 {
        self.get(key)
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
            .clamp(*range.start(), *range.end())
    }
}
