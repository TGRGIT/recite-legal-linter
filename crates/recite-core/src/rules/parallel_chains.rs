//! Parallel citations: one decision cited to several reporters, separated by commas.

use crate::data::Tables;
use crate::parse::{Citation, CiteKind, ParsedDocument};
use crate::source::Document;

/// Is `later` a parallel citation to the same decision as `earlier`?
///
/// Parallel citations are separated by a comma only — `410 U.S. 113, 93 S. Ct. 705
/// (1973)` — which matters because only the last one carries the date parenthetical.
#[must_use]
pub fn is_parallel_pair(doc: &Document, earlier: &Citation, later: &Citation) -> bool {
    if earlier.block != later.block {
        return false;
    }
    if !matches!(earlier.kind, CiteKind::Case(_)) {
        return false;
    }
    // A citation that carries a party name of its own is another decision, not another
    // reporter for this one: `Schadler, 850 A.2d 619, Luke, 932 A.2d 45`.
    match &later.kind {
        CiteKind::Case(c) if c.name.is_none() => {}
        _ => return false,
    }
    let text = &doc.blocks[earlier.block].text;
    let lo = earlier.end.min(later.start).min(text.len());
    let hi = later.start.min(text.len());
    let between = &text[lo..hi];
    !between.is_empty() && between.trim() == ","
}

/// For every citation, the index of the first member of the parallel chain it belongs to
/// (its own index when it is not part of one), and whether any member of that chain has a
/// year. `Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705 (1973)` is one citation with two
/// reporters: the name is on the first member, the year on the last.
///
/// Every vector is indexed like `ParsedDocument::citations`, and a citation that belongs
/// to no chain is a chain of one. The three flags are the chain's, copied to each member.
pub struct ParallelChains {
    /// The index of the first member of each citation's chain: its own index when it does
    /// not continue a parallel citation before it.
    pub head: Vec<usize>,
    /// Whether any case citation in the chain carries a year.
    pub chain_has_year: Vec<bool>,
    /// Whether any case citation in the chain is to a reporter that alone identifies the
    /// court — the reporter table's `implies_court` — so that naming the court again in the
    /// parenthetical is redundant.
    pub chain_implies_court: Vec<bool>,
    /// Whether any case citation in the chain names a court in its court-and-date
    /// parenthetical.
    pub chain_has_court: Vec<bool>,
}

impl ParallelChains {
    /// Is citation `i` a later member of a chain — the one before it a parallel
    /// citation of the same decision?
    #[must_use]
    pub fn continues_chain(&self, i: usize) -> bool {
        self.head[i] != i
    }

    /// Is citation `i` followed immediately by a parallel citation of the same decision,
    /// so that it legitimately carries no court-and-date parenthetical of its own?
    #[must_use]
    pub fn has_parallel_successor(&self, i: usize) -> bool {
        self.head.get(i + 1) == Some(&self.head[i])
    }
}

/// The parallel chains of a scanned document.
///
/// A chain is a run of consecutive case citations, each a parallel citation of the one
/// before it as [`is_parallel_pair`] decides; `tables` says which reporters imply their
/// court. The rules reach this through [`RuleContext::chains`](super::RuleContext::chains),
/// which works it out once per document. The table of authorities and the extractor call
/// it directly.
pub fn parallel_chains(doc: &Document, parsed: &ParsedDocument, tables: &Tables) -> ParallelChains {
    let n = parsed.citations.len();
    let mut head: Vec<usize> = (0..n).collect();
    for i in 1..n {
        if is_parallel_pair(doc, &parsed.citations[i - 1], &parsed.citations[i]) {
            head[i] = head[i - 1];
        }
    }
    let mut chain_has_year = vec![false; n];
    let mut chain_implies_court = vec![false; n];
    let mut chain_has_court = vec![false; n];
    for (i, cite) in parsed.citations.iter().enumerate() {
        if let CiteKind::Case(c) = &cite.kind {
            let h = head[i];
            if c.year.is_some() {
                chain_has_year[h] = true;
            }
            if tables
                .reporter(&c.reporter.value)
                .is_some_and(|(r, _)| r.implies_court.is_some())
            {
                chain_implies_court[h] = true;
            }
            if c.court.is_some() {
                chain_has_court[h] = true;
            }
        }
    }
    for i in 0..n {
        let h = head[i];
        chain_has_year[i] = chain_has_year[h];
        chain_implies_court[i] = chain_implies_court[h];
        chain_has_court[i] = chain_has_court[h];
    }
    ParallelChains {
        head,
        chain_has_year,
        chain_implies_court,
        chain_has_court,
    }
}
