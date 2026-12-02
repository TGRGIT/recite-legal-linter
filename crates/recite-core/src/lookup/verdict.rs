//! What a lookup concluded about each citation, and how a run went.

use std::collections::BTreeMap;
use std::time::Duration;

use super::cite_key::CiteKey;
use super::cluster::Cluster;
use crate::error::ReciteError;

/// What the database said about one citation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Exactly one opinion, when the API returned it.
    Found(Option<Cluster>),
    /// The reporter is known but nothing sits at that volume and page.
    NotFound,
    /// More than one opinion at that citation.
    Ambiguous(Vec<Cluster>),
    /// The database does not carry the reporter, with the API's explanation.
    ReporterUnknown(String),
}

impl Verdict {
    /// The opinions the verdict names: one for `Found`, several for `Ambiguous`, none
    /// otherwise.
    #[must_use]
    pub fn clusters(&self) -> &[Cluster] {
        match self {
            Verdict::Found(found) => found.as_slice(),
            Verdict::Ambiguous(clusters) => clusters.as_slice(),
            Verdict::NotFound | Verdict::ReporterUnknown(_) => &[],
        }
    }
}

/// Something the caller may want to show while a lookup runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// About to send the first request.
    Started {
        /// How many distinct citations the run will ask about.
        total: usize,
        /// How many requests they will go out in.
        requests: usize,
    },
    /// The throttle was hit; recite is sleeping for this long before trying again.
    Waiting(Duration),
}

/// Everything a lookup produced, including what it produced before it failed.
///
/// A lookup that stops partway still has answers worth reporting, and a summary that
/// said "0 of N" when it had checked most of them would understate the run.
#[derive(Debug, Default)]
pub struct Outcome {
    /// What the database said about each citation, keyed by the citation sent. A citation
    /// in a batch that went unanswered, because the run stopped on it or before it, has no
    /// entry.
    pub verdicts: BTreeMap<CiteKey, Verdict>,
    /// Why the lookup stopped, if it did.
    pub error: Option<ReciteError>,
}
