//! The filesystem.
//!
//! Reading a file, walking a directory, discovering a configuration by walking up a
//! directory tree, and enforcing a size limit before any of it is held in memory: all
//! things the linter cannot do, because the same linter runs in a browser tab where none
//! of them exist.
//!
//! This is also where the phases are timed. `Linter` exposes `read`, `scan`, `check` and
//! `assemble` separately for exactly this reason — the measurement belongs to whoever
//! has a clock.

// The filesystem, on purpose. The allowance is the crate's, in main.rs.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, io};

use recite::catalog::Schema;
use recite::config::{Config, CONFIG_NAMES};
use recite::error::{ReciteError, Result};
use recite::report::Failure;
use recite::source::{Document, SourceFormat};
use recite::{LintReport, Linter, Timings};

/// Directory recursion depth cap. `is_dir` follows symlinks, so a link that points at an
/// ancestor would otherwise recurse until the stack ran out.
const MAX_WALK_DEPTH: usize = 64;

/// Read a file into a document, refusing one over the configured size.
///
/// `[general] max_file_size` is checked against the file's metadata before it is read, so
/// a document too large to lint is refused rather than loaded and then refused.
pub fn read_document(linter: &Linter, path: &Path) -> Result<Document> {
    let (doc, _) = read_document_timed(linter, path)?;
    Ok(doc)
}

/// [`read_document`], with how long the linter's own reader took — the parse of the
/// bytes, not the disk — so the `read` phase means the same thing for a file as for
/// standard input.
fn read_document_timed(linter: &Linter, path: &Path) -> Result<(Document, Duration)> {
    let bytes = read_capped(path, linter.config().max_file_size)?;
    let format = SourceFormat::from_path(path);
    let t = Instant::now();
    let doc = linter
        .read(&bytes, Some(path.to_path_buf()), format)
        .map_err(|e| match e {
            // A directory of briefs with one broken file must say which one.
            ReciteError::Docx(message) => ReciteError::DocxAt {
                path: path.to_path_buf(),
                message,
            },
            other => other,
        })?;
    Ok((doc, t.elapsed()))
}

/// Read a file and lint it, timing each phase.
pub fn lint_path(linter: &Linter, path: &Path) -> Result<LintReport> {
    let (doc, read) = read_document_timed(linter, path)?;
    lint_document(linter, &doc, read)
}

/// Lint bytes already in hand, timing each phase.
///
/// `Linter::lint_bytes` does the same work and reports `Timings::default()`, because the
/// core cannot read a clock. Every route that wants real numbers in `--stats` and
/// `--format json` — the files, and `--stdin` — comes through here instead.
pub fn lint_bytes(
    linter: &Linter,
    bytes: &[u8],
    path: Option<PathBuf>,
    format: SourceFormat,
) -> Result<LintReport> {
    let t = Instant::now();
    let doc = linter.read(bytes, path, format)?;
    lint_document(linter, &doc, t.elapsed())
}

/// The three phases after reading, each timed, assembled with the time the read took.
fn lint_document(linter: &Linter, doc: &Document, read: Duration) -> Result<LintReport> {
    let t = Instant::now();
    let parsed = linter.scan(doc);
    let parse = t.elapsed();

    let t = Instant::now();
    let diagnostics = linter.check(doc, &parsed);
    let rules = t.elapsed();

    Ok(linter.assemble(doc, &parsed, diagnostics, Timings { read, parse, rules }))
}

/// All of standard input.
pub fn read_stdin() -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    io::stdin()
        .read_to_end(&mut buf)
        .map_err(|e| ReciteError::Io {
            path: PathBuf::from("<stdin>"),
            source: e,
        })?;
    Ok(buf)
}

/// The working directory, or `.` where it cannot be read.
pub fn cwd() -> PathBuf {
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn read_capped(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let io = |e: io::Error| ReciteError::Io {
        path: path.to_path_buf(),
        source: e,
    };
    let meta = fs::metadata(path).map_err(io)?;
    if meta.len() > limit {
        return Err(ReciteError::TooLarge {
            path: path.to_path_buf(),
            size: meta.len(),
            limit,
        });
    }
    fs::read(path).map_err(io)
}

/// Read and parse a configuration file.
pub fn load_config(path: &Path, override_schema: Option<Schema>) -> Result<Config> {
    let text = fs::read_to_string(path).map_err(|e| ReciteError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    Config::parse_str_with(&text, Some(path.to_path_buf()), override_schema)
}

/// Walk up from `start` looking for a configuration file.
///
/// The path is made absolute first: `Path::new("brief.txt").parent()` is the empty path,
/// whose parent is `None`, so a relative argument would otherwise never look above the
/// current directory.
pub fn discover_config(start: &Path) -> Option<PathBuf> {
    let abs = if start.is_absolute() {
        start.to_path_buf()
    } else {
        env::current_dir().ok()?.join(start)
    };
    let mut dir = if abs.is_dir() {
        Some(abs)
    } else {
        abs.parent().map(|p| p.to_path_buf())
    };
    while let Some(d) = dir {
        for name in CONFIG_NAMES {
            let candidate = d.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        dir = d.parent().map(|p| p.to_path_buf());
    }
    None
}

/// Files to lint, plus the directories that could not be read. One unreadable
/// subdirectory must not abort the whole run; it is reported like an unreadable file.
pub fn collect_files(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<Failure>) {
    let mut out = Vec::new();
    let mut failures = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk_at(p, &mut out, &mut failures, 0);
        } else {
            out.push(p.clone());
        }
    }
    // The same file under two spellings (`brief.txt`, `./brief.txt`, an absolute path)
    // is one file.
    let mut seen = HashSet::new();
    out.retain(|p| {
        let key = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        seen.insert(key)
    });
    out.sort();
    (out, failures)
}

fn walk_at(dir: &Path, out: &mut Vec<PathBuf>, failures: &mut Vec<Failure>, depth: usize) {
    if depth >= MAX_WALK_DEPTH {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            failures.push(Failure {
                path: dir.display().to_string(),
                error: e.to_string(),
            });
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        // Do not follow directory symlinks: a link to an ancestor lints every file
        // underneath it again, once per path that reaches it. A link to a *file* is
        // just a file.
        let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
        if is_symlink && path.is_dir() {
            continue;
        }
        if path.is_dir() {
            walk_at(&path, out, failures, depth + 1);
        } else if matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("docx")
                | Some("docm")
                | Some("md")
                | Some("markdown")
                | Some("txt")
                | Some("text")
        ) && !name.starts_with("~$")
        {
            out.push(path);
        }
    }
}
