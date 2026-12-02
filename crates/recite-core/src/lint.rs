//! The lint driver: read a file, parse it, run the rules, collect a report.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::result;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::data::Tables;
use crate::diagnostic::{self, Diagnostic, Location, Severity};
use crate::error::Result;
use crate::extract::CitationList;
use crate::host::Host;
use crate::lookup::{CiteKey, Cluster, NameMatcher, Verdict};
use crate::parse::{CiteKind, ParsedDocument, Patterns, Scanner};
use crate::rules::{self, ids};
use crate::source::{docx, markdown, plain, Document, SourceFormat};
use crate::table_of_authorities::TableOfAuthorities;
use crate::{extract, table_of_authorities};

/// One document's size, and how long each phase took over it.
///
/// The JSON report carries it as `stats`, with each duration in milliseconds; `--stats`
/// prints the counts of blocks and citations and the timings after a file's findings.
/// The durations are whatever the host measured: see [`Timings`].
#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    /// Blocks the document was read into: paragraphs, notes, table cells and the like.
    pub blocks: usize,
    /// Bytes of text in those blocks, after reading: what the rules read, not the size of
    /// the file.
    pub bytes: usize,
    /// Citations the scan found, of every kind and form, short forms included.
    pub citations: usize,
    /// Reading the bytes into blocks, [`Linter::read`]. Written as `read_ms`.
    #[serde(rename = "read_ms", serialize_with = "ms")]
    pub read: Duration,
    /// Finding the citations, [`Linter::scan`]. Written as `parse_ms`.
    #[serde(rename = "parse_ms", serialize_with = "ms")]
    pub parse: Duration,
    /// Running the rules, [`Linter::check`]. Written as `rules_ms`.
    #[serde(rename = "rules_ms", serialize_with = "ms")]
    pub rules: Duration,
}

fn ms<S: serde::Serializer>(d: &Duration, s: S) -> result::Result<S::Ok, S::Error> {
    s.serialize_f64(d.as_secs_f64() * 1000.0)
}

/// A full case citation an external database could verify — volume, reporter and
/// page — with everything needed to build a diagnostic against it later, after the
/// document itself has been dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseRef {
    /// What is sent to the database, and what its verdict comes back under: the volume,
    /// the reporter in the table's spelling where recite knows it (so `S.Ct.` is looked up
    /// as `S. Ct.`), and the page.
    pub key: CiteKey,
    /// The reporter as the writer spelled it, for messages.
    pub reporter_as_written: String,
    /// recite's own table did not know the reporter; `reporter-unknown` has already
    /// been reported, so a database that does not know it either adds nothing.
    pub reporter_unknown: bool,
    /// The year of decision the citation gives, compared with the one the database
    /// records. `None` where it gives none.
    pub year: Option<i32>,
    /// Where the whole citation is in the document, for a finding about the citation
    /// itself.
    pub location: Location,
    /// The citation's text at `location`, exactly as the document writes it.
    pub snippet: String,
    /// The year alone, for a finding that is about the parenthetical rather than the
    /// citation, with the text exactly as the document writes it.
    pub year_location: Option<Location>,
    /// The year's text at `year_location`, exactly as written; empty when there is no
    /// year.
    pub year_snippet: String,
    /// The case name written before the citation, exactly as the document has it, for
    /// comparison with the name the database records. `None` for a citation with no
    /// name of its own — one continuing a parallel chain, or one in a history phrase.
    pub name: Option<String>,
    /// Where `name` is in the document. `None` exactly when `name` is.
    pub name_location: Option<Location>,
}

/// Where a document came from, when it did not come from disk.
///
/// A host that fetched the bytes from somewhere — a shared drive, a SharePoint library —
/// records it here so that a report can be tied to the revision it was a report of. The
/// core does not know what the origins are; they are strings, and the host that has a
/// clock supplies `fetched_at`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// A short name for where, chosen by the host that fetched the document.
    pub origin: String,
    /// A link back to the document where it lives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The revision that was fetched, as the origin identifies one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// When the origin says the document was last changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// When the bytes were fetched, RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
}

