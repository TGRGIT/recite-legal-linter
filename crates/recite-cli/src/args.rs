//! The command line, parsed, and the configuration it asks for.
//!
//! A run may check files under different `recite.toml`s, so what the arguments produce is
//! not one configuration but a way of getting the right one for each input: [`Linters`],
//! one linter per distinct configuration file.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use clap::{ArgAction, Parser, ValueEnum};

use recite::catalog::{Catalog, Schema};
use recite::config::Config;
use recite::diagnostic::Severity;
use recite::error::ReciteError;
use recite::lint::Linter;
use recite::rules::ids;
use recite::source::SourceFormat;
use recite::Host;

use crate::environment::Environment;
use crate::fsio;

/// Rayon spawns a real thread per worker, so an absurd value aborts the process rather
/// than failing gracefully. Cap it well above any useful setting.
const MAX_JOBS: usize = 1024;

#[derive(Parser, Debug)]
#[command(
    name = "recite",
    version,
    about = "Review legal citations against the ALWD Guide to Legal Citation",
    long_about = "recite reviews the legal citations in .docx, Markdown and plain-text \
documents against a citation manual (ALWD by default).\n\n\
Errors are reserved for citations that cannot be correct as written. Warnings cover style \
deviations and heuristics that can misfire. Every finding names the manual rule it comes \
from; run `recite --list-rules` to review the whole mapping, or `recite --explain \
<rule>` for one rule.\n\n\
Configuration is read from the nearest recite.toml above each input file, so files in \
different directories may be checked under different house styles in one run.\n\n\
Set COURT_LISTENER_API_KEY to also look every full case citation up in CourtListener's \
database, which reports citations that resolve to no opinion, to more than one, or to a \
decision of a different year. COURT_LISTENER_URL names a different endpoint; a config \
file may not, because one can arrive with a repository you are merely linting. A lookup \
that cannot finish exits 2, like any other tool failure, and --offline skips it. \
Nothing leaves the machine otherwise.

A PATH may also be a link to a document or folder in Google Drive, OneDrive or \
SharePoint, once the governing recite.toml switches that source on with \
`[connect] google = true` or `[connect] microsoft = true` (both are off by default). \
Set RECITE_GOOGLE_TOKEN (for example from `gcloud auth print-access-token`) \
or RECITE_MS_TOKEN (from `az account get-access-token --resource \
https://graph.microsoft.com`) and recite fetches the document and lints it here; a \
folder is walked like a directory. Tokens are read from the environment only, never \
from a config file. RECITE_GOOGLE_API_URL and RECITE_MS_GRAPH_URL name other API hosts."
)]
pub struct Cli {
    /// Files or directories to lint, or Google Drive, OneDrive and SharePoint links.
    /// Directories and folders are searched for .docx, .docm, .md and .txt.
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Read the document from standard input instead of from files.
    #[arg(long)]
    pub stdin: bool,

    /// Treat standard input as this format: txt, md, or docx.
    #[arg(long, value_name = "FORMAT", default_value = "txt")]
    pub stdin_format: String,

    /// Configuration file, used for every input. Without this, the nearest recite.toml
    /// above each input file is used.
    #[arg(short, long, value_name = "FILE")]
    pub config: Option<PathBuf>,

    /// Do not look for a recite.toml.
    #[arg(long)]
    pub no_config: bool,

    /// Citation manual: alwd (default), bluebook, indigo or mcgill.
    #[arg(short, long, value_name = "SCHEMA")]
    pub schema: Option<String>,

    /// Output format: human, json, or github.
    #[arg(short, long, value_name = "FORMAT", default_value = "human")]
    pub format: String,

    /// Report only these rules (repeatable, comma-separated). A rule a schema profile or
    /// the config file had switched off is switched back on.
    #[arg(long, value_name = "RULES", action = ArgAction::Append)]
    pub only: Vec<String>,

    /// Suppress these rules (repeatable, comma-separated).
    #[arg(long, value_name = "RULES", action = ArgAction::Append)]
    pub ignore: Vec<String>,

    /// Exit non-zero on warnings as well as errors.
    #[arg(short = 'W', long)]
    pub warnings_as_errors: bool,

