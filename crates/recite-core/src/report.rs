//! Output formats.

use std::io;
use std::io::Write;

use serde::Serialize;

use crate::authority::Authority;
use crate::catalog::Catalog;
use crate::config::Config;
use crate::diagnostic::Severity;
use crate::extract::CitationList;
use crate::lint::LintReport;
use crate::lookup::Outcome;
use crate::table_of_authorities::TableOfAuthorities;

/// The form a report or a listing is written in: what `--format` chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Text for a person at a terminal: each finding with its location, rule, message and
    /// snippet, then a summary line. Coloured where [`Style`] says so.
    Human,
    /// One JSON document for another program to read: the version, the entries, the
    /// files that could not be read and, for a report, the summary.
    Json,
    /// GitHub Actions workflow commands, `::error` and `::warning`, which the runner shows
    /// as annotations on the lines they name. A listing has nothing to annotate, and is
    /// written as [`Format::Human`] writes it.
    Github,
}

impl Format {
    /// The format a `--format` value names, ignoring case and surrounding whitespace:
    /// `human` (or `text`, `pretty`), `json`, or `github` (or `gh`). `None` for anything
    /// else.
    #[must_use]
    pub fn parse(s: &str) -> Option<Format> {
        match s.trim().to_ascii_lowercase().as_str() {
            "human" | "text" | "pretty" => Some(Format::Human),
            "json" => Some(Format::Json),
            "github" | "gh" => Some(Format::Github),
            _ => None,
        }
    }
}

/// How the readable forms are dressed: whether they carry ANSI colour.
///
/// JSON and the GitHub annotations are written plain, whatever this says.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    /// Whether to wrap text in ANSI escape sequences for colour and weight. The host
    /// decides: `recite-cli` sets it for a terminal unless `NO_COLOR` is set, or as
    /// `--color` says.
    pub color: bool,
}

impl Style {
    const RESET: &'static str = "\u{1b}[0m";
    const BOLD: &'static str = "\u{1b}[1m";
    const DIM: &'static str = "\u{1b}[2m";
    const RED: &'static str = "\u{1b}[31m";
    const YELLOW: &'static str = "\u{1b}[33m";
    const CYAN: &'static str = "\u{1b}[36m";
    const GREEN: &'static str = "\u{1b}[32m";

    fn wrap(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("{code}{s}{}", Self::RESET)
        } else {
            s.to_string()
        }
    }
    /// `s` in bold, for what the eye should find first: a finding's location, a heading.
    /// As it is when `color` is off.
    #[must_use]
    pub fn bold(&self, s: &str) -> String {
        self.wrap(Self::BOLD, s)
    }
    /// `s` dimmed, for what is secondary: a path, a note, the statistics line. As it is
    /// when `color` is off.
    #[must_use]
    pub fn dim(&self, s: &str) -> String {
        self.wrap(Self::DIM, s)
    }
    /// The severity's name as it heads a finding: `error` in red and `warning` in yellow
    /// when `color` is on. `off` is never coloured, since nothing is reported at it.
    #[must_use]
    pub fn severity(&self, sev: Severity) -> String {
        match sev {
            Severity::Error => self.wrap(Self::RED, "error"),
            Severity::Warning => self.wrap(Self::YELLOW, "warning"),
            Severity::Off => "off".to_string(),
        }
    }
    /// `s` in cyan, for what a finding cites: the manual's rule number and topic. As it is
    /// when `color` is off.
    #[must_use]
    pub fn cyan(&self, s: &str) -> String {
        self.wrap(Self::CYAN, s)
    }
    /// Mandatory authority reads as the strong one; persuasive is merely advisory.
    #[must_use]
    pub fn authority(&self, a: Authority) -> String {
        match a {
            Authority::Mandatory => self.wrap(Self::GREEN, a.label()),
            Authority::Conditional => self.wrap(Self::CYAN, a.label()),
            Authority::Persuasive => self.wrap(Self::YELLOW, a.label()),
            Authority::Unknown => self.dim(a.label()),
        }
    }
}

/// A file the tool could not read at all — distinct from a file with findings.
#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    /// The input as the run named it: a file or directory path, `<stdin>`, or a link to
    /// a cloud document.
    pub path: String,
    /// What went wrong, without the path, which `path` already gives.
    pub error: String,
}

