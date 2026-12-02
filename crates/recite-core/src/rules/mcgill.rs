//! Rules the McGill Guide states and the American manuals have no equivalent of.
//!
//! These run only where the Canadian tables are in use. Every rule here is registered
//! with `applies_to = ["mcgill"]` in the catalog, so it is absent from the other schemas
//! rather than merely switched off: an American document cannot collect a finding about
//! square brackets, and no configuration can make it.

use std::ops::Range;

use regex::Regex;

use super::{ids, Finding, RuleContext};
use crate::data::System;
use crate::parse::{CaseCite, Citation, CiteKind, YearBrackets};
use crate::rules::quotes;
use crate::source::Block;

pub fn run(ctx: &RuleContext) {
    if ctx.tables.system() != System::Ca {
        return;
    }
    for cite in &ctx.parsed.citations {
        let CiteKind::Case(case) = &cite.kind else {
            continue;
        };
        check_year_brackets(ctx, cite, case);
    }
    check_section_symbol(ctx);
}

/// McGill 3.4 and 3.7. A reporter whose volumes are organised by year takes the year in
/// square brackets, where it is part of the citation; one whose volumes run independently
/// of the year takes it in round brackets, where it is a comment on the citation. The
/// comma that follows the style of cause moves accordingly: it precedes a square bracket
/// and follows a round one.
fn check_year_brackets(ctx: &RuleContext, cite: &Citation, case: &CaseCite) {
    // The leading year, not `case.year`: where the citation also carries a court-and-date
    // parenthetical, that parenthetical fills `case.year`, and reading it here would
    // report and rewrite the wrong one.
    let Some(lead) = case.leading_year else {
        return;
    };
    let Some((rep, _)) = ctx.tables.reporter(&case.reporter.value) else {
        return;
    };
    let expected = match rep.year_brackets.as_str() {
        "square" => YearBrackets::Square,
        "round" => YearBrackets::Round,
        // A reporter that takes no year of its own says nothing about the brackets.
        _ => return,
    };
    let written = lead.brackets;
    let block = cite.block;
    let text = ctx.block_text(block);
    let span = lead.with_brackets();
    // The parser only builds a leading year from `[dddd]` or `(dddd)`, so these are
    // bracket positions and slicing on them is safe. Checked all the same: a rule that
    // slices a document it did not write must not be the thing that ends the run.
    if span.end > text.len()
        || !text.is_char_boundary(span.start)
        || !text.is_char_boundary(span.end)
    {
        return;
    }
    if written != expected {
        ctx.push(
            Finding::new(
                ids::YEAR_BRACKET_FORM,
                block,
                span,
                format!(
                    "{} is organised by {}, so its year takes {} brackets: {}",
                    rep.abbrev,
                    match expected {
                        YearBrackets::Square => "year",
                        YearBrackets::Round => "volume",
                    },
                    expected.as_str(),
                    expected.wrap(lead.year.value)
                ),
            )
            .suggest(expected.wrap(lead.year.value))
            .note(
                "A reporter whose volume numbers restart each year carries the year in \
                 square brackets, where it is part of the citation; one whose volumes run \
                 on carries it in round brackets, where it is not.",
            ),
        );
        return;
    }
    // The comma: `Name, [2003] 5 WWR 421` against `Name (1994), 124 Sask R 180`.
    let before = text[..span.start].trim_end();
    let after_close = text[span.end..].trim_start();
    // The comma this rule moves is the one after the style of cause. Where the citation
    // opens the block — a footnote, a table entry, a citation with no case name at all —
    // there is no style of cause and so no comma to place, and `case-name-missing` has
    // already said the useful thing. Reporting a missing comma there is a second finding
    // about an absence the writer has been told about once.
    if before.is_empty() {
        return;
    }
    match written {
        YearBrackets::Square if !before.ends_with(',') => {
            ctx.push(Finding::new(
                ids::YEAR_BRACKET_COMMA,
                block,
                span,
                "a square-bracketed year is part of the citation, so the comma after the \
                 style of cause comes before it",
            ));
        }
        YearBrackets::Round if !after_close.starts_with(',') => {
            ctx.push(Finding::new(
                ids::YEAR_BRACKET_COMMA,
                block,
                span,
                "a round-bracketed year is not part of the citation, so the comma after \
                 the style of cause comes after it",
            ));
        }
        _ => {}
    }
}

/// McGill 2.1 writes a statutory section as `s 745` and several as `ss 745, 746`. The
/// section symbol belongs to the American manuals, and a document that uses it is being
/// written to the wrong one.
///
/// Three places where the symbol is not the writer's error and must be left alone: inside
/// a quotation, where McGill 1.5 requires the source be reproduced as it stands; inside a
/// URL, where it is part of an address; and inside a citation to American law, which a
/// Canadian factum may properly give in its own system's form.
fn check_section_symbol(ctx: &RuleContext) {
    if !ctx.enabled(ids::STATUTE_SECTION_SYMBOL) {
        return;
    }
    let mut findings = Vec::new();
    for block in &ctx.doc.blocks {
        let protected = protected_spans(ctx, block);
        for m in section_symbols().find_iter(&block.text) {
            if protected
                .iter()
                .any(|r| r.start <= m.start() && m.end() <= r.end)
            {
                continue;
            }
            let written = m.as_str();
            let plural = written.chars().filter(|c| *c == '\u{a7}').count() > 1;
            findings.push(
                Finding::new(
                    ids::STATUTE_SECTION_SYMBOL,
                    block.index,
                    m.start()..m.end(),
                    format!(
                        "this manual writes a statutory section {:?}, not {written:?}",
                        if plural { "ss" } else { "s" }
                    ),
                )
                .suggest(if plural { "ss" } else { "s" }),
            );
        }
    }
    for f in findings {
        ctx.push(f);
    }
}

/// Ranges of a block within which a section symbol is not the writer's to change.
fn protected_spans(ctx: &RuleContext, block: &Block) -> Vec<Range<usize>> {
    let text = &block.text;
    let mut out: Vec<Range<usize>> = Vec::new();
    for q in quotes::find_quotes(text) {
        out.push(q.start..q.end);
    }
    for m in ctx.patterns.url.find_iter(text) {
        out.push(m.start()..m.end());
    }

    let in_block = ctx
        .parsed
        .citations
        .iter()
        .filter(|c| c.block == block.index);

    for cite in in_block {
        let span = cite.start.min(text.len())..cite.end.min(text.len());
        if !text.is_char_boundary(span.start) || !text.is_char_boundary(span.end) {
            continue;
        }
        if is_american_law(&text[span.clone()]) {
            out.push(span);
        }
    }
    out
}

/// Does this citation name a source in the American system?
fn is_american_law(s: &str) -> bool {
    const MARKS: &[&str] = &[
        "U.S.C.",
        "USC",
        "C.F.R.",
        "CFR",
        "Stat.",
        "Pub. L.",
        "Priv. L.",
        "Fed. Reg.",
    ];
    MARKS.iter().any(|m| s.contains(m))
}

fn section_symbols() -> &'static Regex {
    regex!(r"\u{a7}{1,2}")
}
