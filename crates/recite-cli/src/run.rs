//! The run itself: lint every input, verify, write, and say how it went.

use std::io;
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use clap::Parser;
use rayon::ThreadPoolBuilder;

use recite::catalog::Catalog;
use recite::error::ReciteError;
use recite::lint::{LintReport, Linter};
use recite::report::{self, Counts, Failure, Format, Listed, Listing, Reports, Style, Summary};
use recite::source::Document;
use recite::{lookup, Host};

use crate::args::{Cli, Color, Linters};
use crate::cloud::Client;
use crate::environment::Environment;
use crate::inputs::{self, Input};
use crate::linted::Linted;
use crate::{catalog_ui, clock, cloud, courtlistener, fsio};

pub(crate) const EXIT_OK: u8 = 0;
pub(crate) const EXIT_FINDINGS: u8 = 1;
pub(crate) const EXIT_TOOL_ERROR: u8 = 2;
/// The reader of standard output closed it before the run had finished writing: 128 plus
/// the number of SIGPIPE, which is what a shell reports for a process that signal ended.
pub(crate) const EXIT_PIPE_CLOSED: u8 = 141;

pub(crate) fn run() -> Result<u8, ReciteError> {
    use std::io::IsTerminal;

    let cli = Cli::parse();
    // The year, read once for the whole run: a run begun at 23:59:59 on 31 December
    // scores every one of its files under the same year, and this program has exactly
    // one place that reads a clock. The linter has none: see `recite::Host`.
    let host = Host::in_year(clock::current_year());
    // The environment, read once for the same reason; see `environment`.
    let environment = Environment::read();
    let stdout = io::stdout();
    let style = Style {
        color: match cli.color {
            Color::Always => true,
            Color::Never => false,
            // `auto` follows the NO_COLOR convention (https://no-color.org) as well as
            // the tty.
            Color::Auto => stdout.is_terminal() && !environment.no_color,
        },
    };
    let mut out = stdout.lock();

    let format = Format::parse(&cli.format)
        .ok_or_else(|| ReciteError::Other(format!("unknown format {:?}", cli.format)))?;

    if cli.licenses {
        // BSD-2-Clause clause 2 asks that a binary redistribution reproduce the notice
        // "in the documentation and/or other materials provided with the distribution".
        // The tables are compiled into this binary, so the notice is too.
        write!(out, "{}", include_str!("../../../THIRD-PARTY-NOTICES.md")).map_err(stdout_err)?;
        return Ok(EXIT_OK);
    }

    if cli.list_rules {
        // Show the table as this project has configured it, not the shipped defaults.
        let config = cli.config_for(cli.anchor_path().as_deref())?;
        catalog_ui::list_rules(&mut out, &config, format, style)?;
        return Ok(EXIT_OK);
    }

    if let Some(rule) = &cli.explain {
        let config = cli.config_for(cli.anchor_path().as_deref())?;
        return catalog_ui::explain(&mut out, rule, &config, style);
    }

    if cli.paths.is_empty() && !cli.stdin {
        eprintln!("recite: no input. Give one or more paths, or --stdin.");
        eprintln!("Try `recite --help`.");
        return Ok(EXIT_TOOL_ERROR);
    }

    if cli.jobs > 0 {
        let _ = ThreadPoolBuilder::new()
            .num_threads(cli.jobs)
            .build_global();
    }

    let mut linters = Linters::new(&cli, &environment, host);

    if cli.table_of_authorities {
        return table_of_authorities(&cli, &mut linters, &mut out, format, style);
    }

    if cli.citations {
        return citations(&cli, &mut linters, &mut out, format, style);
    }

    // A lookup batches every file's citations into one set of requests, so it needs
    // every report before it can write any. Without one, each is written as it is done.
    let may_look_up = !cli.offline && environment.names_court_listener();
    if !may_look_up {
        return lint_streaming(&cli, &mut linters, &mut out, format, style);
    }

    let started = Instant::now();
    let (mut reports, failures) = lint_inputs(&cli, &mut linters)?;
    let summary_linter = linters.for_summary()?;

    // The one thing recite does online.
    let lookup_summary = if cli.offline {
        None
    } else {
        courtlistener::verify(&mut reports, &environment)
    };
    if lookup_summary.is_none() {
        explain_silent_lookup_rules(&cli, &environment);
    }

    // Whether *any* configuration in the run promotes warnings to errors for the files
    // it governs — decided per file, not from whichever file sorts first.
    let fails_on_warning = reports
        .iter()
        .any(|l| l.linter.config().warnings_as_errors && l.report.warnings_count() > 0);
    let reports: Vec<LintReport> = reports.into_iter().map(|l| l.report).collect();

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let had_failures = !failures.is_empty();
    let lookup_error = lookup_summary.as_ref().and_then(|l| l.error.clone());
    let summary = report::summarise(&reports, failures, elapsed_ms, lookup_summary);
    let mixed_schemas = linters.schemas().len() > 1;
    report::write_reports(
        &mut out,
        &reports,
        summary_linter.config(),
        format,
        style,
        &summary,
        cli.stats,
        mixed_schemas,
    )
    .map_err(stdout_err)?;

    if let Some(e) = &lookup_error {
        eprintln!("recite: CourtListener lookup failed: {e}");
    }
    if had_failures {
        report_failures(&summary.failures);
        return Ok(EXIT_TOOL_ERROR);
    }
    if lookup_error.is_some() {
        // The findings above are real, but the run did not do what the key asked for.
        return Ok(EXIT_TOOL_ERROR);
    }
    let fail = summary.errors > 0 || fails_on_warning;
    Ok(if fail { EXIT_FINDINGS } else { EXIT_OK })
}