/// What a CourtListener lookup did, when one ran. Counts are of distinct citations, so
/// a case cited ten times is one lookup.
#[derive(Debug, Clone, Default, Serialize)]
pub struct LookupSummary {
    /// The database the citations went to, as a lowercase key. Both constructors set
    /// `"courtlistener"`.
    pub provider: &'static str,
    /// Distinct citations sent, whether or not an answer came back.
    pub queried: usize,
    /// How many of them got an answer. Lower than `queried` when the lookup stopped
    /// partway; the answers it did get are still applied.
    pub answered: usize,
    /// Citations that matched exactly one opinion.
    pub found: usize,
    /// Citations at whose volume and page the database has no opinion, though it knows
    /// the reporter.
    pub not_found: usize,
    /// Citations that matched more than one opinion.
    pub ambiguous: usize,
    /// Citations in a reporter the database does not carry, so that it could say nothing
    /// either way. With `found`, `not_found` and `ambiguous`, this sums to `answered`.
    pub unverifiable: usize,
    /// Wall-clock time in the lookup, which usually dominates a run that does one.
    pub elapsed_ms: f64,
    /// Files whose own configuration switched the lookup off, so their citations were
    /// never sent.
    #[serde(skip_serializing_if = "is_zero")]
    pub files_opted_out: usize,
    /// Why the lookup stopped, if it did. A lookup that stops is a tool error: the
    /// run exits 2, and the report says so here rather than reading as verified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl LookupSummary {
    /// A lookup that never ran because recite would not send the credential where it
    /// was pointed.
    #[must_use]
    pub fn refused(error: String) -> LookupSummary {
        LookupSummary {
            provider: "courtlistener",
            error: Some(error),
            ..LookupSummary::default()
        }
    }

    /// The summary of a lookup that ran: `queried` distinct citations sent, the verdicts
    /// and any error in `outcome`, `elapsed_ms` as the host timed it, and the number of
    /// files whose configuration switched the lookup off. A lookup that stopped partway
    /// counts the answers it did get, and says in `error` why it stopped.
    #[must_use]
    pub fn from_outcome(
        queried: usize,
        outcome: &Outcome,
        elapsed_ms: f64,
        files_opted_out: usize,
    ) -> LookupSummary {
        use crate::lookup::Verdict;
        let mut s = LookupSummary {
            provider: "courtlistener",
            queried,
            elapsed_ms,
            files_opted_out,
            error: outcome.error.as_ref().map(|e| e.message_without_path()),
            ..LookupSummary::default()
        };
        for v in outcome.verdicts.values() {
            match v {
                Verdict::Found(_) => s.found += 1,
                Verdict::NotFound => s.not_found += 1,
                Verdict::Ambiguous(_) => s.ambiguous += 1,
                Verdict::ReporterUnknown(_) => s.unverifiable += 1,
            }
        }
        s.answered = outcome.verdicts.len();
        s
    }
}

/// The totals of a run, written after its reports: the readable form's summary line, the
/// `failures` and `summary` members of the JSON document, and the GitHub annotations for
/// files that could not be read and for a lookup that failed.
pub struct Summary {
    /// Files linted, one per report. A file that could not be read is in `failures`
    /// instead.
    pub files: usize,
    /// Findings at [`Severity::Error`], across every report.
    pub errors: usize,
    /// Findings at [`Severity::Warning`], across every report. Problems reading a file
    /// are not findings, and are not counted.
    pub warnings: usize,
    /// Citations found, across every report.
    pub citations: usize,
    /// Bytes of text linted, across every report: the text read out of each file, not
    /// the files' sizes.
    pub bytes: usize,
    /// Wall-clock time of the whole run in milliseconds, as the host measured it; the
    /// core has no clock. [`Summary::empty`] starts it at zero.
    pub elapsed_ms: f64,
    /// Files that could not be read; they appear in every output format, not only on
    /// stderr, so a CI step parsing the report cannot mistake a lost file for a clean one.
    pub failures: Vec<Failure>,
    /// `None` when no lookup ran — no key, `--offline`, or `[lookup] enabled = false`.
    pub lookup: Option<LookupSummary>,
}

