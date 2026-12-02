//! Helpers shared by the integration tests. Each test binary uses a subset of them.
// `allow` and not `expect`: which helpers go unused differs from one test binary to the
// next, so an expectation would be unfulfilled in whichever binary uses them all.
#![allow(dead_code, reason = "each test binary uses a subset of these helpers")]

use std::collections::BTreeSet;

use serde::Deserialize;

use recite::catalog::Schema;
use recite::source::SourceFormat;
use recite::{Config, Host, Linter};

/// The year every test lints under, pinned so that a citation from the 1990s never
/// drifts into `date-future` as the calendar moves on.
pub const YEAR: i32 = 2026;

/// `tests/data/corpus.toml`: the ALWD behavioural contract.
pub const CORPUS_TOML: &str = include_str!("../data/corpus.toml");

/// A linter under the default schema.
pub fn linter() -> Linter {
    linter_for(Config::default())
}

/// A linter under `schema`.
pub fn linter_under(schema: Schema) -> Linter {
    let mut cfg = Config::default();
    cfg.set_schema(schema);
    linter_for(cfg)
}

/// A linter over `cfg`, in the pinned year.
pub fn linter_for(cfg: Config) -> Linter {
    Linter::new(cfg, Host::in_year(YEAR))
}

/// A corpus file: `tests/data/*.toml`.
#[derive(Deserialize)]
pub struct Corpus {
    pub check: Vec<Check>,
}

/// One entry of a corpus. The ALWD corpus states `expect` and, for the handful of forms
/// the manuals disagree on, `schema`; the per-manual corpora also record what the manual
/// says of the form, in `verdict`, `rule`, `illustrates` and `gap`.
#[derive(Deserialize)]
pub struct Check {
    pub id: String,
    pub text: String,
    /// The exact set of rules that must fire.
    #[serde(default)]
    pub expect: Vec<String>,
    /// `"alwd"` when the expectation holds only under the default schema.
    #[serde(default)]
    pub schema: Option<String>,
    /// `"correct"` where the manual gives this as the form to follow, `"incorrect"` where
    /// it is the form to avoid. A claim about the manual, recorded independently of what
    /// recite does; it is what makes `gap` mean something. `tests/schemas.rs` refuses a
    /// per-manual entry without one.
    #[serde(default)]
    pub verdict: Option<String>,
    #[serde(default)]
    pub rule: String,
    #[serde(default)]
    pub illustrates: String,
    /// Present only where the manual's own example disagrees with the manual's own rule,
    /// or with what recite can model; says which.
    #[serde(default)]
    pub gap: Option<String>,
}

pub fn parse_corpus(raw: &str) -> Corpus {
    toml::from_str(raw).expect("corpus is malformed")
}

/// A corpus text as the linter sees it. ` ... ` is the corpora's shorthand for "and
/// then, later": a paragraph break. Every corpus driver reads a text through this, so
/// they all lint the same document.
pub fn expand(text: &str) -> String {
    text.replace(" ... ", "\n\n")
}

/// The rule ids that fire on `text`, linted as plain text.
pub fn fired(linter: &Linter, text: &str) -> BTreeSet<String> {
    linter
        .lint_str(&expand(text), None)
        .expect("linting a string cannot fail")
        .diagnostics
        .into_iter()
        .map(|d| d.rule)
        .collect()
}

/// The distinct rule ids that fire on `bytes` read as `format`, sorted.
pub fn rules_in(linter: &Linter, bytes: &[u8], format: SourceFormat) -> Vec<String> {
    let mut v: Vec<String> = linter
        .lint_bytes(bytes, None, format)
        .expect("a well-formed document lints")
        .diagnostics
        .into_iter()
        .map(|d| d.rule)
        .collect();
    v.sort();
    v.dedup();
    v
}
