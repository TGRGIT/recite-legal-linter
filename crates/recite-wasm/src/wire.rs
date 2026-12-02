//! The report as the page reads it.
//!
//! Every field name here is load-bearing and none of them is checked by a compiler: the
//! page reads the JSON by name, and `tests/contract.rs` is what notices a rename. Every
//! offset is a [`Utf16`], in code units, because that is what a JavaScript string is
//! indexed in; `project.rs` is where the conversion happens, and a field holding a byte
//! offset instead does not compile.

use std::collections::BTreeMap;

use serde::Serialize;

use recite::authority::Role;
use recite::diagnostic::Diagnostic;
use recite::parse::CiteKind;
use recite::source::{BlockKind, SourceFormat};
use recite::Provenance;

use crate::lookup::VerdictOut;
use crate::offsets::Utf16;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    pub path: String,
    pub format: &'static str,
    pub schema: &'static str,
    pub schema_name: String,
    pub schema_edition: String,
    pub document_type: &'static str,
    pub stats: Stats,
    /// Non-fatal problems the reader hit — an unreadable footnote part, say.
    pub read_warnings: Vec<String>,
    /// Where the document was fetched from, when the page fetched it rather than read a
    /// dropped file: origin, link, revision, when. Absent for a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    pub diagnostics: Vec<Finding>,
    pub blocks: Vec<BlockOut>,
    pub citations: Vec<CitationOut>,
    /// One entry per citation that has something wrong with it, in document order. This
    /// is the walkthrough's itinerary.
    pub corrections: Vec<CorrectionOut>,
    /// What CourtListener said, by citation — `"410 U.S. 113"`. Empty unless the
    /// reader asked for a lookup and one succeeded.
    ///
    /// The findings a lookup produces are already in `diagnostics`, under the
    /// `lookup-*` rules and the reader's own severities. This is the rest of the
    /// answer: the case name, the year and the parallel reporters, which are not
    /// findings — the database is a second opinion, not a rule — but are what the
    /// walkthrough shows beside a citation.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lookups: BTreeMap<String, VerdictOut>,
    /// The table of authorities, built from the same parse the rules ran over.
    pub authorities: AuthoritiesOut,
}