/// What the linter made of one document: its findings, the problems it had reading it,
/// and its size and timings.
///
/// Every output format writes one per file. A host that verifies citations also reads
/// `case_refs`, and adds what the database said through [`Linter::apply_verdicts`].
#[derive(Debug, Clone, Serialize)]
pub struct LintReport {
    /// The document's path as the host gave it, for display, or `<stdin>` when it gave
    /// none.
    pub path: String,
    /// The format the document was read as.
    pub format: SourceFormat,
    /// The findings, in document order and without repeats (see
    /// [`Diagnostic::sort_key`]), as [`Linter::check`] and [`Linter::apply_verdicts`]
    /// leave them.
    pub diagnostics: Vec<Diagnostic>,
    /// Non-fatal problems encountered while reading the file.
    pub warnings: Vec<String>,
    /// The document's size, and how long each phase took.
    pub stats: Stats,
    /// Where the document was fetched from, when a host fetched it. Absent for a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    /// Every full case citation, for [`crate::lookup`]. Not part of the report proper.
    #[serde(skip)]
    pub case_refs: Vec<CaseRef>,
}

impl LintReport {
    /// How many findings are at [`Severity::Error`]. Problems reading the file are
    /// `warnings`, and are not counted.
    #[must_use]
    pub fn errors(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// How many findings are at [`Severity::Warning`]. Not `warnings.len()`: those are
    /// problems reading the file, not findings.
    #[must_use]
    pub fn warnings_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    /// Whether the linter found nothing, at any severity. Problems reading the file do not
    /// count against it.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// How long each phase took.
///
/// The core cannot read a clock, so it does not measure: a host that wants these drives
/// the phases itself — [`Linter::read`], [`Linter::scan`], [`Linter::check`],
/// [`Linter::assemble`] — and times them with whatever clock it has. `Duration::ZERO`
/// throughout means nobody measured, which is what the browser reports, since it times
/// the whole call from JavaScript instead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timings {
    /// Reading the bytes into a [`Document`]: [`Linter::read`].
    pub read: Duration,
    /// Finding the citations: [`Linter::scan`].
    pub parse: Duration,
    /// Running the rules: [`Linter::check`].
    pub rules: Duration,
}

/// A configured linter. Cheap to clone; the tables and compiled regexes are shared.
#[derive(Clone)]
pub struct Linter {
    config: Arc<Config>,
    tables: Arc<Tables>,
    patterns: Arc<Patterns>,
    /// `[options] current_year` if the configuration pinned one, otherwise what the host
    /// measured. Resolved once, here, so that no rule has to know there were two places
    /// it could have come from — and so that nothing needs a fallback that reads a clock.
    year: i32,
}

impl Linter {
    /// A linter that checks under `config`.
    ///
    /// The year a citation's date is measured against is `[options] current_year` when
    /// the configuration pins one, and `host.current_year` otherwise. A configuration
    /// that adds no reporters or courts of its own shares the shipped tables and the
    /// patterns compiled from them, which a process compiles once for each citation
    /// system; one that adds either compiles its own.
    #[must_use]
    pub fn new(config: Config, host: Host) -> Linter {
        let (tables, patterns) = config.build_engine();
        let year = config.options.current_year.unwrap_or(host.current_year);
        Linter {
            config: Arc::new(config),
            tables,
            patterns,
            year,
        }
    }

    /// The configuration this linter checks under. A host reads it for what the linter
    /// does not act on itself: `[general] max_file_size`, `[lookup]`, and whether
    /// warnings fail the run.
    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The reporter and court tables this linter was built with, including anything a
    /// configuration added. A host that describes a citation to a user — naming the
    /// reporter, ordering parallel citations — needs the same table the rules used.
    #[must_use]
    pub fn tables(&self) -> &Arc<Tables> {
        &self.tables
    }

