//! Typeface rules.
//!
//! These only run on inputs that carry character formatting — `.docx` and Markdown. On a
//! plain-text file [`crate::source::Block::emphasis`] returns `Unknown` and nothing is
//! reported, so a `.txt` draft never collects a wall of "not italicised" findings.

use super::{ids, Finding, RuleContext};
use crate::parse::{Citation, CiteKind, Signal, SignalUse};
use crate::source::{Block, Emphasis};

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let mut findings = Vec::new();

    for cite in citations {
        let Some(block) = ctx.doc.blocks.get(cite.block) else {
            continue;
        };
        if !block.has_style_info {
            continue;
        }

        if let Some(sig) = cite.signal.as_ref() {
            // ALWD 3.4: a signal word that serves as the verb of the writer's own
            // sentence is set in roman, not italics. A signal that follows prose and closes the
            // sentence with its citation is doing that work — "For examples of the
            // doctrine, see Roe v. Wade, 410 U.S. 113 (1973)." A citation clause, which
            // also follows prose, is set off with commas and the sentence goes on.
            let verb = signal_is_a_verb(&block.text, sig, cite);
            if sig.signal != Signal::None && !verb {
                // ALWD 8.3(b): a punctuation mark after an italicised component is set
                // in roman unless it belongs to the component. The comma after `E.g.` is
                // a separator, not part of the signal; the period inside `e.g.` and `cf.`
                // is.
                let end = trim_separator(&block.text, sig.start, sig.end);
                if let Some(f) = emphasis_finding(
                    block,
                    sig.start,
                    end,
                    ids::SIGNAL_NOT_ITALIC,
                    &format!("the signal {:?} is not italicised", sig.text),
                ) {
                    findings.push(f);
                }
            }
        }

        match &cite.kind {
            CiteKind::Case(case) => {
                // ALWD 19.2(a)(2)FN: in an academic footnote the case name of a FULL
                // citation is set in ordinary type; only a short-form reference to it is
                // italicised. Checking for italics there would fire on every footnote.
                let roman_here = ctx.config.document_type.full_cite_case_name_is_roman()
                    && !case.short_form
                    && !case.name_is_short;
                if let Some(name) = case.name.as_ref() {
                    if !roman_here {
                        if let Some(f) = emphasis_finding(
                            block,
                            name.start,
                            name.end,
                            ids::CASE_NAME_NOT_ITALIC,
                            &format!("the case name {:?} is not italicised", name.value),
                        ) {
                            findings.push(f);
                        }
                    }
                    // The comma has no footnote exception: 19.2(a)(2)FN restates
                    // 19.2(a)(1)'s roman comma between the case name and the rest of the
                    // citation unchanged, so it is checked whether or not the name itself
                    // is roman here.
                    if let Some(f) = comma_finding(block, name.end) {
                        findings.push(f);
                    }
                }
            }
            CiteKind::Id(idc) => {
                let end = cite.start + idc.raw.len();
                // The period is part of the keyword under the American manuals and is
                // italicised with it. McGill writes `ibid` with no period at all
                // ([schema.mcgill] abbreviation_periods = false), so the message must not
                // promise one the manual never prints.
                let message = if idc.raw.ends_with('.') {
                    format!(
                        "{:?} is not italicised; it is set in italics including its period",
                        idc.raw
                    )
                } else {
                    format!("{:?} is not italicised", idc.raw)
                };
                if let Some(f) =
                    emphasis_finding(block, cite.start, end, ids::ID_NOT_ITALIC, &message)
                {
                    findings.push(f);
                }
            }
            CiteKind::Supra(s) => {
                if let Some(f) = emphasis_finding(
                    block,
                    s.keyword.start,
                    s.keyword.end,
                    ids::SUPRA_NOT_ITALIC,
                    &format!("{:?} is not italicised", s.keyword.value),
                ) {
                    findings.push(f);
                }
            }
            _ => {}
        }
    }

    for f in findings {
        ctx.push(f);
    }
}

/// The signal without the separator that follows it: `E.g.,` is italicised as `E.g.`
/// with the comma in ordinary type (8.3(b)). The period inside the abbreviation stays.
fn trim_separator(text: &str, start: usize, end: usize) -> usize {
    let span = &text[start..end];
    let trimmed = span.trim_end();
    let trimmed = trimmed.strip_suffix(',').unwrap_or(trimmed).trim_end();
    if trimmed.is_empty() {
        end
    } else {
        start + trimmed.len()
    }
}

/// Is this signal the verb of a textual sentence rather than an introductory signal?
///
/// ALWD 3.4 exempts the verb use from italics. The tell used here is grammatical: prose
/// leads into it and the citation ends the sentence, so the signal is carrying the
/// sentence rather than labelling a citation set off inside one (2.1(b)).
///
/// It is a heuristic, and it errs towards silence. A lower-case signal that opens the
/// LAST citation clause of a sentence meets both conditions and is a signal all the same,
/// so its missing italics go unreported — a sentence that ends in a clause such as
/// `, e.g., Hood v. Nat'l R.R. Passenger Corp., 72 F. Supp. 3d 888 (N.D. Ill. 2014).`,
/// a shape ALWD 2.1(b)'s own examples take. Narrowing the test the other way would
/// report the verb use instead, which is worse: a rule that reports correct prose is
/// worse than one that stays quiet. The catalog summary says so, so the reader is not
/// told the check is complete when it is not.
fn signal_is_a_verb(text: &str, sig: &SignalUse, cite: &Citation) -> bool {
    if sig.capitalised {
        return false; // a capitalised signal opens a citation sentence (2.1(a))
    }
    let before = text[..sig.start].trim_end();
    let leads_with_prose = !before.is_empty() && !before.ends_with(['.', ';', ':', '!', '?']);
    let ends_the_sentence = text[cite.end..]
        .trim_start()
        .trim_start_matches(['.', ')', '"', '\''])
        .trim()
        .is_empty();
    leads_with_prose && ends_the_sentence
}

/// ALWD 19.2(a)(1) requires the case name and its internal punctuation in italics and, in
/// the same breath, roman type for the comma between the name and the rest of the
/// citation. Every other typeface rule here looks for absent emphasis;
/// this one looks for emphasis that should not be there.
fn comma_finding(block: &Block, name_end: usize) -> Option<Finding> {
    let rest = block.text.get(name_end..)?;
    if !rest.starts_with(',') {
        return None;
    }
    let comma = name_end..name_end + 1;
    // `All` is the only emphasis a single character can carry; `Unknown` means the input
    // has no formatting to read.
    if block.emphasis(comma.clone()) != Emphasis::All {
        return None;
    }
    Some(
        Finding::new(
            ids::CASE_NAME_COMMA_ITALIC,
            block.index,
            comma,
            "the comma after the case name is italicised; it is set in ordinary type",
        )
        .note("Italicise the case name up to and including its own final period, and stop there."),
    )
}

fn emphasis_finding(
    block: &Block,
    start: usize,
    end: usize,
    rule: &'static str,
    message: &str,
) -> Option<Finding> {
    match block.emphasis(start..end) {
        Emphasis::All | Emphasis::Unknown => None,
        Emphasis::None => Some(Finding::new(
            rule,
            block.index,
            start..end,
            message.to_string(),
        )),
        Emphasis::Partial => Some(
            Finding::new(
                rule,
                block.index,
                start..end,
                message.replacen("is not italicised", "is only partly italicised", 1),
            )
            .note("Italicise the whole span, including internal punctuation."),
        ),
    }
}