/// The [`Summary`] of `reports`, all held at once, with the files that could not be read,
/// the run's wall-clock time and the lookup, if one ran.
///
/// This is the batch form, for a run that holds every report before it writes any: one
/// with a lookup, which needs every file's citations first. A run that writes each
/// report as it is done counts into [`Summary::empty`] with [`Summary::add`] instead.
#[must_use]
pub fn summarise(
    reports: &[LintReport],
    failures: Vec<Failure>,
    elapsed_ms: f64,
    lookup: Option<LookupSummary>,
) -> Summary {
    Summary {
        files: reports.len(),
        errors: reports.iter().map(|r| r.errors()).sum(),
        warnings: reports.iter().map(|r| r.warnings_count()).sum(),
        citations: reports.iter().map(|r| r.stats.citations).sum(),
        bytes: reports.iter().map(|r| r.stats.bytes).sum(),
        elapsed_ms,
        failures,
        lookup,
    }
}

/// Escape a value for a GitHub workflow-command property (`file=`, `title=`), per the
/// runner's own rules: `%`, `\r`, `\n`, `:` and `,` are all significant.
fn gh_property(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace(':', "%3A")
        .replace(',', "%2C")
}

/// Escape a GitHub workflow-command message: `%`, `\r` and `\n` only.
fn gh_message(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Write every report and then the summary, in `format`: [`Reports`], for a run that
/// already holds them all.
///
/// `config` names the manual in the readable summary line, unless `mixed_schemas` says
/// the files were checked under more than one. `show_stats` adds each file's block and
/// citation counts and phase timings to the readable form, as `--stats` does.
///
/// # Errors
///
/// The I/O error of the first write to `out` that fails.
#[expect(
    clippy::too_many_arguments,
    reason = "the command line calls it with what it has; a struct of these would be built only to be taken apart"
)]
pub fn write_reports(
    out: &mut dyn Write,
    reports: &[LintReport],
    config: &Config,
    format: Format,
    style: Style,
    summary: &Summary,
    show_stats: bool,
    mixed_schemas: bool,
) -> io::Result<()> {
    let mut w = Reports::begin(out, format)?;
    for r in reports {
        w.entry(&render_report(r, format, style, show_stats)?)?;
    }
    w.finish(summary, config, style, mixed_schemas)
}

/// What one report adds to the [`Summary`], counted on the thread that linted it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Counts {
    /// Findings at [`Severity::Error`].
    pub errors: usize,
    /// Findings at [`Severity::Warning`].
    pub warnings: usize,
    /// Citations the scan found in the document.
    pub citations: usize,
    /// Bytes of the document's text, as `Summary::bytes` counts them.
    pub bytes: usize,
}

impl Counts {
    /// What `report` adds to the summary, taken as soon as it is linted so that the
    /// report itself can be rendered and dropped.
    #[must_use]
    pub fn of(report: &LintReport) -> Counts {
        Counts {
            errors: report.errors(),
            warnings: report.warnings_count(),
            citations: report.stats.citations,
            bytes: report.stats.bytes,
        }
    }
}

impl Summary {
    /// A summary to count reports into one at a time, as they are written.
    #[must_use]
    pub fn empty() -> Summary {
        Summary {
            files: 0,
            errors: 0,
            warnings: 0,
            citations: 0,
            bytes: 0,
            elapsed_ms: 0.0,
            failures: Vec::new(),
            lookup: None,
        }
    }

    /// Count one more file into the totals, with what `c` counted in it.
    pub fn add(&mut self, c: Counts) {
        self.files += 1;
        self.errors += c.errors;
        self.warnings += c.warnings;
        self.citations += c.citations;
        self.bytes += c.bytes;
    }
}

/// The reports, written one at a time, and the summary after them.
///
/// Nothing in one file's findings depends on another's, so a run that does no lookup
/// across them (`--offline`, or no key) can write each as it is done and hold only the
/// files it is reading: linting a whole document store no longer needs the memory of
/// every finding in it at once. Each entry is rendered by [`render_report`], on whatever
/// thread linted it.
pub struct Reports<'out> {
    out: &'out mut dyn Write,
    format: Format,
    entries: usize,
}

