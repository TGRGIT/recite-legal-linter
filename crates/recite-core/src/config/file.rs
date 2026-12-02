//! The file format: the sections of a `recite.toml` and their defaults.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::data::{Court, Reporter};
use crate::lookup;

fn default_true() -> bool {
    true
}

// ---------------------------------------------------------------------------
// The file format
// ---------------------------------------------------------------------------

/// A `recite.toml` as written, one field per section.
///
/// A section left out takes its defaults, and a section or key the format does not define
/// is an error rather than ignored, so that a misspelt setting is reported instead of doing
/// nothing. Nothing is checked here beyond each value's type: ranges, rule ids and the
/// court named are checked by [`crate::Config::from_file`].
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    /// `[general]`: the manual, the kind of document, the input size limit and how
    /// warnings count.
    #[serde(default)]
    pub general: GeneralSection,
    /// `[docx]`: which parts of a Word document are read, and how its tracked changes are
    /// taken.
    #[serde(default)]
    pub docx: DocxSection,
    /// `[options]`: the thresholds individual rules read.
    #[serde(default)]
    pub options: OptionsSection,
    /// `[lookup]`: verifying case citations against CourtListener.
    #[serde(default)]
    pub lookup: LookupSection,
    /// `[connect]`: reading documents out of Google Drive, OneDrive and SharePoint.
    #[serde(default)]
    pub connect: ConnectSection,
    /// `[authority]`: the court the document is going to.
    #[serde(default)]
    pub authority: AuthoritySection,
    /// Per-rule severity overrides: `"reporter-series-year" = "error"`.
    #[serde(default)]
    pub severity: BTreeMap<String, String>,
    /// Per-rule manual rule-number overrides: `"reporter-series-year" = "R12.4(b)"`.
    #[serde(default)]
    pub schema_rules: BTreeMap<String, String>,
    /// Extra reporters, merged over the built-in table.
    #[serde(default)]
    pub reporters: Vec<Reporter>,
    /// Extra courts, merged over the built-in table.
    #[serde(default)]
    pub courts: Vec<Court>,
}

/// Which kind of document is being checked.
///
/// The manuals set out two typographic conventions. A practice document — a memorandum,
/// an opinion, a letter — italicises case names and spaces reporter abbreviations. An
/// academic footnote uses ordinary type for the case name of a full citation (ALWD
/// 19.2(a)(2)), and a court filing may close up reporter abbreviations to save words
/// (ALWD 9.2(e)). Getting this wrong makes the typeface and spacing rules fire on every
/// citation in the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DocumentType {
    /// A memorandum, opinion, letter or other practice document.
    #[default]
    Practice,
    /// A brief or other filing, where reporter abbreviations may be closed up.
    Court,
    /// A law review article or other work using academic footnote conventions.
    Academic,
}

impl DocumentType {
    /// The name `[general] document_type` gives this type, and a host reports it by:
    /// `"practice"`, `"court"` or `"academic"`. The synonyms the file also accepts, such
    /// as `"brief"`, are read as one of these three.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            DocumentType::Practice => "practice",
            DocumentType::Court => "court",
            DocumentType::Academic => "academic",
        }
    }

    /// May reporter abbreviations be closed up (`So.2d`)? ALWD 9.2(e).
    #[must_use]
    pub fn allows_closed_reporter_spacing(self) -> bool {
        matches!(self, DocumentType::Court)
    }

    /// Is the case name of a *full* citation set in ordinary type? ALWD 19.2(a)(2).
    #[must_use]
    pub fn full_cite_case_name_is_roman(self) -> bool {
        matches!(self, DocumentType::Academic)
    }
}

