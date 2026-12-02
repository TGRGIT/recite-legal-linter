//! The scanner: finding anchors with the compiled patterns, then expanding each anchor
//! outwards under bounded rules — leftwards for a case name, rightwards for a pincite
//! and the court-and-date parenthetical.
//!
//! The builders are split by what they build: [`case`] for reported, unreported and
//! neutral citations, [`short`] for the short forms, [`statute`] for codes and enacted
//! law, and [`secondary`] for periodicals and books.

mod case;
mod paren;
#[expect(
    clippy::module_inception,
    reason = "a leaf module is named after its primary item, `Scanner` (Google Rust style guide)"
)]
mod scanner;
mod secondary;
mod short;
mod statute;

pub(crate) use paren::{read_paren, Paren};
#[cfg(test)]
pub(super) use scanner::unknown_parts;
pub(crate) use scanner::without_line_number;
pub use scanner::Scanner;
pub(crate) use statute::{first_provision, is_subdivision};