impl<'out> Reports<'out> {
    /// Start writing reports to `out` in `format`. For JSON this writes the opening of the
    /// document, the version and the start of the `files` array; the other formats write
    /// nothing until the first entry.
    ///
    /// # Errors
    ///
    /// The I/O error of writing the opening to `out`. The other formats cannot fail here.
    pub fn begin(out: &'out mut dyn Write, format: Format) -> io::Result<Self> {
        if format == Format::Json {
            write!(
                out,
                "{{\n  \"version\": {},\n  \"files\": [",
                serde_json::to_string(env!("CARGO_PKG_VERSION"))?
            )?;
        }
        Ok(Reports {
            out,
            format,
            entries: 0,
        })
    }

    /// Write one report, as [`render_report`] rendered it, after the separator JSON needs
    /// between entries. `rendered` is written as it is, so it must be in the format this
    /// writer began with.
    ///
    /// # Errors
    ///
    /// The I/O error of the first write to `out` that fails.
    pub fn entry(&mut self, rendered: &str) -> io::Result<()> {
        if self.format == Format::Json {
            if self.entries > 0 {
                self.out.write_all(b",")?;
            }
            self.out.write_all(b"\n")?;
        }
        self.out.write_all(rendered.as_bytes())?;
        self.entries += 1;
        Ok(())
    }

    /// Write `summary` after the last entry, and close the document.
    ///
    /// The readable form prints the summary line, naming the manual from `config` unless
    /// `mixed_schemas` says there was more than one, and a second line for the lookup
    /// when one ran. JSON closes the `files` array and adds the `failures` and `summary`
    /// members. GitHub gets an `::error` annotation for each file that could not be read,
    /// and one for a lookup that failed.
    ///
    /// # Errors
    ///
    /// The I/O error of the first write to `out` that fails.
    pub fn finish(
        self,
        summary: &Summary,
        config: &Config,
        style: Style,
        mixed_schemas: bool,
    ) -> io::Result<()> {
        match self.format {
            Format::Human => write_human_summary(self.out, config, style, summary, mixed_schemas),
            Format::Json => {
                if self.entries > 0 {
                    self.out.write_all(b"\n  ")?;
                }
                let tail = serde_json::json!({
                    "files": summary.files,
                    "errors": summary.errors,
                    "warnings": summary.warnings,
                    "citations": summary.citations,
                    "bytes": summary.bytes,
                    "elapsed_ms": summary.elapsed_ms,
                    "unreadable_files": summary.failures.len(),
                    "lookup": summary.lookup,
                });
                let failures = indented(&serde_json::to_string_pretty(&summary.failures)?, 2);
                let tail = indented(&serde_json::to_string_pretty(&tail)?, 2);
                writeln!(
                    self.out,
                    "],\n  \"failures\": {},\n  \"summary\": {}\n}}",
                    failures.trim_start(),
                    tail.trim_start()
                )
            }
            Format::Github => write_github_summary(self.out, summary),
        }
    }
}