    // -----------------------------------------------------------------------
    // The four phases
    //
    // A host that wants to time the work drives these itself and passes the
    // measurements to `assemble`. A host that does not can use `lint_bytes`.
    // -----------------------------------------------------------------------

    /// Read bytes into a [`Document`]. The first phase.
    ///
    /// # Errors
    ///
    /// Only a `.docx` can fail, as [`docx::parse`] does: with
    /// [`crate::error::ReciteError::Docx`] if `bytes` is not a zip archive, declares more
    /// than `[docx] max_uncompressed_bytes` uncompressed, has no readable
    /// `word/document.xml`, or has one that is not well-formed XML. Markdown and plain text
    /// always read: bytes that are not UTF-8 are replaced rather than refused.
    pub fn read(
        &self,
        bytes: &[u8],
        path: Option<PathBuf>,
        format: SourceFormat,
    ) -> Result<Document> {
        Ok(match format {
            SourceFormat::Docx => docx::parse(bytes, path, &self.config.docx)?,
            SourceFormat::Markdown => markdown::parse(&String::from_utf8_lossy(bytes), path),
            SourceFormat::PlainText => plain::parse(&String::from_utf8_lossy(bytes), path),
        })
    }

    /// Find the citations in a document. The second phase.
    ///
    /// Every route into the rules goes through here, and that is the point: the scanner
    /// carries a setting of its own, and a caller that built one without applying the
    /// configured value would get a different parse — and so different findings — from
    /// the same document.
    #[must_use]
    pub fn scan(&self, doc: &Document) -> ParsedDocument {
        let mut scanner = Scanner::new(&self.patterns, &self.tables);
        scanner.require_citation_context = self.config.options.require_citation_context;
        scanner.scan_document(doc)
    }

    /// Run every rule over a scanned document. The third phase.
    #[must_use]
    pub fn check(&self, doc: &Document, parsed: &ParsedDocument) -> Vec<Diagnostic> {
        rules::run_all(
            &self.config,
            &self.tables,
            &self.patterns,
            self.year,
            doc,
            parsed,
        )
    }

    /// Every full case citation a database could verify, for [`crate::lookup`].
    #[must_use]
    pub fn case_refs(&self, doc: &Document, parsed: &ParsedDocument) -> Vec<CaseRef> {
        case_refs(doc, parsed, &self.tables)
    }

    /// Collect the phases into a report. The fourth and last.
    #[must_use]
    pub fn assemble(
        &self,
        doc: &Document,
        parsed: &ParsedDocument,
        diagnostics: Vec<Diagnostic>,
        timings: Timings,
    ) -> LintReport {
        LintReport {
            path: doc.display_path(),
            format: doc.format,
            stats: Stats {
                blocks: doc.blocks.len(),
                bytes: doc.total_bytes(),
                citations: parsed.citations.len(),
                read: timings.read,
                parse: timings.parse,
                rules: timings.rules,
            },
            warnings: doc.warnings.clone(),
            diagnostics,
            provenance: None,
            case_refs: self.case_refs(doc, parsed),
        }
    }

    // -----------------------------------------------------------------------
    // The phases, run together
    // -----------------------------------------------------------------------

    /// Read and lint, without timing anything.
    ///
    /// There is no `lint_path`: reading a file is the host's job. The command line has
    /// `fsio::lint_path`, which also enforces `[general] max_file_size` and names the
    /// file in a `.docx` error.
    ///
    /// # Errors
    ///
    /// As [`Linter::read`]: only a `.docx` that cannot be read.
    pub fn lint_bytes(
        &self,
        bytes: &[u8],
        path: Option<PathBuf>,
        format: SourceFormat,
    ) -> Result<LintReport> {
        let doc = self.read(bytes, path, format)?;
        Ok(self.lint_document(&doc))
    }