/// Lint every input and write each report as it is done: the run with no lookup, which
/// is every `--offline` run and every run without a key. Writes what [`run`]'s batch
/// path writes, in the same order, without holding every report at once.
fn lint_streaming(
    cli: &Cli,
    linters: &mut Linters,
    out: &mut dyn Write,
    format: Format,
    style: Style,
) -> Result<u8, ReciteError> {
    let started = Instant::now();
    let show_stats = cli.stats;
    // What the summary and the exit code need from each report is counted; the rest of
    // it is written now and dropped.
    let lint = |linter: &Linter, input: Input| {
        let rep = match input {
            Input::Bytes(bytes, path, fmt, provenance) => {
                let mut rep = fsio::lint_bytes(linter, bytes, path, fmt)?;
                rep.provenance = provenance;
                rep
            }
            Input::File(path) => fsio::lint_path(linter, path)?,
        };
        let counts = Counts::of(&rep);
        let fails = linter.config().warnings_as_errors && counts.warnings > 0;
        let rendered = report::render_report(&rep, format, style, show_stats);
        Ok((rep.path, (counts, fails, rendered)))
    };
    // Everything that can fail before a report is written fails here, so that an error
    // never follows half a JSON document.
    let inputs = inputs::gather(cli, linters, &lint)?;
    let summary_linter = linters.for_summary()?;
    let mut writer = Reports::begin(out, format).map_err(stdout_err)?;
    let mut summary = Summary::empty();
    let mut fails_on_warning = false;
    let failures = inputs::each_document(inputs, lint, |(_, (counts, fails, rendered))| {
        summary.add(counts);
        fails_on_warning |= fails;
        writer.entry(&rendered?)
    })?;
    explain_silent_lookup_rules(cli, linters.environment());
    summary.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    summary.failures = failures;
    let mixed_schemas = linters.schemas().len() > 1;
    writer
        .finish(&summary, summary_linter.config(), style, mixed_schemas)
        .map_err(stdout_err)?;
    if !summary.failures.is_empty() {
        report_failures(&summary.failures);
        return Ok(EXIT_TOOL_ERROR);
    }
    let fail = summary.errors > 0 || fails_on_warning;
    Ok(if fail { EXIT_FINDINGS } else { EXIT_OK })
}

/// Lint standard input and every file named, each under its own configuration.
///
/// A file that could not be read is a failure beside the reports, never a missing one.
fn lint_inputs(
    cli: &Cli,
    linters: &mut Linters,
) -> Result<(Vec<Linted>, Vec<Failure>), ReciteError> {
    use rayon::iter::{IntoParallelIterator, ParallelIterator};

    let mut reports: Vec<Linted> = Vec::new();
    let mut failures: Vec<Failure> = Vec::new();

    if cli.stdin {
        let buf = fsio::read_stdin()?;
        let fmt = cli.stdin_format()?;
        let linter = linters.for_stdin()?;
        match fsio::lint_bytes(&linter, &buf, None, fmt) {
            Ok(report) => reports.push(Linted { report, linter }),
            Err(e) => failures.push(failure("<stdin>".to_string(), e)),
        }
    }

    let (paths, links, not_links) = cloud::split_inputs(&cli.paths);
    failures.extend(not_links);
    if !links.is_empty() {
        // Remote documents are governed by the working directory's configuration, as
        // standard input is: a link has no directory to walk up from.
        let linter = linters.for_stdin()?;
        // Each source is behind its own `[connect]` flag, off by default.
        let (links, switched_off) = cloud::gate(links, linter.config());
        failures.extend(switched_off);
        let (fetched, unfetched) = if links.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            let client = Client::from_environment(linter.config(), linters.environment())?;
            cloud::fetch(&client, &links)
        };
        failures.extend(unfetched);
        for f in fetched {
            match fsio::lint_bytes(&linter, &f.bytes, Some(f.path.clone()), f.format) {
                Ok(mut rep) => {
                    rep.provenance = Some(f.provenance);
                    reports.push(Linted {
                        report: rep,
                        linter: linter.clone(),
                    });
                }
                Err(e) => failures.push(failure(f.path.display().to_string(), e)),
            }
        }
    }

    let (files, unreadable_dirs) = fsio::collect_files(&paths);
    failures.extend(unreadable_dirs);
    let mut work: Vec<(PathBuf, Linter)> = Vec::with_capacity(files.len());
    for p in files {
        let linter = linters.for_path(&p)?;
        work.push((p, linter));
    }
    let results: Vec<(PathBuf, Linter, Result<LintReport, ReciteError>)> = work
        .into_par_iter()
        .map(|(p, linter)| {
            let r = fsio::lint_path(&linter, &p);
            (p, linter, r)
        })
        .collect();
    for (path, linter, r) in results {
        match r {
            Ok(report) => reports.push(Linted { report, linter }),
            Err(e) => failures.push(failure(path.display().to_string(), e)),
        }
    }
    reports.sort_by(|a, b| a.report.path.cmp(&b.report.path));
    failures.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((reports, failures))
}