/// `[general]`: which manual the document is checked against, what kind of document it
/// is, how large an input may be, and how warnings count.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneralSection {
    /// `"alwd"` (default) or `"bluebook"`.
    #[serde(default)]
    pub schema: String,
    /// `"practice"` (default), `"court"`, or `"academic"`.
    #[serde(default)]
    pub document_type: String,
    /// Refuse inputs larger than this many bytes.
    #[serde(default = "default_max_file_size")]
    pub max_file_size: u64,
    /// Treat every warning as an error for the purpose of the exit code.
    #[serde(default)]
    pub warnings_as_errors: bool,
    /// Suppress warnings entirely.
    #[serde(default)]
    pub no_warnings: bool,
}

fn default_max_file_size() -> u64 {
    64 * 1024 * 1024
}

impl Default for GeneralSection {
    fn default() -> Self {
        GeneralSection {
            schema: "alwd".into(),
            document_type: "practice".into(),
            max_file_size: default_max_file_size(),
            warnings_as_errors: false,
            no_warnings: false,
        }
    }
}

/// `[docx]`: which parts of a Word document are read, how its tracked changes are taken,
/// and how large an archive is refused. Resolved into
/// [`crate::source::docx::DocxOptions`], with `tracked_changes` parsed.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocxSection {
    /// Read the footnotes, each straight after the paragraph that first refers to it. On by
    /// default: legal writing puts most of its citations there.
    #[serde(default = "default_true")]
    pub include_footnotes: bool,
    /// Read the endnotes, in the same way. On by default.
    #[serde(default = "default_true")]
    pub include_endnotes: bool,
    /// Read the page headers, after the body and its notes. Off by default. Each header
    /// part is read once, but a document can hold several with the same text — one for
    /// each section, and for a first or an even page — and each copy reports its findings.
    #[serde(default)]
    pub include_headers: bool,
    /// Read the page footers, after the headers and in the same way. Off by default.
    #[serde(default)]
    pub include_footers: bool,
    /// Read the text of tables, cell by cell. On by default; turned off, the cells are left
    /// out but the notes they refer to are still read.
    #[serde(default = "default_true")]
    pub include_tables: bool,
    /// Read the comments, after everything else. Off by default: a comment is about the
    /// document rather than part of it.
    #[serde(default)]
    pub include_comments: bool,
    /// `"accept"` (default) or `"reject"`.
    #[serde(default)]
    pub tracked_changes: String,
    /// Refuse an archive whose parts declare that they expand beyond this many bytes, so
    /// that a hostile or broken file cannot make the linter do unbounded work. 512 MiB by
    /// default.
    #[serde(default = "default_max_uncompressed")]
    pub max_uncompressed_bytes: u64,
}

fn default_max_uncompressed() -> u64 {
    512 * 1024 * 1024
}

impl Default for DocxSection {
    fn default() -> Self {
        DocxSection {
            include_footnotes: true,
            include_endnotes: true,
            include_headers: false,
            include_footers: false,
            include_tables: true,
            include_comments: false,
            tracked_changes: "accept".into(),
            max_uncompressed_bytes: default_max_uncompressed(),
        }
    }
}

/// Numeric knobs for individual rules. Every rule that uses a threshold reads it from
/// here rather than hard-coding it, so a house style can tune the linter's aggression.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OptionsSection {
    /// Years of slack at each end of a reporter series before complaining. Publication
    /// lags decisions, so a decision in the last year of a series often lands in the next.
    #[serde(default = "d_i32::<1>")]
    pub series_year_tolerance: i32,
    /// Years of slack when comparing a U.S. Reports volume against the parenthetical year.
    #[serde(default = "d_i32::<6>")]
    pub us_volume_year_tolerance: i32,
    /// How many blocks may separate `Id.` from its antecedent before it is called stale.
    #[serde(default = "d_usize::<5>")]
    pub id_max_block_gap: usize,
    /// Word count at which an inline quotation must become a block quotation.
    #[serde(default = "d_usize::<50>")]
    pub block_quote_word_threshold: usize,
    /// Minimum words in a quotation before a missing pincite is reported.
    #[serde(default = "d_usize::<5>")]
    pub quotation_min_words_for_pincite: usize,
    /// How many years after a decision the official reporter citation is assumed to be
    /// available, before `reporter-prefer-official` starts complaining about S. Ct. cites.
    #[serde(default = "d_i32::<3>")]
    pub official_reporter_lag_years: i32,
    /// The current year. Set it explicitly to make `date-future` reproducible in tests.
    #[serde(default)]
    pub current_year: Option<i32>,
    /// Report unrecognised reporters only when the surrounding text looks like a citation
    /// (a case name before it or a year parenthetical after it). Turning this off finds
    /// more, at the cost of false positives in ordinary prose.
    #[serde(default = "default_true")]
    pub require_citation_context: bool,
}

