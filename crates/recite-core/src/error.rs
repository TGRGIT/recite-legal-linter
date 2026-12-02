//! Error type for reading and linting a document.

use std::path::PathBuf;
use std::{io, result};

use thiserror::Error;

/// Why recite could not read, configure, lint or verify something.
///
/// A finding is not an error: a document full of mistakes lints successfully, and its
/// [`crate::lint::LintReport`] says what they are. This is for a run that could not do
/// what it was asked. The core produces `Docx`, `Config` and `Lookup`; a host produces
/// the variants that need a file or a command line, and `Lookup` for its own transport.
/// `Display` leads with the path where there is one, and
/// [`ReciteError::message_without_path`] leaves it off.
#[derive(Debug, Error)]
pub enum ReciteError {
    /// A file or standard stream could not be read or written: a document, a
    /// configuration file, standard input or standard output. A host produces it; the
    /// core opens nothing.
    #[error("{path}: {source}")]
    Io {
        /// What was being read or written: a path, or `<stdin>` or `<stdout>`.
        path: PathBuf,
        /// The error the operating system reported.
        #[source]
        source: io::Error,
    },

    /// A `.docx` that could not be read, as the core's reader reports it: the message
    /// alone, without the file's name.
    ///
    /// The bytes are not a zip archive, the archive declares more than
    /// `[docx] max_uncompressed_bytes` uncompressed, it has no `word/document.xml`, or that
    /// part is not well-formed XML. A host that read the file from disk wraps it as
    /// [`ReciteError::DocxAt`], so that the file is named.
    #[error("{0}")]
    Docx(String),

    /// [`ReciteError::Docx`] with the file named, so that one broken file in a directory
    /// of briefs says which it is. A host that read the file from disk produces it.
    #[error("{path}: {message}")]
    DocxAt {
        /// The file the bytes were read from.
        path: PathBuf,
        /// What was wrong with it: the message [`ReciteError::Docx`] carried.
        message: String,
    },

    /// A file larger than `[general] max_file_size`, refused on its metadata before any
    /// of it was read. A host produces it, since only a host reads files.
    #[error("{path}: file is {size} bytes, above the configured limit of {limit}")]
    TooLarge {
        /// The file that was refused.
        path: PathBuf,
        /// Its size in bytes, as its metadata gives it.
        size: u64,
        /// The configured `[general] max_file_size`, in bytes.
        limit: u64,
    },

    /// A configuration that cannot be used: text that does not parse as one, or settings
    /// that [`crate::config::Config::from_file`] rejects, such as an unknown rule or an
    /// option out of range. The core produces it.
    #[error("{path}: {message}")]
    Config {
        /// The configuration file, or `<config>` for text parsed without a path.
        path: PathBuf,
        /// What is wrong, naming the section and key where there is one.
        message: String,
    },

    /// A rule id the catalog does not have, given to `--only` or `--ignore` on the
    /// command line. The string is the id as given.
    #[error("unknown rule id: {0}")]
    UnknownRule(String),

    /// A CourtListener lookup that could not begin, or could not finish.
    ///
    /// The endpoint was not one the API key may be sent to; the server could not be
    /// reached, did not answer in time, rejected the key or redirected the request; it
    /// throttled the run for longer than `[lookup] max_wait_ms` allows, or without saying
    /// for how long; or its answer could not be read. The string is the reason, without
    /// the prefix `Display` adds.
    #[error("CourtListener lookup failed: {0}")]
    Lookup(String),

    /// Anything else, already worded for the reader: an unknown `--format`, `--schema`
    /// or `--stdin-format`, `--only` naming a rule the manual does not state, a cloud
    /// document that could not be fetched. Produced by a host, never by the core.
    #[error("{0}")]
    Other(String),
}

impl ReciteError {
    /// The error text without the path prefix, for callers that already name the file.
    #[must_use]
    pub fn message_without_path(&self) -> String {
        match self {
            ReciteError::Io { source, .. } => source.to_string(),
            ReciteError::DocxAt { message, .. } => message.clone(),
            ReciteError::TooLarge { size, limit, .. } => {
                format!("file is {size} bytes, above the configured limit of {limit}")
            }
            ReciteError::Config { message, .. } => message.clone(),
            // Display already says "CourtListener lookup failed"; a caller that adds
            // its own prefix must not repeat it.
            ReciteError::Lookup(message) => message.clone(),
            other => other.to_string(),
        }
    }
}

/// The result of anything in recite that can fail, with a [`ReciteError`] as its error.
pub type Result<T> = result::Result<T, ReciteError>;