/// One report, as a [`Reports`] entry.
///
/// # Errors
///
/// Never: the entry is rendered into memory, where a write cannot fail, and nothing in a
/// [`LintReport`] fails to serialise as JSON.
pub fn render_report(
    report: &LintReport,
    format: Format,
    style: Style,
    show_stats: bool,
) -> io::Result<String> {
    let mut buf: Vec<u8> = Vec::new();
    match format {
        Format::Json => return pretty_at_depth(report, 2),
        Format::Human => write_human_report(&mut buf, report, style, show_stats)?,
        Format::Github => write_github_report(&mut buf, report)?,
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn write_human_report(
    out: &mut dyn Write,
    report: &LintReport,
    style: Style,
    show_stats: bool,
) -> io::Result<()> {
    let catalog = Catalog::get();
    for w in &report.warnings {
        writeln!(out, "{}: {}", style.dim(&report.path), w)?;
    }
    for d in &report.diagnostics {
        let loc = match (d.location.line, d.location.column) {
            (Some(l), Some(c)) => format!("{}:{}:{}", report.path, l, c),
            _ => format!("{}:{}", report.path, d.location.block_label),
        };
        let topic = catalog
            .rule(&d.rule)
            .map(|m| m.topic.as_str())
            .unwrap_or("");
        writeln!(
            out,
            "{} {}[{}]  {}",
            style.bold(&loc),
            style.severity(d.severity),
            d.rule,
            style.cyan(&format!("{} \u{2014} {}", d.schema_rule, topic)),
        )?;
        writeln!(out, "  {}", d.message)?;
        if !d.snippet.is_empty() {
            writeln!(out, "  {} {}", style.dim("|"), collapse(&d.snippet, 160))?;
        }
        if let Some(s) = &d.suggestion {
            let s = if s.is_empty() {
                "delete it".to_string()
            } else {
                format!("{s:?}")
            };
            writeln!(out, "  {} {}", style.dim("suggestion:"), s)?;
        }
        for n in &d.notes {
            writeln!(out, "  {} {}", style.dim("note:"), n)?;
        }
        writeln!(out)?;
    }
    if show_stats {
        writeln!(
            out,
            "{}",
            style.dim(&format!(
                "  {}: {} blocks, {} citations, read {:.1} ms, parse {:.1} ms, rules {:.1} ms",
                report.path,
                report.stats.blocks,
                report.stats.citations,
                report.stats.read.as_secs_f64() * 1000.0,
                report.stats.parse.as_secs_f64() * 1000.0,
                report.stats.rules.as_secs_f64() * 1000.0,
            )),
        )?;
    }
    Ok(())
}

fn write_human_summary(
    out: &mut dyn Write,
    config: &Config,
    style: Style,
    summary: &Summary,
    mixed_schemas: bool,
) -> io::Result<()> {
    let schema = if mixed_schemas {
        "their own configured manuals".to_string()
    } else {
        Catalog::get().schema_name(config.schema).to_string()
    };
    // Unreadable files are printed to stderr by the CLI; the summary line counts them so
    // the stdout report cannot read as a clean run.
    let unreadable = if summary.failures.is_empty() {
        String::new()
    } else {
        format!(
            " ({} file{} could not be read)",
            summary.failures.len(),
            plural(summary.failures.len())
        )
    };
    writeln!(
        out,
        "{} {} error{}, {} warning{} in {} file{}{} \u{2014} {} citation{} checked against {} in {:.0} ms",
        if summary.errors > 0 {
            style.severity(Severity::Error)
        } else if summary.warnings > 0 {
            style.severity(Severity::Warning)
        } else {
            style.bold("clean:")
        },
        summary.errors,
        plural(summary.errors),
        summary.warnings,
        plural(summary.warnings),
        summary.files,
        plural(summary.files),
        unreadable,
        summary.citations,
        plural(summary.citations),
        schema,
        summary.elapsed_ms,
    )?;
    // The lookup gets its own line: it is a different check, against a different
    // authority, and when it fails the run has to say so where it cannot be missed.
    if let Some(l) = &summary.lookup {
        let body = match &l.error {
            Some(e) if l.answered == 0 => {
                format!("could not verify any of {} citations: {e}", l.queried)
            }
            Some(e) => format!(
                "verified {} of {} citations, then stopped: {e}",
                l.answered, l.queried
            ),
            None if l.queried == 0 => "no citations to verify".to_string(),
            None => format!(
                "verified {} citation{} in {:.0} ms \u{2014} {} found, {} not found, {} ambiguous, {} unverifiable",
                l.answered,
                plural(l.answered),
                l.elapsed_ms,
                l.found,
                l.not_found,
                l.ambiguous,
                l.unverifiable,
            ),
        };
        let opted_out = if l.files_opted_out > 0 {
            format!(
                " ({} file{} switched the lookup off)",
                l.files_opted_out,
                plural(l.files_opted_out)
            )
        } else {
            String::new()
        };
        writeln!(
            out,
            "{} CourtListener: {body}{opted_out}",
            if l.error.is_some() {
                style.severity(Severity::Error)
            } else {
                style.dim("note:")
            }
        )?;
    }
    Ok(())
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

fn collapse(s: &str, max: usize) -> String {
    let one_line: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let mut trimmed = one_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.chars().count() > max {
        trimmed = trimmed.chars().take(max - 1).collect::<String>() + "\u{2026}";
    }
    trimmed
}

fn write_github_report(out: &mut dyn Write, report: &LintReport) -> io::Result<()> {
    use std::fmt::Write as _;

    for d in &report.diagnostics {
        let level = match d.severity {
            Severity::Error => "error",
            _ => "warning",
        };
        let mut loc = format!("file={}", gh_property(&report.path));
        if let Some(l) = d.location.line {
            let _ = write!(loc, ",line={l}");
        }
        if let Some(c) = d.location.column {
            let _ = write!(loc, ",col={c}");
        }
        writeln!(
            out,
            "::{level} {loc},title={}::{}",
            gh_property(&format!("{} ({})", d.rule, d.schema_rule)),
            gh_message(&d.message),
        )?;
    }
    Ok(())
}

fn write_github_summary(out: &mut dyn Write, summary: &Summary) -> io::Result<()> {
    for f in &summary.failures {
        writeln!(
            out,
            "::error file={},title=recite::{}",
            gh_property(&f.path),
            gh_message(&f.error)
        )?;
    }
    if let Some(e) = summary.lookup.as_ref().and_then(|l| l.error.as_deref()) {
        writeln!(
            out,
            "::error title=recite::CourtListener lookup failed: {}",
            gh_message(e)
        )?;
    }
    Ok(())
}

/// What a listing lists, one entry per document: the citations each holds (`recite
/// --citations`), or its table of authorities (`recite --table-of-authorities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    /// Every citation in each document, from [`crate::lint::Linter::citations`]. The
    /// JSON array is `files`.
    Citations,
    /// Each document's table of authorities, from
    /// [`crate::lint::Linter::table_of_authorities`]. The JSON array is `tables`.
    Tables,
}

/// A listing of what the documents hold, written one document at a time.
///
/// A listing is a reading of the documents rather than a report about them, so nothing in
/// it depends on the documents after the one being written, and a run over a whole
/// document store need hold no more than the documents it is reading at the moment. Each
/// entry is rendered by [`render_citations`] or [`render_table_of_authorities`] — on
/// whatever thread read the document — and handed to [`Listing::entry`] in the order it
/// is to appear.
///
/// JSON is `{"version", "files" | "tables", "failures"}`, pretty-printed as it always
/// was. The readable form is one line per citation, or each table in turn.
pub struct Listing<'out> {
    out: &'out mut dyn Write,
    format: Format,
    listed: Listed,
    entries: usize,
}

impl<'out> Listing<'out> {
    /// Start a listing of `listed` on `out` in `format`. For JSON this writes the opening
    /// of the document, the version and the start of the `files` or `tables` array; the
    /// readable forms write nothing until the first entry.
    ///
    /// # Errors
    ///
    /// The I/O error of writing the opening to `out`. The readable forms cannot fail here.
    pub fn begin(out: &'out mut dyn Write, listed: Listed, format: Format) -> io::Result<Self> {
        if format == Format::Json {
            let key = match listed {
                Listed::Citations => "files",
                Listed::Tables => "tables",
            };
            write!(
                out,
                "{{\n  \"version\": {},\n  \"{key}\": [",
                serde_json::to_string(env!("CARGO_PKG_VERSION"))?
            )?;
        }
        Ok(Listing {
            out,
            format,
            listed,
            entries: 0,
        })
    }

    /// One document's entry, as [`render_citations`] or [`render_table_of_authorities`] made it.
    ///
    /// # Errors
    ///
    /// The I/O error of the first write to `out` that fails.
    pub fn entry(&mut self, rendered: &str) -> io::Result<()> {
        match self.format {
            Format::Json => {
                if self.entries > 0 {
                    self.out.write_all(b",")?;
                }
                self.out.write_all(b"\n")?;
                self.out.write_all(rendered.as_bytes())?;
            }
            _ => {
                if self.entries > 0 && self.listed == Listed::Tables {
                    writeln!(self.out)?;
                }
                self.out.write_all(rendered.as_bytes())?;
            }
        }
        self.entries += 1;
        Ok(())
    }

    /// Close the listing with the files that could not be read. A file that could not
    /// be read must never be invisible: a table missing a brief's authorities would
    /// otherwise read as a complete one.
    ///
    /// # Errors
    ///
    /// The I/O error of the first write to `out` that fails.
    pub fn finish(self, failures: &[Failure], style: Style) -> io::Result<()> {
        let out = self.out;
        match self.format {
            Format::Json => {
                if self.entries > 0 {
                    out.write_all(b"\n  ")?;
                }
                let failures = indented(&serde_json::to_string_pretty(failures)?, 2);
                writeln!(out, "],\n  \"failures\": {}\n}}", failures.trim_start())
            }
            _ if failures.is_empty() => Ok(()),
            _ => {
                if self.listed == Listed::Tables {
                    writeln!(out)?;
                }
                let what = match self.listed {
                    Listed::Citations => "",
                    Listed::Tables => ", so their authorities are missing",
                };
                writeln!(
                    out,
                    "{} {} file{} could not be read{what}:",
                    style.severity(Severity::Error),
                    failures.len(),
                    plural(failures.len())
                )?;
                for f in failures {
                    writeln!(out, "  {}: {}", f.path, f.error)?;
                }
                Ok(())
            }
        }
    }
}

/// `value` as `serde_json::to_string_pretty` writes it `depth` levels down in a larger
/// document: every line indented to that depth, the first one too. The formatter is
/// started that deep rather than the text indented after, which is one pass over the
/// entry instead of three.
fn pretty_at_depth<T: Serialize + ?Sized>(value: &T, depth: usize) -> io::Result<String> {
    use serde_json::ser::{Formatter, PrettyFormatter};
    let mut formatter = PrettyFormatter::new();
    let mut nowhere = io::sink();
    for _ in 0..depth {
        formatter.begin_array(&mut nowhere)?;
    }
    let mut buf = " ".repeat(2 * depth).into_bytes();
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut buf, formatter,
    ))?;
    String::from_utf8(buf).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// `json`, every line indented by `by` spaces.