    /// Report errors only.
    #[arg(long)]
    pub no_warnings: bool,

    /// Print per-file timings.
    #[arg(long)]
    pub stats: bool,

    /// Do not look citations up on CourtListener, even if COURT_LISTENER_API_KEY is set.
    #[arg(long)]
    pub offline: bool,

    /// Print the table of authorities instead of the findings. With `[authority] court`
    /// set, each authority is marked mandatory, conditional or persuasive.
    #[arg(long = "table-of-authorities", visible_alias = "toa")]
    pub table_of_authorities: bool,

    /// Print every citation found, with its parts and the authority each short form,
    /// `Id.` and `supra` stands for, instead of the findings. Use `--format json` for a
    /// machine-readable list.
    #[arg(long, conflicts_with = "table_of_authorities")]
    pub citations: bool,

    /// Number of files to lint in parallel. 0 uses one thread per core.
    #[arg(short = 'j', long, value_name = "N", default_value_t = 0, value_parser = parse_jobs)]
    pub jobs: usize,

    /// Print the whole rule table, with the manual rule each rule maps to.
    #[arg(long)]
    pub list_rules: bool,

    /// Explain one rule: what it checks, why, and correct and incorrect examples.
    #[arg(long, value_name = "RULE")]
    pub explain: Option<String>,

    /// Print the notices for the third-party data compiled into recite.
    #[arg(long)]
    pub licenses: bool,

    /// Colour output: auto (a terminal, unless NO_COLOR is set), always, never.
    #[arg(
        long,
        value_name = "WHEN",
        default_value = "auto",
        value_enum,
        ignore_case = true
    )]
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Color {
    Auto,
    Always,
    Never,
}

fn parse_jobs(s: &str) -> Result<usize, String> {
    let n: usize = s
        .parse()
        .map_err(|_| format!("{s:?} is not a number of threads"))?;
    if n > MAX_JOBS {
        return Err(format!("at most {MAX_JOBS} threads"));
    }
    Ok(n)
}

impl Cli {
    /// How `--stdin` input is to be read.
    pub fn stdin_format(&self) -> Result<SourceFormat, ReciteError> {
        match self.stdin_format.to_ascii_lowercase().as_str() {
            "md" | "markdown" => Ok(SourceFormat::Markdown),
            "docx" => Ok(SourceFormat::Docx),
            "txt" | "text" | "" => Ok(SourceFormat::PlainText),
            other => Err(ReciteError::Other(format!(
                "unknown --stdin-format {other:?}; expected txt, md or docx"
            ))),
        }
    }

    /// The rules `--only` named, one per entry however they were given.
    pub fn only(&self) -> Vec<String> {
        split_rules(&self.only)
    }

    /// Which configuration file applies to `path`: the explicit one, none, or the nearest
    /// recite.toml walking up from the file.
    pub fn discovery_key(&self, path: &Path) -> Option<PathBuf> {
        if let Some(explicit) = &self.config {
            return Some(explicit.clone());
        }
        if self.no_config {
            return None;
        }
        fsio::discover_config(path)
    }

    /// The path config discovery is anchored on for the documentation commands: the
    /// first input if there is one, else the working directory.
    pub fn anchor_path(&self) -> Option<PathBuf> {
        match self.paths.first() {
            Some(p) => self.discovery_key(p),
            None => self.discovery_key(&fsio::cwd()),
        }
    }