    /// Lint a string as plain text.
    ///
    /// # Errors
    ///
    /// Never: plain text always reads, so this is always `Ok`.
    pub fn lint_str(&self, text: &str, path: Option<PathBuf>) -> Result<LintReport> {
        Ok(self.lint_document(&plain::parse(text, path)))
    }

    /// Lint a document already read.
    #[must_use]
    pub fn lint_document(&self, doc: &Document) -> LintReport {
        let parsed = self.scan(doc);
        let diagnostics = self.check(doc, &parsed);
        self.assemble(doc, &parsed, diagnostics, Timings::default())
    }

    // -----------------------------------------------------------------------
    // Table of authorities
    // -----------------------------------------------------------------------

    /// The table of authorities for a document already read.
    #[must_use]
    pub fn table_of_authorities(&self, doc: &Document) -> TableOfAuthorities {
        // The names the lint stands down on are authorities all the same, and the table
        // lists what `citations` lists.
        let mut parsed = self.scan(doc);
        extract::read_listing_names(doc, &mut parsed, &self.tables);
        let forum = self.config.forum(&self.tables);
        table_of_authorities::build(doc, &parsed, &self.tables, forum.as_ref())
    }

    /// Every citation in a document already read, with what each one is and the
    /// authority it stands for. See [`crate::extract`].
    #[must_use]
    pub fn citations(&self, doc: &Document) -> CitationList {
        let mut parsed = self.scan(doc);
        extract::read_listing_names(doc, &mut parsed, &self.tables);
        let forum = self.config.forum(&self.tables);
        let table_of_authorities =
            table_of_authorities::build(doc, &parsed, &self.tables, forum.as_ref());
        extract::list(doc, &parsed, &self.tables, &table_of_authorities)
    }

