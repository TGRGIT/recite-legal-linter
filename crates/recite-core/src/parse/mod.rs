//! Citation extraction.
//!
//! The scanner finds anchors with the regexes in [`patterns`] and then expands each anchor
//! outwards under bounded rules: leftwards for a case name, rightwards for a pincite and
//! the court-and-date parenthetical. Consecutive citations separated only by `;` (and an
//! optional signal) are collected into a string-citation group, which is what makes the
//! signal-order and order-of-authorities rules possible.
//!
//! The work is divided by what it reads: `signals` the sentence and clause a citation
//! sits in and the signal that introduces it, `pincite` the pinpoint, `names` the
//! case name, `scanner` the citation itself, and `group` the string citation the
//! citations form together.

pub mod model;
pub mod patterns;

mod group;
mod lookahead;
mod names;
mod pincite;
mod scanner;
mod signals;

pub use lookahead::skip_whitespace;
pub(crate) use lookahead::window;
pub use model::*;
pub use patterns::Patterns;

pub use names::is_cross_reference;
pub(crate) use names::{
    listing_case_name, strip_leading_signal as strip_leading_signal_len, tidy_listing_name,
    ListingName,
};
pub use pincite::parse_pincite_parts;
pub use scanner::Scanner;
pub(crate) use scanner::{first_provision, is_subdivision, read_paren, without_line_number, Paren};
pub use signals::{classify_signal, clause_start};

#[cfg(test)]
mod tests;
