//! Everything a rule reads, and the sink it reports into.

use std::cell::{OnceCell, RefCell};

use super::finding::Finding;
use super::parallel_chains::ParallelChains;
use crate::config::Config;
use crate::data::Tables;
use crate::diagnostic::{self, Diagnostic};
use crate::parse::{ParsedDocument, Patterns};
use crate::source::Document;

/// Everything a rule reads while it runs over one document, and the sink it reports into.
///
/// [`super::run_all`] builds one per document and hands it to every rule in turn. A rule
/// reads the document, its parse and the tables through the fields, and reports through
/// [`RuleContext::push`], which is where the configuration decides whether a finding is
/// kept and gives it a severity and a rule number. [`RuleContext::finish`] hands back
/// what was kept.
pub struct RuleContext<'run> {
    /// The configuration the document is linted under: the schema, the options a rule
    /// reads, and the severities and rule numbers [`RuleContext::push`] applies.
    pub config: &'run Config,
    /// The reference tables of the configured citation system, with any `[[reporters]]`
    /// and `[[courts]]` the configuration adds.
    pub tables: &'run Tables,
    /// The patterns compiled from `tables`, for a rule that searches the text itself
    /// rather than the citations the scanner found.
    pub patterns: &'run Patterns,
    /// The year "in the future" is measured against, resolved by [`crate::Linter`] from
    /// the configuration and the host. A rule reads it here and never from a clock:
    /// `SystemTime::now()` compiles for wasm32-unknown-unknown and panics when called.
    pub current_year: i32,
    /// The document as read: its blocks, in document order, each with the normalised text
    /// that every offset in `parsed` is a byte offset into.
    pub doc: &'run Document,
    /// The citations the scanner found in `doc`, in document order, with their
    /// string-citation groups.
    pub parsed: &'run ParsedDocument,
    /// Rules borrow the parse immutably while they run, so the sink needs interior
    /// mutability. Cloning the citation list into every rule instead cost more than the
    /// scan itself.
    out: RefCell<Vec<Diagnostic>>,
    /// The parallel chains, computed by the first rule to ask for them.
    chains: OnceCell<ParallelChains>,
}

impl<'run> RuleContext<'run> {
    /// A context for running the rules over `doc`, whose scan is `parsed`, with nothing
    /// reported yet. `current_year` is the year [`crate::Linter`] has already resolved, not
    /// a reading of a clock.
    pub fn new(
        config: &'run Config,
        tables: &'run Tables,
        patterns: &'run Patterns,
        current_year: i32,
        doc: &'run Document,
        parsed: &'run ParsedDocument,
    ) -> Self {
        RuleContext {
            config,
            tables,
            patterns,
            current_year,
            doc,
            parsed,
            out: RefCell::new(Vec::new()),
            chains: OnceCell::new(),
        }
    }

    /// The parallel chains of the document: see [`ParallelChains`].
    pub fn chains(&self) -> &ParallelChains {
        self.chains
            .get_or_init(|| super::parallel_chains(self.doc, self.parsed, self.tables))
    }

    /// Whether `rule`, an id from [`super::ids`], can produce a finding in this run: the
    /// active manual states it, and it is configured at a severity that is neither `off`
    /// nor a warning that `no_warnings` suppresses. A rule asks before work whose only use
    /// is a finding; [`RuleContext::push`] checks again, so a rule that does not ask costs
    /// time and nothing else.
    pub fn enabled(&self, rule: &str) -> bool {
        self.config.is_enabled(rule)
    }

    /// Report `f`.
    ///
    /// A finding under a rule that is not [`enabled`](RuleContext::enabled) is dropped, and
    /// so is one whose block is not in the document. Otherwise it takes the configured
    /// severity and the manual's rule number, its range is clamped to the block and widened
    /// to character boundaries, and the text that range covers becomes its snippet.
    pub fn push(&self, f: Finding) {
        if !self.enabled(f.rule) {
            return;
        }
        let severity = self.config.severity(f.rule);
        let Some(location) = self.doc.locate(f.block, f.range) else {
            return;
        };
        let snippet = self.doc.blocks[f.block].text[location.start..location.end].to_string();
        self.out.borrow_mut().push(Diagnostic {
            rule: f.rule.to_string(),
            severity,
            message: f.message,
            schema_rule: self.config.schema_rule(f.rule),
            location,
            snippet,
            suggestion: f.suggestion,
            notes: f.notes,
        });
    }

    /// The normalised text of block `block`, which every citation's offsets are byte
    /// offsets into. Empty for an index past the last block.
    pub fn block_text(&self, block: usize) -> &str {
        self.doc
            .blocks
            .get(block)
            .map(|b| b.text.as_str())
            .unwrap_or("")
    }

    /// End the run and hand back everything reported, in document order, with a finding
    /// that one rule made twice in the same words about the same span kept once.
    pub fn finish(self) -> Vec<Diagnostic> {
        let mut out = self.out.into_inner();
        diagnostic::sort_and_dedup(&mut out);
        out
    }
}