    /// Turn the answers from a database lookup into diagnostics on `report`, under this
    /// linter's severities. A citation with no verdict — the lookup stopped early, or the
    /// report belongs to another run — is left alone.
    pub fn apply_verdicts(&self, report: &mut LintReport, verdicts: &BTreeMap<CiteKey, Verdict>) {
        let added = verdict_diagnostics(
            &self.config,
            &self.tables,
            &report.case_refs,
            &report.diagnostics,
            verdicts,
        );
        merge_diagnostics(&mut report.diagnostics, added);
    }
}

/// Fold `added` into `into`, back in document order and without repeats.
fn merge_diagnostics(into: &mut Vec<Diagnostic>, added: Vec<Diagnostic>) {
    if added.is_empty() {
        return;
    }
    into.extend(added);
    diagnostic::sort_and_dedup(into);
}

/// The diagnostics a set of verdicts produces.
///
/// `existing` is what the rules already found, and is read for one decision only:
/// whether `reporter-unknown` has been reported for a citation already, which is what
/// stops the database being quoted back about a reporter recite has itself just
/// rejected.
///
/// Private: both hosts go through [`Linter::apply_verdicts`], which is what keeps the
/// merge into the report in one place.
fn verdict_diagnostics(
    config: &Config,
    tables: &Tables,
    case_refs: &[CaseRef],
    existing: &[Diagnostic],
    verdicts: &BTreeMap<CiteKey, Verdict>,
) -> Vec<Diagnostic> {
    let mut added = Vec::new();
    // The matcher indexes the whole abbreviation table, and this runs on every re-lint
    // once any answers are held — each settings change in the browser — so it is built
    // only when a verdict could put it to use.
    let names = (config.is_enabled(ids::LOOKUP_CASE_NAME_MISMATCH)
        && verdicts
            .values()
            .any(|v| matches!(v, Verdict::Found(Some(_)))))
    .then(|| NameMatcher::new(tables.case_words()));
    for r in case_refs {
        let Some(v) = verdicts.get(&r.key) else {
            continue;
        };
        match v {
            Verdict::Found(Some(cluster)) => {
                if let Some(names) = &names {
                    added.extend(name_mismatch(config, names, r, cluster));
                }
                let (Some(cited), Some(decided), Some(loc)) =
                    (r.year, cluster.year(), r.year_location.as_ref())
                else {
                    continue;
                };
                if cited == decided {
                    continue;
                }
                added.extend(lookup_diagnostic(
                    config,
                    ids::LOOKUP_YEAR_MISMATCH,
                    loc.clone(),
                    r.year_snippet.clone(),
                    format!(
                        "{} was decided in {decided} according to CourtListener, not {cited}",
                        r.key
                    ),
                    Some(decided.to_string()),
                    vec![cluster.describe()],
                ));
            }
            Verdict::Found(None) => {}
            Verdict::NotFound => {
                added.extend(lookup_diagnostic(
                    config,
                    ids::LOOKUP_NOT_FOUND,
                    r.location.clone(),
                    r.snippet.clone(),
                    format!("CourtListener has no opinion at {}", r.key),
                    None,
                    vec![
                        "Either the volume or the page is mistyped, or the opinion is not in \
                         CourtListener's database; check it against the reporter."
                            .to_string(),
                    ],
                ));
            }
            Verdict::Ambiguous(clusters) => {
                added.extend(lookup_diagnostic(
                    config,
                    ids::LOOKUP_AMBIGUOUS,
                    r.location.clone(),
                    r.snippet.clone(),
                    format!(
                        "{} matches {} opinions on CourtListener",
                        r.key,
                        clusters.len()
                    ),
                    None,
                    clusters.iter().map(|c| c.describe()).collect(),
                ));
            }
            Verdict::ReporterUnknown(detail) => {
                // Say nothing only where `reporter-unknown` has actually been
                // reported for this citation. Keying on the table alone hid the
                // finding whenever that rule was off, suppressed by --only, or
                // withheld because the citation lacked the context it requires.
                if already_reported_unknown(existing, r) {
                    continue;
                }
                let mut notes = Vec::new();
                if !detail.is_empty() {
                    notes.push(detail.clone());
                }
                added.extend(lookup_diagnostic(
                    config,
                    ids::LOOKUP_REPORTER_UNKNOWN,
                    r.location.clone(),
                    r.snippet.clone(),
                    format!(
                        "CourtListener does not carry {}, so {} could not be verified",
                        r.reporter_as_written.trim(),
                        r.key
                    ),
                    None,
                    notes,
                ));
            }
        }
    }
    added
}

/// The name the document gives the citation against the one the database records: the
/// finding that catches a citation whose volume and page are real and belong to another
/// case. Compared on the machine, from the name the lookup already returned, so it
/// costs nothing more than the lookup itself and sends nothing more.
fn name_mismatch(
    config: &Config,
    names: &NameMatcher,
    r: &CaseRef,
    cluster: &Cluster,
) -> Option<Diagnostic> {
    let (Some(written), Some(loc)) = (r.name.as_deref(), r.name_location.as_ref()) else {
        return None;
    };
    let recorded = cluster.case_name.trim();
    if recorded.is_empty() || names.agree(written, recorded) {
        return None;
    }
    lookup_diagnostic(
        config,
        ids::LOOKUP_CASE_NAME_MISMATCH,
        loc.clone(),
        written.to_string(),
        format!(
            "CourtListener records {} as {recorded}, not {}",
            r.key,
            written.trim()
        ),
        None,
        vec![
            cluster.describe(),
            "Either the citation points at a different case from the one named, or the \
             name is written in a form the comparison does not recognise; check both \
             against the reporter."
                .to_string(),
        ],
    )
}

fn lookup_diagnostic(
    config: &Config,
    rule: &'static str,
    location: Location,
    snippet: String,
    message: String,
    suggestion: Option<String>,
    notes: Vec<String>,
) -> Option<Diagnostic> {
    if !config.is_enabled(rule) {
        return None;
    }
    Some(Diagnostic {
        rule: rule.to_string(),
        severity: config.severity(rule),
        message,
        schema_rule: config.schema_rule(rule),
        location,
        snippet,
        suggestion,
        notes,
    })
}

/// Every full case citation a database could resolve, once each.
///
/// A function of the document, its parse and the tables, and nothing else.
/// [`Linter::case_refs`] is this with the linter's own tables.
pub fn case_refs(doc: &Document, parsed: &ParsedDocument, tables: &Tables) -> Vec<CaseRef> {
    let mut refs = Vec::new();
    for cite in &parsed.citations {
        let CiteKind::Case(c) = &cite.kind else {
            continue;
        };
        if !c.resolvable() {
            continue;
        }
        let Some(page) = &c.page else {
            continue;
        };
        let Some(location) = doc.locate(cite.block, cite.start..cite.end) else {
            continue;
        };
        let snippet = doc.blocks[cite.block].text[location.start..location.end].to_string();
        let year_location = c
            .year
            .as_ref()
            .and_then(|y| doc.locate(cite.block, y.start..y.end));
        // The name as the writer gave it. A short-form party name (`Roe` alone) is not
        // the case's name and is not compared.
        let name_location = c
            .name
            .as_ref()
            .filter(|_| !c.name_is_short)
            .and_then(|n| doc.locate(cite.block, n.start..n.end));
        // The table's own spelling when the reporter is known, so that `S.Ct.` and
        // `F.3rd` are looked up as `S. Ct.` and `F.3d`.
        let known = tables.reporter(&c.reporter.value);
        refs.push(CaseRef {
            key: CiteKey {
                volume: c.volume.value,
                reporter: match known {
                    Some((r, _)) => r.abbrev.clone(),
                    None => c.reporter.value.trim().to_string(),
                },
                page: page.value,
            },
            reporter_as_written: c.reporter.value.clone(),
            reporter_unknown: known.is_none(),
            year: c.year.as_ref().map(|y| y.value),
            location,
            snippet,
            year_location: year_location.clone(),
            year_snippet: year_location
                .map(|l| doc.blocks[cite.block].text[l.start..l.end].to_string())
                .unwrap_or_default(),
            name: name_location
                .as_ref()
                .map(|l| doc.blocks[cite.block].text[l.start..l.end].to_string()),
            name_location,
        });
    }
    refs
}

/// Has recite's own `reporter-unknown` rule already reported this citation's reporter?
///
/// The two findings say the same thing from different authorities, so only one of them
/// should appear; but the offline rule does not fire in every case where the table lacks
/// the reporter, and where it stays silent the database's answer is the only warning the
/// reader gets.
fn already_reported_unknown(existing: &[Diagnostic], r: &CaseRef) -> bool {
    existing.iter().any(|d| {
        d.rule == ids::REPORTER_UNKNOWN
            && d.location.block == r.location.block
            && d.location.start < r.location.end
            && r.location.start < d.location.end
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lint(text: &str) -> Vec<Diagnostic> {
        let mut cfg = Config::default();
        cfg.options.current_year = Some(2026);
        Linter::new(cfg, Host::in_year(2026))
            .lint_str(text, None)
            .unwrap()
            .diagnostics
    }

    fn rules_fired(text: &str) -> Vec<String> {
        let mut v: Vec<String> = lint(text).into_iter().map(|d| d.rule).collect();
        v.sort();
        v.dedup();
        v
    }

    #[test]
    fn a_correct_citation_is_clean() {
        assert_eq!(
            rules_fired("Roe v. Wade, 410 U.S. 113, 164 (1973)."),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_headline_series_warning() {
        let r = rules_fired("Doe v. Roe, 400 F.2d 100 (7th Cir. 2005).");
        assert!(r.contains(&"reporter-series-year".to_string()), "{r:?}");
    }

    #[test]
    fn case_refs_carry_every_full_citation_once_each() {
        let mut cfg = Config::default();
        cfg.options.current_year = Some(2026);
        let linter = Linter::new(cfg, Host::in_year(2026));
        let text = "Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165. Roe, 410 U.S. at 166.\n\n\
                    Doe v. Roe, 400 F.3rd 100 (7th Cir. 2005); Bad v. Worse, 5 Zzz. 9 (1999); \
                    Pub. v. Dom., 2019 OK 39.";
        let report = linter.lint_str(text, None).unwrap();
        let keys: Vec<String> = report.case_refs.iter().map(|r| r.key.to_string()).collect();
        // Short forms, public domain citations: not looked up. Known reporters go out
        // in the table's spelling; unknown ones as written.
        assert_eq!(keys, ["410 U.S. 113", "400 F.3d 100", "5 Zzz. 9"]);
        assert!(!report.case_refs[1].reporter_unknown);
        assert!(report.case_refs[2].reporter_unknown);
        assert_eq!(report.case_refs[0].year, Some(1973));
        assert_eq!(
            report.case_refs[0].snippet,
            "Roe v. Wade, 410 U.S. 113, 164 (1973)"
        );
        let y = report.case_refs[0].year_location.as_ref().unwrap();
        assert_eq!(&text[y.start..y.end], "1973");
        assert_eq!((y.line, y.column), (Some(1), Some(33)));
    }

    #[test]
    fn verdicts_become_diagnostics_under_the_configured_severity() {
        let mut cfg = Config::parse_str(
            "[severity]\n\"lookup-not-found\" = \"error\"\n\"lookup-ambiguous\" = \"off\"\n",
            None,
        )
        .unwrap();
        cfg.options.current_year = Some(2026);
        let linter = Linter::new(cfg, Host::in_year(2026));
        let text = "Roe v. Wade, 410 U.S. 999 (1973). Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). \
                    Smith v. Jones, 100 F.3d 1 (1st Cir. 1996). Bad v. Worse, 5 Zzz. 9 (1999). \
                    Fine v. Fine, 300 F.3d 1 (7th Cir. 2002).";
        let mut report = linter.lint_str(text, None).unwrap();
        let before: Vec<String> = report.diagnostics.iter().map(|d| d.rule.clone()).collect();
        let cluster = |name: &str, date: &str| Cluster {
            case_name: name.into(),
            date_filed: date.into(),
            date_is_approximate: false,
            url: "https://www.courtlistener.com/opinion/1/x/".into(),
            citations: Vec::new(),
        };
        let mut verdicts = BTreeMap::new();
        verdicts.insert(CiteKey::new(410, "U.S.", 999), Verdict::NotFound);
        verdicts.insert(
            CiteKey::new(400, "F.3d", 100),
            Verdict::Found(Some(cluster("Doe v. Roe", "2004-12-30"))),
        );
        verdicts.insert(
            CiteKey::new(100, "F.3d", 1),
            Verdict::Ambiguous(vec![
                cluster("A v. B", "1996-01-01"),
                cluster("C v. D", "1996-01-01"),
            ]),
        );
        verdicts.insert(
            CiteKey::new(5, "Zzz.", 9),
            Verdict::ReporterUnknown("Zzz. is not a reporter we know".into()),
        );
        verdicts.insert(
            CiteKey::new(300, "F.3d", 1),
            Verdict::Found(Some(cluster("Fine v. Fine", "2002-06-01"))),
        );
        linter.apply_verdicts(&mut report, &verdicts);
        let lookups: Vec<&Diagnostic> = report
            .diagnostics
            .iter()
            .filter(|d| d.rule.starts_with("lookup-"))
            .collect();
        assert_eq!(lookups.len(), 2, "{lookups:#?}");
        let nf = lookups
            .iter()
            .find(|d| d.rule == "lookup-not-found")
            .unwrap();
        assert_eq!(nf.severity, Severity::Error);
        assert_eq!(nf.schema_rule, "CourtListener");
        assert_eq!(nf.snippet, "Roe v. Wade, 410 U.S. 999 (1973)");
        assert!(nf.message.contains("410 U.S. 999"), "{}", nf.message);
        let ym = lookups
            .iter()
            .find(|d| d.rule == "lookup-year-mismatch")
            .unwrap();
        assert_eq!(ym.snippet, "2005");
        assert_eq!(ym.suggestion.as_deref(), Some("2004"));
        assert!(ym.notes[0].contains("Doe v. Roe"), "{:?}", ym.notes);
        // Ambiguous was switched off; the unknown reporter was already reported by
        // recite's own rule; Fine v. Fine matched with the right year.
        assert!(before.contains(&"reporter-unknown".to_string()));
        assert!(lookups.iter().all(|d| d.rule != "lookup-reporter-unknown"));
        for w in report.diagnostics.windows(2) {
            assert!(w[0] <= w[1], "not sorted after the merge");
        }
        // Applying the same verdicts again adds nothing.
        let n = report.diagnostics.len();
        linter.apply_verdicts(&mut report, &verdicts);
        assert_eq!(report.diagnostics.len(), n);
    }

    #[test]
    fn a_name_that_is_not_the_one_at_the_citation_is_reported() {
        let mut cfg = Config::default();
        cfg.options.current_year = Some(2026);
        let linter = Linter::new(cfg, Host::in_year(2026));
        // The first is the shape of an invented citation: a real page, another case's.
        // The second is the same case under the reporter's fuller name. The third is a
        // short form, which carries a party name rather than a case name.
        let text = "Doe v. Roe, 410 U.S. 113 (1973). Brown v. Bd. of Educ., 347 U.S. 483 (1954). \
                    Roe, 410 U.S. at 120.";
        let mut report = linter.lint_str(text, None).unwrap();
        let cluster = |name: &str| Cluster {
            case_name: name.into(),
            date_filed: String::new(),
            date_is_approximate: false,
            url: String::new(),
            citations: Vec::new(),
        };
        let mut verdicts = BTreeMap::new();
        verdicts.insert(
            CiteKey::new(410, "U.S.", 113),
            Verdict::Found(Some(cluster("Roe v. Wade"))),
        );
        verdicts.insert(
            CiteKey::new(347, "U.S.", 483),
            Verdict::Found(Some(cluster("Brown v. Board of Education of Topeka"))),
        );
        linter.apply_verdicts(&mut report, &verdicts);
        let names: Vec<&Diagnostic> = report
            .diagnostics
            .iter()
            .filter(|d| d.rule == "lookup-case-name-mismatch")
            .collect();
        assert_eq!(names.len(), 1, "{names:#?}");
        assert_eq!(names[0].snippet, "Doe v. Roe");
        assert_eq!(names[0].severity, Severity::Warning);
        assert_eq!(names[0].schema_rule, "CourtListener");
        assert_eq!(
            names[0].message,
            "CourtListener records 410 U.S. 113 as Roe v. Wade, not Doe v. Roe"
        );
        assert!(names[0].suggestion.is_none());
        assert!(
            names[0].notes[0].contains("Roe v. Wade"),
            "{:?}",
            names[0].notes
        );
        // A record with no name says nothing about the writer's.
        verdicts.insert(
            CiteKey::new(410, "U.S.", 113),
            Verdict::Found(Some(cluster(""))),
        );
        let mut again = linter.lint_str(text, None).unwrap();
        linter.apply_verdicts(&mut again, &verdicts);
        assert!(again
            .diagnostics
            .iter()
            .all(|d| d.rule != "lookup-case-name-mismatch"));
    }

    #[test]
    fn diagnostics_are_sorted_and_stable() {
        let text = "Doe v. Roe, 400 F.2d 100 (S.D.N.Y 2005). Id.. at 98.";
        let a = lint(text);
        let b = lint(text);
        assert_eq!(a, b);
        for w in a.windows(2) {
            assert!(w[0] <= w[1]);
        }
    }
}
