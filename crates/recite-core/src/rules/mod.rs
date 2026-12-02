//! Rule implementations.
//!
//! Every rule reads the parsed citations and emits [`Diagnostic`]s tagged with the id it
//! is registered under. Severity and the manual rule number come from the configuration,
//! never from the rule body, so the same finding can be an error in one house style and a
//! warning in another without touching Rust.

pub(crate) mod authority;
pub(crate) mod case_name;
pub(crate) mod court_date;
mod finding;
pub(crate) mod history;
pub mod ids;
pub(crate) mod mcgill;
mod parallel_chains;
pub(crate) mod pincite;
pub(crate) mod quotes;
pub(crate) mod reporter;
mod rule_context;
pub mod shortform;
pub(crate) mod signals;
pub(crate) mod statute;
pub(crate) mod structure;
mod surroundings;
pub(crate) mod typography;

use crate::config::Config;
use crate::data::Tables;
use crate::diagnostic::Diagnostic;
use crate::parse::{ParsedDocument, Patterns};
use crate::source::Document;

pub use finding::Finding;
pub use parallel_chains::{is_parallel_pair, parallel_chains, ParallelChains};
pub use rule_context::RuleContext;
pub(crate) use surroundings::ends_a_sentence;
pub use surroundings::inside_explanatory_reference;

/// Run every rule over a parsed document.
pub fn run_all(
    config: &Config,
    tables: &Tables,
    patterns: &Patterns,
    current_year: i32,
    doc: &Document,
    parsed: &ParsedDocument,
) -> Vec<Diagnostic> {
    let ctx = RuleContext::new(config, tables, patterns, current_year, doc, parsed);
    reporter::run(&ctx);
    case_name::run(&ctx);
    pincite::run(&ctx);
    court_date::run(&ctx);
    history::run(&ctx);
    shortform::run(&ctx);
    signals::run(&ctx);
    statute::run(&ctx);
    quotes::run(&ctx);
    structure::run(&ctx);
    typography::run(&ctx);
    authority::run(&ctx);
    mcgill::run(&ctx);
    ctx.finish()
}