/// The table of authorities, as `recite --toa` builds it, with every place each
/// authority is cited — `Id.` and `supra` included — as an index into
/// `Report::citations`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthoritiesOut {
    /// The court the authorities were graded against, when one is configured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forum: Option<String>,
    pub sections: Vec<SectionOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SectionOut {
    pub title: &'static str,
    pub entries: Vec<EntryOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EntryOut {
    pub citation: String,
    /// `mandatory`, `conditional`, `persuasive` or `unknown`; absent with no forum.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// For a mandatory authority, the courts that make it binding, from the cited court
    /// down to the forum.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chain: Vec<LinkOut>,
    /// Full citations and short forms, the figure `recite --toa` prints.
    pub count: usize,
    pub appearances: Vec<AppearanceOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LinkOut {
    pub court: String,
    pub name: String,
    /// `cited`, `via`, `forum`, or `own` where the cited court is the forum.
    pub role: Role,
    /// What this court is to the next one down, as a phrase: "hears appeals from".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over_next: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppearanceOut {
    /// Index into `Report::citations`.
    pub citation: usize,
    /// `full`, `parallel`, `short`, `id` or `supra`.
    pub form: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stats {
    pub blocks: usize,
    pub bytes: usize,
    pub citations: usize,
    pub errors: usize,
    pub warnings: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Finding {
    pub rule: String,
    pub severity: &'static str,
    pub message: String,
    /// e.g. `"ALWD 19.6(a)"`. Depends on the configuration, so it travels with the
    /// finding; the rule's title, summary and topic do not, and the host already has
    /// the catalog they come from.
    pub schema_rule: String,
    pub block: usize,
    pub start: Utf16,
    pub end: Utf16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    pub notes: Vec<String>,
}

impl Finding {
    /// A diagnostic with its span already converted to the page's coordinates.
    pub fn from(d: &Diagnostic, start: Utf16, end: Utf16) -> Finding {
        Finding {
            rule: d.rule.clone(),
            severity: d.severity.as_str(),
            message: d.message.clone(),
            schema_rule: d.schema_rule.clone(),
            block: d.location.block,
            start,
            end,
            line: d.location.line,
            column: d.location.column,
            snippet: d.snippet.clone(),
            suggestion: d.suggestion.clone(),
            notes: d.notes.clone(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BlockOut {
    pub index: usize,
    pub kind: &'static str,
    pub label: String,
    /// Which page of the PDF this block was on. Absent for every other format, which
    /// has no pages to speak of — a `.docx` is repaginated by whatever opens it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub text: String,
    /// Character-formatting runs, so the document view can show the italics the
    /// typeface rules are reading.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub emphasis: Vec<(Utf16, Utf16)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CitationOut {
    pub block: usize,
    pub start: Utf16,
    pub end: Utf16,
    pub kind: &'static str,
    /// True for `Roe, 410 U.S. at 164` — a citation that leans on an earlier full one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub short_form: bool,
    /// Volume, reporter and first page, for a citation CourtListener could resolve.
    ///
    /// Present only on a full case citation to a reporter with a page: absent on short
    /// forms, on public-domain and neutral citations, which name a court rather than a
    /// reporter, and on database citations like `2005 WL 123456`, whose "page" is a
    /// document number. The reporter is the table's own spelling, so `S.Ct.` and `F.3rd`
    /// go out as `S. Ct.` and `F.3d` — the same normalisation a database lookup does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reporter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Where `volume reporter page` sits inside the citation, relative to `start`.
    ///
    /// So that swapping a citation to a parallel reporter is a narrow edit rather than a
    /// rewrite of the whole thing: `Roe v. Wade, 410 U.S. 113, 164 (1973)` keeps its
    /// name, its pincite and its parenthetical, and only the eleven characters in the
    /// middle change. Present exactly when `volume` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triple_start: Option<Utf16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triple_end: Option<Utf16>,
    /// The citation pinpoints a page — `410 U.S. 113, 164`.
    ///
    /// Which is what makes a reporter swap unsafe: page 164 of United States Reports is
    /// not page 164 of the Supreme Court Reporter, and no arithmetic converts one to the
    /// other. A caller offering parallel reporters must not apply one to a citation with
    /// a pinpoint, because the result would be wrong in the way that looks right.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pincite: bool,
    /// The table-of-authorities entry this citation stands for, as `[section, entry]`
    /// into `Report::authorities`. This is what says which case an `Id.` or a `supra`
    /// means. Absent where it cannot be said: an `Id.` after a string citation, a short
    /// form that could be either of two companion cases, a `supra` that refers to the
    /// document itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authority: Option<[usize; 2]>,
}

/// One citation the writer could be walked through: what they wrote, what the rules make
/// of it, and what it would say if their corrections were applied.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CorrectionOut {
    /// Index into `Report::citations`.
    pub citation: usize,
    /// Indices into `Report::diagnostics`, in document order.
    pub findings: Vec<usize>,
    /// The citation exactly as written.
    pub original: String,
    /// The citation with every uncontested correction applied. Absent when nothing can
    /// be applied mechanically — about half the findings carry no replacement at all,
    /// and saying so is better than showing the original twice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrected: Option<String>,
    /// Spans two rules want to rewrite differently. Nothing is applied to these; the
    /// writer settles them. Offsets are UTF-16 code units relative to `original`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<ChoiceOut>,
    /// The uncontested edits that produced `corrected`, in UTF-16 code units relative
    /// to `original` — the same coordinates as every other span here, because the page
    /// splices them with `String.prototype.slice`.
    ///
    /// Sent as well as the result, because a caller that settles a contested span cannot
    /// splice its pick into `corrected` — the choice's offsets are against `original` and
    /// `corrected` has already moved them. With the edits in hand it applies the settled
    /// choice and these together, right to left, against `original`.
    ///
    /// The spans are the ones application would really use: a deletion that closes the
    /// gap it leaves reports the widened range here, so a naive splice matches what the
    /// library itself would produce.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<EditOut>,
    /// Short forms this citation could take instead, best first.
    ///
    /// Offered only where an earlier full citation to the same case is already in the
    /// document, which is what makes a short form intelligible — and only as an option.
    /// recite can say a short form is *wrong* here; it has no rule saying a full citation
    /// repeated is wrong, so this never claims one is required.
    ///
    /// More than one because the choice is underdetermined: ALWD 19.16(b) asks that the
    /// reader recognise the case, which is why *Planned Parenthood v. Casey* is *Casey*
    /// and no mechanical rule gets there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub short_forms: Vec<String>,
}

/// One replacement, in UTF-16 code units over the citation it belongs to.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditOut {
    pub start: Utf16,
    pub end: Utf16,
    pub replacement: String,
    pub rule: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChoiceOut {
    pub start: Utf16,
    pub end: Utf16,
    /// What that span says now.
    pub was: String,
    /// `[replacement, rule]`, in the order the rules reported them.
    pub options: Vec<(String, String)>,
}

// ── how the core's own names are spelt on the wire ────────────────────────

pub(crate) fn block_kind(k: &BlockKind) -> &'static str {
    match k {
        BlockKind::Body { .. } => "body",
        BlockKind::Footnote { .. } => "footnote",
        BlockKind::Endnote { .. } => "endnote",
        BlockKind::Header => "header",
        BlockKind::Footer => "footer",
        BlockKind::TableCell { .. } => "table",
        BlockKind::Comment { .. } => "comment",
    }
}

pub(crate) fn cite_kind(k: &CiteKind) -> &'static str {
    match k {
        CiteKind::Case(_) => "case",
        CiteKind::Id(_) => "id",
        CiteKind::Supra(_) => "supra",
        CiteKind::Statute(_) => "statute",
        CiteKind::Url(_) => "url",
        CiteKind::Secondary(s) if s.source.is_enacted() => "statute",
        CiteKind::Secondary(_) => "secondary",
    }
}

pub(crate) fn format_name(f: SourceFormat) -> &'static str {
    match f {
        SourceFormat::Docx => "docx",
        SourceFormat::Markdown => "markdown",
        SourceFormat::PlainText => "text",
    }
}