fn indented(json: &str, by: usize) -> String {
    let pad = " ".repeat(by);
    let mut s = String::with_capacity(json.len() + json.len() / 4);
    s.push_str(&pad);
    s.push_str(&json.replace('\n', &format!("\n{pad}")));
    s
}

/// One document's table of authorities, as a [`Listing`] entry.
///
/// # Errors
///
/// Never: the entry is rendered into memory, where a write cannot fail, and nothing in a
/// [`TableOfAuthorities`] fails to serialise as JSON.
pub fn render_table_of_authorities(
    t: &TableOfAuthorities,
    format: Format,
    style: Style,
) -> io::Result<String> {
    match format {
        Format::Json => Ok(pretty_at_depth(t, 2)?),
        // A table of authorities is a document, not a stream of annotations; the
        // GitHub format has nothing to say about it, so it prints the readable one.
        _ => {
            let mut buf = Vec::new();
            write_table_of_authorities_human(&mut buf, t, style)?;
            Ok(String::from_utf8_lossy(&buf).into_owned())
        }
    }
}

/// One document's citations, as a [`Listing`] entry.
///
/// JSON is the point of it — a citation list is for another program — and is what
/// `--format json` writes. The readable form is one line per citation, for looking at.
///
/// # Errors
///
/// Never: the entry is rendered into memory, where a write cannot fail, and nothing in a
/// [`CitationList`] fails to serialise as JSON.
pub fn render_citations(l: &CitationList, format: Format, style: Style) -> io::Result<String> {
    use std::fmt::Write as _;
    match format {
        Format::Json => Ok(pretty_at_depth(l, 2)?),
        _ => {
            let mut s = String::new();
            for c in &l.citations {
                let place = match (c.location.line, c.location.column) {
                    (Some(line), Some(col)) => format!("{}:{line}:{col}", l.path),
                    _ => format!("{}:{}", l.path, c.location.block_label),
                };
                let means = c
                    .authority
                    .filter(|_| c.form != "full")
                    .and_then(|a| l.authorities.get(a))
                    .map(|a| style.dim(&format!("  -> {}", a.citation)))
                    .unwrap_or_default();
                let _ = writeln!(
                    s,
                    "{place} {} {}{means}",
                    style.cyan(&format!("{}/{}", c.kind, c.form)),
                    collapse(&c.text, 160)
                );
            }
            Ok(s)
        }
    }
}