/// Print the table of authorities for every input, in place of the findings.
///
/// A table of authorities is a document to paste into a brief, not a report about one,
/// so nothing else goes to stdout and the exit code speaks only to whether the files
/// could be read.
fn table_of_authorities(
    cli: &Cli,
    linters: &mut Linters,
    out: &mut dyn Write,
    format: Format,
    style: Style,
) -> Result<u8, ReciteError> {
    list_documents(
        cli,
        linters,
        out,
        format,
        style,
        Listed::Tables,
        |linter, doc| {
            let t = linter.table_of_authorities(doc);
            (
                t.path.clone(),
                report::render_table_of_authorities(&t, format, style),
            )
        },
    )
}

/// Print every citation in every input, in place of the findings: what each one is,
/// where it is, and the authority it stands for. Like the table of authorities, this is
/// a reading of the documents rather than a report about them.
fn citations(
    cli: &Cli,
    linters: &mut Linters,
    out: &mut dyn Write,
    format: Format,
    style: Style,
) -> Result<u8, ReciteError> {
    list_documents(
        cli,
        linters,
        out,
        format,
        style,
        Listed::Citations,
        |linter, doc| {
            let l = linter.citations(doc);
            (l.path.clone(), report::render_citations(&l, format, style))
        },
    )
}

/// Write a [`Listing`] of every input, each document rendered by `render` into its
/// path and its entry, in path order. The exit code says only whether every input could
/// be read.
fn list_documents(
    cli: &Cli,
    linters: &mut Linters,
    out: &mut dyn Write,
    format: Format,
    style: Style,
    listed: Listed,
    render: impl Fn(&Linter, &Document) -> (String, io::Result<String>) + Sync,
) -> Result<u8, ReciteError> {
    let read = |linter: &Linter, input: Input| {
        let doc = match input {
            Input::Bytes(bytes, path, fmt, _) => linter.read(bytes, path, fmt)?,
            Input::File(path) => fsio::read_document(linter, path)?,
        };
        Ok(render(linter, &doc))
    };
    // As in `lint_streaming`: nothing is written until nothing else can fail.
    let inputs = inputs::gather(cli, linters, &read)?;
    let mut listing = Listing::begin(out, listed, format).map_err(stdout_err)?;
    let failures = inputs::each_document(inputs, read, |(_, entry)| listing.entry(&entry?))?;
    listing.finish(&failures, style).map_err(stdout_err)?;
    if !failures.is_empty() {
        report_failures(&failures);
        return Ok(EXIT_TOOL_ERROR);
    }
    Ok(EXIT_OK)
}

/// Asking for a lookup rule by name and getting silence is a confusing answer: the rule
/// is real, it simply cannot say anything without the key. Say so, and only when the
/// user named one, so an ordinary run is not nagged.
fn explain_silent_lookup_rules(cli: &Cli, environment: &Environment) {
    let named: Vec<String> = cli
        .only()
        .into_iter()
        .filter(|r| {
            Catalog::get()
                .rule(r)
                .is_some_and(|m| m.source() == Some("courtlistener"))
        })
        .collect();
    if named.is_empty() {
        return;
    }
    let why = if cli.offline {
        "--offline was given".to_string()
    } else if environment.court_listener_key.is_none() {
        format!("{} is not set", lookup::API_KEY_ENV)
    } else {
        "the configuration switched the lookup off".to_string()
    };
    eprintln!(
        "recite: {} reports what CourtListener says, and no lookup ran because {why}.",
        named.join(", ")
    );
}

/// A file that could not be read or checked, named for the summary.
pub(crate) fn failure(path: String, error: ReciteError) -> Failure {
    Failure {
        path,
        error: error.message_without_path(),
    }
}

pub(crate) fn report_failures(failures: &[Failure]) {
    for f in failures {
        eprintln!("recite: {}: {}", f.path, f.error);
    }
}

/// The name a failed write to standard output is reported under.
const STDOUT: &str = "<stdout>";

/// A write to standard output that failed, as the error type the run reports.
pub(crate) fn stdout_err(e: io::Error) -> ReciteError {
    ReciteError::Io {
        path: PathBuf::from(STDOUT),
        source: e,
    }
}

/// Whether `e` is a write to standard output that failed because its reader had gone.
pub(crate) fn stdout_closed(e: &ReciteError) -> bool {
    matches!(
        e,
        ReciteError::Io { path, source }
            if path.as_os_str() == STDOUT && source.kind() == io::ErrorKind::BrokenPipe
    )
}
