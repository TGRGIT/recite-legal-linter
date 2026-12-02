//! Reference tables: reporters, courts, and the derived matching regexes.
//!
//! The tables ship as TOML embedded at compile time and can be extended from a user
//! `recite.toml`. Everything a rule needs to reason about a reporter — the years it
//! covers, its sibling series, which courts report to it — lives here rather than in the
//! rule implementations.

mod courts;
mod normalise;
mod schema;
mod tables;

pub use crate::catalog::System;

pub use courts::ResolvedCourt;
pub(crate) use normalise::longest_first;
pub use normalise::{
    abbreviation_key, fold_apostrophes, is_official_record, is_register, looks_like_periodical,
    lower_first, plural_abbreviation, same_folded, tolerant_pattern, upper_first,
};
pub use schema::{
    CaseWords, Code, CodeClass, Court, CourtClass, EntityDesignations, HistoryPhrases, Reporter,
    UsVolumeAnchor, Variation,
};
pub use tables::{compile, Tables};