fn write_table_of_authorities_human(
    out: &mut dyn Write,
    t: &TableOfAuthorities,
    style: Style,
) -> io::Result<()> {
    writeln!(out, "{}", style.bold("TABLE OF AUTHORITIES"))?;
    match &t.forum {
        Some(f) => writeln!(
            out,
            "{}",
            style.dim(&format!(
                "{} \u{2014} authority as it stands in {f}",
                t.path
            ))
        )?,
        None => writeln!(out, "{}", style.dim(&t.path))?,
    }
    if t.is_empty() {
        writeln!(out)?;
        writeln!(out, "{}", style.dim("  no authorities cited"))?;
        return Ok(());
    }
    // One column width for the whole table, so the sections line up with each other.
    let width = t
        .sections
        .iter()
        .flat_map(|s| &s.entries)
        .map(|e| e.citation.chars().count())
        .max()
        .unwrap_or(0)
        .clamp(20, 72);
    for section in &t.sections {
        if section.entries.is_empty() {
            continue;
        }
        writeln!(out)?;
        writeln!(out, "{}", style.bold(section.title))?;
        for e in &section.entries {
            let cited = if e.locations.is_empty() {
                String::new()
            } else {
                e.locations.join(", ")
            };
            let level = match &e.authority {
                Some(a) => style.authority(a.level),
                None => String::new(),
            };
            // A silently cut citation reads as a different authority, so a truncated
            // one says so.
            let citation: String = if e.citation.chars().count() > width {
                e.citation.chars().take(width - 1).collect::<String>() + "\u{2026}"
            } else {
                e.citation.clone()
            };
            let pad = width.saturating_sub(citation.chars().count());
            // The level column is fixed-width so the locations line up under each
            // other; `label()` is at most the eleven characters of "Conditional".
            let level_pad = match &e.authority {
                Some(a) => 11usize.saturating_sub(a.level.label().chars().count()),
                None if t.forum.is_some() => 11,
                None => 0,
            };
            writeln!(
                out,
                "  {citation}{:pad$}  {level}{:level_pad$}  {}",
                "",
                "",
                style.dim(&cited),
                pad = pad,
                level_pad = level_pad,
            )?;
        }
    }
    writeln!(out)?;
    let authorities = |n: usize| format!("{n} authorit{}", if n == 1 { "y" } else { "ies" });
    let binds = |n: usize| if n == 1 { "binds" } else { "bind" };
    let counted = match &t.forum {
        Some(f) => {
            let mandatory = t.count_level(Authority::Mandatory);
            let conditional = t.count_level(Authority::Conditional);
            let persuasive = t.count_level(Authority::Persuasive);
            format!(
                "{}. Of the {} whose court is known: {mandatory} {} {f}, {conditional} {} \
                 it on some questions, {persuasive} {} persuasive only.",
                authorities(t.total()),
                t.graded(),
                binds(mandatory),
                binds(conditional),
                if persuasive == 1 { "is" } else { "are" },
            )
        }
        None => format!(
            "{}. Name your court with [authority] court to see which of them bind it.",
            authorities(t.total())
        ),
    };
    writeln!(out, "{}", style.dim(&counted))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_parsing() {
        assert_eq!(Format::parse("json"), Some(Format::Json));
        assert_eq!(Format::parse("HUMAN"), Some(Format::Human));
        assert_eq!(Format::parse("gh"), Some(Format::Github));
        assert_eq!(Format::parse("xml"), None);
    }

    #[test]
    fn collapse_shortens_and_flattens() {
        assert_eq!(collapse("a\n  b   c", 80), "a b c");
        assert!(collapse(&"x".repeat(500), 20).chars().count() <= 20);
    }

    #[test]
    fn github_properties_are_escaped() {
        assert_eq!(
            gh_property("Smith, John: brief.txt"),
            "Smith%2C John%3A brief.txt"
        );
        assert_eq!(gh_property("a\nb"), "a%0Ab");
        assert_eq!(gh_property("100%"), "100%25");
        assert_eq!(gh_message("x, y: z\nq"), "x, y: z%0Aq");
    }

    #[test]
    fn style_is_plain_without_color() {
        let s = Style { color: false };
        assert_eq!(s.bold("hi"), "hi");
        assert_eq!(s.severity(Severity::Error), "error");
        let s = Style { color: true };
        assert!(s.bold("hi").contains("\u{1b}["));
    }
}