    /// Build the configuration for one config file (or none), then apply the
    /// command-line overrides on top.
    pub fn config_for(&self, config_path: Option<&Path>) -> Result<Config, ReciteError> {
        // Resolved before the file is read: `[severity]` is validated against the schema
        // in force, so the override has to be known by then or a rule of the requested
        // manual is rejected for not belonging to the manual the file names.
        let override_schema = self.schema.as_deref().map(resolve_schema).transpose()?;
        let mut config = match config_path {
            Some(p) => fsio::load_config(p, override_schema)?,
            None => Config::default(),
        };

        if let Some(s) = override_schema {
            // Recompute the defaults for the requested manual, keeping everything the
            // config file set explicitly.
            config.set_schema(s);
        }

        let only = self.only();
        let ignore = split_rules(&self.ignore);
        for r in only.iter().chain(ignore.iter()) {
            if Catalog::get().rule(r).is_none() {
                return Err(ReciteError::UnknownRule(r.clone()));
            }
        }
        // `--only X` where this manual does not state X can never report anything. Saying
        // so is better than printing a clean report the reader would take for a passing
        // check — the same answer `[severity]` gives for the same request.
        for r in &only {
            if !config.applies(r) {
                return Err(ReciteError::Other(format!(
                    "--only {r:?}: {r} is not a rule of the {}; it cannot be selected under \
                     schema {:?}",
                    Catalog::get().schema_name(config.schema),
                    config.schema.as_str()
                )));
            }
        }
        if !only.is_empty() {
            for id in ids::ALL {
                if !only.iter().any(|r| r == id) {
                    config.severities.insert(id.to_string(), Severity::Off);
                }
            }
            // `--only X` means "show me X": a rule the schema or the config file had
            // turned off is switched back on rather than silently reporting nothing.
            for r in &only {
                config.enable(r);
            }
        }
        for r in &ignore {
            config.severities.insert(r.clone(), Severity::Off);
        }
        if self.warnings_as_errors {
            config.warnings_as_errors = true;
        }
        if self.no_warnings {
            config.no_warnings = true;
        }
        Ok(config)
    }
}

fn resolve_schema(s: &str) -> Result<Schema, ReciteError> {
    Schema::parse(s).ok_or_else(|| {
        ReciteError::Other(format!(
            "unknown schema {s:?}; expected one of {}",
            Schema::names()
        ))
    })
}

fn split_rules(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|v| v.split(','))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// One linter per distinct configuration, and what the run read at its edge to build
/// them: the command line, the year and the environment.
///
/// With `--config` or `--no-config` there is exactly one; otherwise each file uses the
/// nearest recite.toml above it. Config discovery touches the filesystem, so every
/// file's linter is resolved up front rather than inside the parallel section.
pub struct Linters<'run> {
    cli: &'run Cli,
    environment: &'run Environment,
    host: Host,
    by_config: HashMap<Option<PathBuf>, Linter>,
    /// The first linter handed out, which is the one the run's summary is written under.
    first: Option<Linter>,
}

impl<'run> Linters<'run> {
    pub fn new(cli: &'run Cli, environment: &'run Environment, host: Host) -> Linters<'run> {
        Linters {
            cli,
            environment,
            host,
            by_config: HashMap::new(),
            first: None,
        }
    }

    /// The environment the run read when it started: where a link's tokens come from.
    pub fn environment(&self) -> &'run Environment {
        self.environment
    }

    /// The linter for a file, under the configuration that governs it.
    pub fn for_path(&mut self, path: &Path) -> Result<Linter, ReciteError> {
        self.get(self.cli.discovery_key(path))
    }

    /// The linter for standard input, which is governed by the working directory.
    pub fn for_stdin(&mut self) -> Result<Linter, ReciteError> {
        self.get(self.cli.discovery_key(&fsio::cwd()))
    }

    /// The linter the summary is written under: the first one used, or — when nothing
    /// was linted at all — one built from the command line alone.
    pub fn for_summary(&mut self) -> Result<Linter, ReciteError> {
        match &self.first {
            Some(l) => Ok(l.clone()),
            None => self.get(None),
        }
    }

    /// Every schema in force across the run, for a report that must say when they mix.
    pub fn schemas(&self) -> BTreeSet<&str> {
        self.by_config
            .values()
            .map(|l| l.config().schema.as_str())
            .collect()
    }

    fn get(&mut self, key: Option<PathBuf>) -> Result<Linter, ReciteError> {
        let linter = match self.by_config.get(&key) {
            Some(l) => l.clone(),
            None => {
                let linter = Linter::new(self.cli.config_for(key.as_deref())?, self.host);
                self.by_config.insert(key, linter.clone());
                linter
            }
        };
        self.first.get_or_insert_with(|| linter.clone());
        Ok(linter)
    }
}
