//! Diagnostics: severity, rule identity, source location, and rendering payload.

use std::cmp::Ordering;
use std::fmt;
use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

/// How serious a finding is.
///
/// The project convention is deliberately conservative:
///
/// * [`Severity::Error`] is reserved for things that are *unambiguously* wrong under
///   the configured schema — a pincite that precedes the first page of the opinion,
///   a `U.S.C.` title that does not exist, `Id.` with no antecedent.
/// * [`Severity::Warning`] covers deviations from convention, style preferences that
///   ALWD states but that reasonable documents violate, and heuristics that can produce
///   a false positive (an unrecognised reporter, a reporter series that looks wrong for
///   the year of the decision).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Rule is disabled; never emitted, only used by configuration.
    Off,
    /// Advisory. Style deviation or a heuristic that may misfire.
    Warning,
    /// Unambiguously incorrect under the active schema.
    Error,
}

impl Severity {
    /// The severity's name in lower case, as configuration files and reports spell it:
    /// `"off"`, `"warning"` or `"error"`. [`Severity::parse`] reads it back.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Off => "off",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }

    /// The severity a configuration value names, ignoring case and surrounding
    /// whitespace. Each level has aliases: `off`, `allow`, `ignore` or `none`; `warn` or
    /// `warning`; `error`, `err` or `deny`. `None` for anything else.
    #[must_use]
    pub fn parse(s: &str) -> Option<Severity> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "allow" | "ignore" | "none" => Some(Severity::Off),
            "warn" | "warning" => Some(Severity::Warning),
            "error" | "err" | "deny" => Some(Severity::Error),
            _ => None,
        }
    }
}

impl Display for Severity {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where in a document a diagnostic points.
///
/// `block` indexes [`crate::source::Document::blocks`]; `start..end` is a byte range into
/// that block's normalised text. `line`/`column` are 1-based positions in the *original*
/// file and are only meaningful for plain-text-like inputs (they are `None` for `.docx`,
/// which has no stable line concept).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// Index of the block the span is in, into [`crate::source::Document::blocks`].
    pub block: usize,
    /// Human-readable description of the block, e.g. `"paragraph 12"` or `"footnote 4"`.
    pub block_label: String,
    /// Byte offset into the block's normalised text at which the span begins, on a
    /// character boundary.
    pub start: usize,
    /// Byte offset into the block's normalised text at which the span ends, exclusive and
    /// on a character boundary. Never less than `start`.
    pub end: usize,
    /// 1-based line of `start` in the original file. `None`, and absent from JSON, where
    /// the format has no lines: a `.docx`, or a reading made by another module, such as
    /// the PDF reader.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// 1-based column of `start` on that line, counted in characters rather than bytes so
    /// that it agrees with an editor. `None` whenever `line` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}

/// A single finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Stable kebab-case rule identifier, e.g. `"reporter-series-year"`.
    pub rule: String,
    /// How serious the finding is: the rule's severity under the configuration in force.
    /// Never [`Severity::Off`], since a rule that is off reports nothing.
    pub severity: Severity,
    /// One-line description of what is wrong, specific to this occurrence.
    pub message: String,
    /// The rule number in the active citation schema, e.g. `"ALWD 9.2(b)"`.
    pub schema_rule: String,
    /// Where in the document the finding points. `snippet` is the text it spans.
    pub location: Location,
    /// The exact text that triggered the diagnostic.
    pub snippet: String,
    /// A concrete replacement, when one can be derived mechanically.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    /// Extra context lines shown under the primary message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Diagnostic {
    /// Deterministic ordering: document position first, then rule id, so that output is
    /// stable across runs and across parallel file processing.
    #[must_use]
    pub fn sort_key(&self) -> (usize, usize, usize, &str) {
        (
            self.location.block,
            self.location.start,
            self.location.end,
            self.rule.as_str(),
        )
    }
}

/// Put `diagnostics` in document order and drop repeats: two rules saying the same
/// thing about the same span appear once.
pub(crate) fn sort_and_dedup(diagnostics: &mut Vec<Diagnostic>) {
    diagnostics.sort();
    diagnostics
        .dedup_by(|a, b| a.rule == b.rule && a.location == b.location && a.message == b.message);
}

impl PartialOrd for Diagnostic {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Diagnostic {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}
