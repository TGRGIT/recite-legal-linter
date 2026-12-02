//! `recite` — a linter for legal citations.
//!
//! This crate is the whole of the linter and none of the world it runs in. It reads a
//! document (`.docx`, Markdown or plain text) into a uniform [`source::Document`], finds
//! citations with [`parse`], runs the [`rules`] over them, and renders the
//! [`diagnostic::Diagnostic`]s they produce against a citation manual's rule numbers. It
//! also knows how to verify a case citation against CourtListener — how to batch the
//! request, read the answer and wait out a throttle — without being able to send one.
//!
//! # What is not here, and why
//!
//! Nothing in this crate reads a clock, opens a file, opens a socket or starts a thread.
//! That is not a style preference: the same code is compiled to
//! `wasm32-unknown-unknown` and run inside a browser tab, where the document being linted
//! never leaves the machine. On that target `Instant::now()`, `SystemTime::now()`,
//! `std::fs::*`, `std::env::var` and `std::thread::sleep` all **compile** and then panic
//! when called, so a compile check cannot catch them and a passing CI job means nothing.
//! Three things hold the line instead: this crate's dependency list (no HTTP client, no
//! argument parser, no thread pool), `clippy.toml` at the root of the workspace, and a CI
//! job that builds for the browser target.
//!
//! What the linter needs from the world it is given:
//!
//! | Needed | Given as |
//! |---|---|
//! | the current year | [`Host`], a value — an `i32` cannot be called |
//! | bytes to lint | `&[u8]`, read by the host |
//! | configuration | a `&str` of TOML, read by the host ([`Config::parse_str`]) |
//! | somewhere to send citations | [`lookup::CitationSource`], a trait |
//! | the passage of time, while retrying | [`lookup::Clock`], a trait |
//! | somewhere to write a report | `&mut dyn Write` ([`report::write_reports`]) |
//!
//! Two hosts supply them: `recite-cli`, the command-line linter, and `recite-wasm`, the
//! browser module. See `docs/ARCHITECTURE.md`.
//!
//! # Linting something
//!
//! ```
//! use recite::{Config, Host, Linter};
//!
//! let linter = Linter::new(Config::default(), Host::in_year(2026));
//! let report = linter.lint_str("Roe v. Wade, 410 U.S. 113, 164 (1973).", None)?;
//! assert!(report.is_clean());
//! # Ok::<(), recite::ReciteError>(())
//! ```
//!
//! A host that wants to time the work drives the four phases itself — [`Linter::read`],
//! [`Linter::scan`], [`Linter::check`], [`Linter::assemble`] — and measures them with
//! whatever clock it has.

/// A regular expression compiled on first use and kept for the life of the process.
///
/// Every pattern this crate writes is a literal it has tested, so a failure to compile
/// is a bug in the source rather than a condition to handle.
macro_rules! regex {
    ($pattern:expr) => {{
        static RE: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a valid pattern"));
        &*RE
    }};
}

pub mod apply;
pub mod authority;
pub mod catalog;
pub mod config;
pub mod data;
pub mod diagnostic;
pub mod error;
pub mod extract;
pub mod host;
pub mod lint;
pub mod lookup;
pub mod parse;
pub mod report;
pub mod rules;
pub mod source;
pub mod table_of_authorities;

pub use catalog::{Catalog, Schema};
pub use config::Config;
pub use diagnostic::{Diagnostic, Severity};
pub use error::{ReciteError, Result};
pub use host::Host;
pub use lint::{LintReport, Linter, Provenance, Timings};
