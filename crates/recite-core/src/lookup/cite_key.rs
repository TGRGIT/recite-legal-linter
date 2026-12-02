//! The question put to the database: one distinct citation.

use std::collections::BTreeSet;
use std::fmt;
use std::fmt::{Display, Formatter};

use crate::lint::LintReport;

/// What is sent to the database: one distinct volume-reporter-page triple.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CiteKey {
    /// The volume, as the citation writes it.
    pub volume: u32,
    /// The reporter in the table's spelling when recite knows it, else as written.
    pub reporter: String,
    /// The first page of the decision, as the citation writes it; never a pinpoint.
    pub page: u32,
}

impl CiteKey {
    /// A key from its three parts, with `reporter` taken exactly as given. A caller
    /// holding a writer's spelling puts it through
    /// [`Tables::reporter_spelling`](crate::data::Tables::reporter_spelling) first, so that
    /// the key is the one a scan of the same citation produces.
    #[must_use]
    pub fn new(volume: u32, reporter: &str, page: u32) -> CiteKey {
        CiteKey {
            volume,
            reporter: reporter.to_string(),
            page,
        }
    }
}

impl Display for CiteKey {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.volume, self.reporter, self.page)
    }
}

/// Every distinct citation across `reports`, in a stable order.
///
/// A free function rather than a method on [`Session`](super::Session): a host that has no transport
/// still has to know what it would ask about, and — since this is the list that leaves
/// the machine — may well want to show it first.
pub fn collect_keys<'a>(reports: impl IntoIterator<Item = &'a LintReport>) -> BTreeSet<CiteKey> {
    reports
        .into_iter()
        .flat_map(|r| r.case_refs.iter().map(|c| c.key.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_displays_as_a_citation() {
        assert_eq!(CiteKey::new(410, "U.S.", 113).to_string(), "410 U.S. 113");
    }
}