const fn d_i32<const N: i32>() -> i32 {
    N
}
const fn d_usize<const N: usize>() -> usize {
    N
}

impl Default for OptionsSection {
    fn default() -> Self {
        OptionsSection {
            series_year_tolerance: 1,
            us_volume_year_tolerance: 6,
            id_max_block_gap: 5,
            block_quote_word_threshold: 50,
            quotation_min_words_for_pincite: 5,
            official_reporter_lag_years: 3,
            current_year: None,
            require_citation_context: true,
        }
    }
}

/// Which court the document is going to, for [`crate::authority`].
///
/// Naming it switches on the mandatory/persuasive analysis and the authority column of
/// the table of authorities. Without it recite says nothing about precedence, because
/// "persuasive" is only meaningful relative to a forum.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoritySection {
    /// The abbreviation of the court the document will be filed in, as the court table
    /// spells it: `"9th Cir."`, `"S.D.N.Y."`, `"Cal. Ct. App."`.
    #[serde(default)]
    pub court: Option<String>,
}

/// Verification against CourtListener (`crate::lookup`). The API key is never put in a
/// config file: it comes from the `COURT_LISTENER_API_KEY` environment variable, and
/// the lookup runs only when that is set.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LookupSection {
    /// Look citations up when the key is set. Turn off to keep a project offline even
    /// on a machine that has the key.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// The citation-lookup endpoint. Overridable for a self-hosted instance or a test
    /// double.
    #[serde(default = "default_lookup_url")]
    pub url: String,
    /// How long one request may take before it is abandoned.
    #[serde(default = "d_u64::<30_000>")]
    pub timeout_ms: u64,
    /// CourtListener throttles lookups to sixty citations a minute. How long, in total,
    /// recite will wait out that throttle in one run before giving up.
    #[serde(default = "d_u64::<180_000>")]
    pub max_wait_ms: u64,
}

fn default_lookup_url() -> String {
    lookup::DEFAULT_URL.to_string()
}

/// `[connect]`: reading documents out of an online store, when an input is a link.
///
/// The core holds the shape of the section and nothing about the stores: which hosts a
/// file may name, where a token may go and what an answer means are `recite-connect`'s,
/// decided where the link is used — as `[lookup] url` is parsed here and judged by
/// `lookup::choose_endpoint`. No token is ever read from this file.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectSection {
    /// Read Google Drive and Google Docs links. Off unless a configuration turns it on:
    /// reaching a document store is something a project opts into, not something recite
    /// does because a token happens to be in the environment.
    #[serde(default)]
    pub google: bool,
    /// Read OneDrive and SharePoint links. Off by default, for the same reason.
    #[serde(default)]
    pub microsoft: bool,
    /// Another Google API host, for a national cloud. `None` is the provider's default.
    #[serde(default)]
    pub google_api: Option<String>,
    /// Another Microsoft Graph host, for a national cloud. `None` is the default.
    #[serde(default)]
    pub microsoft_graph: Option<String>,
}

const fn d_u64<const N: u64>() -> u64 {
    N
}

impl Default for LookupSection {
    fn default() -> Self {
        LookupSection {
            enabled: true,
            url: default_lookup_url(),
            timeout_ms: 30_000,
            max_wait_ms: 180_000,
        }
    }
}
