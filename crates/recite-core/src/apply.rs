//! Turning findings into corrected text.
//!
//! Every rule that can derive a replacement mechanically attaches one to its
//! [`Diagnostic`] as a `suggestion`, and that suggestion replaces exactly the text its
//! `location` covers. This module is the applier, and it is what a walkthrough — show
//! the citation, show the correction, let the writer choose — is built on.
//!
//! Three things make this more than a string splice.
//!
//! # Two rules can want the same bytes
//!
//! `123 F.3rd 456 (2d Cir. 1920)` draws both `reporter-ordinal-form`, which says the
//! ordinal is written `F.3d`, and `reporter-series-year`, which says a 1920 decision
//! belongs in `F.` — on the identical span, with incompatible answers. Picking one is
//! guessing, and picking the *wrong* one leaves text that still fails to lint.
//!
//! So a contested span is not applied. It becomes a [`Choice`], which the caller puts to
//! the writer. That is not a limitation of the applier; it is the honest shape of the
//! problem, and it is exactly what a walkthrough is for.
//!
//! # A deletion has to close the gap it leaves
//!
//! Twelve rules suggest the empty string — `et al.`, a redundant court, a leading "The".
//! Each span covers the words alone, so a plain splice leaves `Jones Company , 123`. The
//! rule is right that the words must go; how the sentence closes up afterwards is a
//! property of applying the edit, not of finding the problem, which is why it is handled
//! here rather than by widening twelve spans and changing what twelve snippets show.
//!
//! # An edit is against the text as it was
//!
//! Every span comes from one lint run, so applying one edit invalidates the offsets of
//! every later one. Edits are therefore applied right to left, and [`Plan`] holds them in
//! that order.

use std::cmp::Reverse;
use std::ops::Range;
use std::result;

use crate::diagnostic::Diagnostic;
use crate::source::Document;

/// One replacement: `replacement` takes the place of `range` in block `block`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The block it changes: an index into the document's blocks.
    pub block: usize,
    /// Where the replaced text starts, as a byte offset into the block's text.
    pub start: usize,
    /// Where it ends, exclusive. An edit whose `end` is its `start` is an insertion.
    pub end: usize,
    /// What takes its place. An empty one is a deletion, and applying it also takes a space
    /// beside it where that closes the gap (see [`effective`]).
    pub replacement: String,
    /// The rule that asked for it, for attribution in an interface.
    pub rule: String,
}

impl Edit {
    fn overlaps(&self, other: &Edit) -> bool {
        self.block == other.block && self.start < other.end && other.start < self.end
    }
}

/// A span two or more rules want to rewrite differently.
///
/// Not an error and not something to resolve by precedence: the rules are each correct
/// about their own concern and the writer is the one who knows which they meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The block the contested span is in.
    pub block: usize,
    /// Where the contested span starts, as a byte offset into the block's text.
    pub start: usize,
    /// Where it ends, exclusive.
    pub end: usize,
    /// The competing replacements, each with the rule that proposed it, in the order the
    /// rules reported them.
    pub options: Vec<(String, String)>,
}

/// An edit that was dropped, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The edit as it was proposed.
    pub edit: Edit,
    /// Why it was dropped.
    pub reason: SkipReason,
}

/// Why [`plan`] dropped an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// Its span overlaps one already taken, so applying both is not well defined.
    OverlapsAnother,
}

/// What can be applied, what must be asked about, and what was dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Ready to apply, ordered last-to-first so that applying them in sequence keeps
    /// every remaining offset valid.
    pub edits: Vec<Edit>,
    /// Spans the rules want rewritten in more than one way, for the writer to settle. None
    /// of their replacements is among `edits`.
    pub choices: Vec<Choice>,
    /// Edits dropped because they overlap one already taken or a contested span, in the
    /// order the rules reported them.
    pub skipped: Vec<Skipped>,
}

impl Plan {
    /// Whether there is nothing to apply and nothing to ask about. What was skipped does
    /// not count: nothing can be done with it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty() && self.choices.is_empty()
    }
}

/// Work out what `diagnostics` would change.
///
/// Identical suggestions for the same span are one edit — two rules agreeing is not a
/// conflict. Different suggestions for the same span become a [`Choice`]. Of two edits
/// that merely overlap, the earlier-reported one wins and the other is recorded in
/// [`Plan::skipped`] rather than dropped silently.
pub fn plan<'a>(diagnostics: impl IntoIterator<Item = &'a Diagnostic>) -> Plan {
    let mut proposed: Vec<Edit> = Vec::new();
    for d in diagnostics {
        let Some(replacement) = d.suggestion.as_ref() else {
            continue;
        };
        proposed.push(Edit {
            block: d.location.block,
            start: d.location.start,
            end: d.location.end,
            replacement: replacement.clone(),
            rule: d.rule.clone(),
        });
    }

    // Group the exactly-coincident spans: those are agreements or conflicts, and the
    // difference is whether the replacements match.
    let mut plan = Plan::default();
    let mut taken: Vec<Edit> = Vec::new();
    let mut i = 0;
    while i < proposed.len() {
        let here: Vec<Edit> = proposed
            .iter()
            .filter(|e| {
                e.block == proposed[i].block
                    && e.start == proposed[i].start
                    && e.end == proposed[i].end
            })
            .cloned()
            .collect();
        // Only handle the group at its first member, so it is processed once.
        if here[0] != proposed[i] {
            i += 1;
            continue;
        }

        let mut distinct: Vec<&Edit> = Vec::new();
        for e in &here {
            if !distinct.iter().any(|d| d.replacement == e.replacement) {
                distinct.push(e);
            }
        }

        if distinct.len() > 1 {
            plan.choices.push(Choice {
                block: here[0].block,
                start: here[0].start,
                end: here[0].end,
                options: distinct
                    .iter()
                    .map(|e| (e.replacement.clone(), e.rule.clone()))
                    .collect(),
            });
        } else {
            taken.push(here[0].clone());
        }
        i += 1;
    }

    // Contested spans are nobody's to apply, so an edit overlapping one is dropped too:
    // splicing around a span whose content is still in question writes text the writer
    // has not agreed to.
    let contested: Vec<Edit> = plan
        .choices
        .iter()
        .map(|c| Edit {
            block: c.block,
            start: c.start,
            end: c.end,
            replacement: String::new(),
            rule: String::new(),
        })
        .collect();

    let mut kept: Vec<Edit> = Vec::new();
    for e in taken {
        if contested.iter().any(|c| c.overlaps(&e)) || kept.iter().any(|k| k.overlaps(&e)) {
            plan.skipped.push(Skipped {
                edit: e,
                reason: SkipReason::OverlapsAnother,
            });
            continue;
        }
        kept.push(e);
    }

    // Last first, so that applying them in order never invalidates the next one — and of
    // two that begin at one place, the wider first. An insertion where a deletion starts
    // touches it without overlapping, so both are kept; applied first, the insertion
    // would be inside the range the deletion then removes.
    kept.sort_by_key(|e| Reverse((e.block, e.start, e.end)));
    plan.edits = kept;
    plan
}

/// The edits for `block`, with each span widened the way applying it would widen it, in
/// the order they are applied: last first, and of two at one place the wider first.
///
/// A deletion closes the gap it leaves (see `close_the_gap`), which means the range it
/// actually removes is not always the range it reports. A caller that wants to apply some
/// subset of the edits — a walkthrough settling a contested span, say — cannot splice the
/// reported ranges and get the same answer, so this hands back the ranges that would
/// really be used. Splicing them in the order given is [`apply_to_block`] — that is how it
/// is defined, so the two cannot disagree — and so is any stable sort of them by start,
/// latest first, which is what the page does with them.
///
/// Every range is measured against `text` as it is, not as the edits to its right have
/// left it. A deletion closes up only with a space no other edit claims — the space at
/// the end of the edit before it, or the place an insertion goes, is not its to take —
/// and falls back to the space after it, if that one is free. And an edit that is not a
/// slice of `text`, or overlaps one further left, is dropped, as [`plan`] would drop it:
/// nothing a caller passes can make the splice land inside a character.
#[must_use]
pub fn effective(text: &str, block: usize, edits: &[Edit]) -> Vec<Edit> {
    effective_within(text, block, edits, |_| 0..text.len())
}

/// [`effective`], with each edit closing up only inside the range `within` gives it.
///
/// The walkthrough's edits are relative to a citation and travel as offsets into it, so
/// a deletion at the citation's first word cannot take the space in front of it: that
/// byte is not in the citation, has no offset there, and is the text between it and the
/// sentence before. Given the citation as the bound, such a deletion takes the space
/// after it instead, if that is in bounds, and otherwise closes nothing.
pub fn effective_within(
    text: &str,
    block: usize,
    edits: &[Edit],
    within: impl Fn(&Edit) -> Range<usize>,
) -> Vec<Edit> {
    let mut mine: Vec<Edit> = edits
        .iter()
        .filter(|e| {
            e.block == block
                && e.start <= e.end
                && e.end <= text.len()
                && text.is_char_boundary(e.start)
                && text.is_char_boundary(e.end)
        })
        .cloned()
        .collect();
    mine.sort_by_key(|e| (e.start, e.end));

    // In position order, a range overlaps one already kept exactly when it starts before
    // the furthest end kept so far; zero-width insertions touch and are all kept.
    let mut kept: Vec<Edit> = Vec::with_capacity(mine.len());
    let mut furthest = 0;
    for e in mine {
        if e.start >= furthest {
            furthest = furthest.max(e.end);
            kept.push(e);
        }
    }

    // Widened left to right, so that of two deletions reaching for one space the first
    // has it. The ranges are disjoint and in order, so a widening by one byte can only
    // run into the edit on either side of it: the one before as it was finally settled,
    // the one after as it was reported.
    //
    // Only a deletion of something closes up. An empty replacement of an empty range
    // removes nothing and leaves no gap, and widening one deletes a space nobody asked to
    // lose — and, beside an insertion at the same place, moves left of it and out of
    // the order every splice here depends on.
    for i in 0..kept.len() {
        let (start, end) = (kept[i].start, kept[i].end);
        if !kept[i].replacement.is_empty() || start == end {
            continue;
        }
        let mut options = vec![close_the_gap(text, start, end)];
        if options[0].0 < start && text[end..].starts_with(' ') {
            options.push((start, end + 1));
        }
        let bound = within(&kept[i]);
        let free = |&(s, e): &(usize, usize)| {
            let candidate = Edit {
                start: s,
                end: e,
                ..kept[i].clone()
            };
            // The range as reported is always free; a widened one has to stay in bounds
            // and clear of its neighbours.
            (s, e) == (start, end)
                || (bound.start <= s
                    && e <= bound.end
                    && (i == 0 || !candidate.overlaps(&kept[i - 1]))
                    && kept.get(i + 1).is_none_or(|next| !candidate.overlaps(next)))
        };
        if let Some(&(s, e)) = options.iter().find(|o| free(o)) {
            kept[i].start = s;
            kept[i].end = e;
        }
    }
    // Still in position order after widening, so reversed this is right to left, with
    // an insertion after the deletion that starts where it does rather than inside it.
    kept.reverse();
    kept
}

/// Apply every edit for `block` to `text`.
///
/// `edits` may name other blocks; those are ignored. Order does not matter: the ranges
/// are [`effective`]'s, spliced in the order it gives them, so every range still names
/// the text it was measured against when its turn comes. Edits that overlap are a
/// mistake [`plan`] never makes, and of two that do only the one further left is applied.
#[must_use]
pub fn apply_to_block(text: &str, block: usize, edits: &[Edit]) -> String {
    let mut out = text.to_string();
    for e in effective(text, block, edits) {
        out.replace_range(e.start..e.end, &e.replacement);
    }
    out
}

/// Widen a deletion by one adjacent space so the sentence closes up.
///
/// `Jones Company et al., 123` deletes `et al.` and must not leave `Jones Company , 123`;
/// `Roe et al. v. Wade` must not leave `Roe  v. Wade`. Take the space *before* the
/// deletion when what follows is punctuation or another space, and the one after it
/// otherwise — which is the difference between removing a parenthetical mid-sentence and
/// removing a word from a name. Never touch more than one space, and never a newline: a
/// deletion is not a licence to reflow.
fn close_the_gap(text: &str, start: usize, end: usize) -> (usize, usize) {
    let before_is_space = text[..start].ends_with(' ');
    let after = text[end..].chars().next();
    let after_is_space = after == Some(' ');
    let after_is_close = matches!(after, Some(',') | Some(';') | Some('.') | Some(')') | None);

    if before_is_space && (after_is_space || after_is_close) {
        (start - 1, end)
    } else if after_is_space && !before_is_space && start > 0 {
        (start, end + 1)
    } else {
        (start, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::{Location, Severity};
    use crate::source::markdown;

    fn diag(rule: &str, start: usize, end: usize, suggestion: Option<&str>) -> Diagnostic {
        Diagnostic {
            rule: rule.to_string(),
            severity: Severity::Warning,
            message: String::new(),
            schema_rule: String::new(),
            location: Location {
                block: 0,
                block_label: "paragraph 1".into(),
                start,
                end,
                line: None,
                column: None,
            },
            snippet: String::new(),
            suggestion: suggestion.map(str::to_string),
            notes: Vec::new(),
        }
    }

    #[test]
    fn a_suggestion_replaces_its_own_span() {
        let text = "The claim arises under 42 U.S.C. 1983.";
        let d = [diag(
            "section-symbol-missing",
            23,
            37,
            Some("42 U.S.C. § 1983"),
        )];
        let p = plan(&d);
        assert_eq!(p.edits.len(), 1);
        assert_eq!(
            apply_to_block(text, 0, &p.edits),
            "The claim arises under 42 U.S.C. § 1983."
        );
    }

    #[test]
    fn edits_apply_right_to_left_so_earlier_offsets_stay_valid() {
        let text = "Smith v. Jones Company, 123 F.3rd 456 (2d Cir. 1990).";
        let d = [
            diag("case-name-abbreviation", 15, 22, Some("Co.")),
            diag("reporter-ordinal-form", 28, 33, Some("F.3d")),
        ];
        let p = plan(&d);
        assert_eq!(p.edits.len(), 2);
        // Sorted last-first.
        assert_eq!(p.edits[0].start, 28);
        assert_eq!(
            apply_to_block(text, 0, &p.edits),
            "Smith v. Jones Co., 123 F.3d 456 (2d Cir. 1990)."
        );
    }

    #[test]
    fn a_deletion_before_punctuation_takes_the_space_in_front_of_it() {
        let text = "Smith v. Jones Company et al., 123 F.3d 456.";
        let d = [diag("case-name-et-al", 23, 29, Some(""))];
        let p = plan(&d);
        assert_eq!(
            apply_to_block(text, 0, &p.edits),
            "Smith v. Jones Company, 123 F.3d 456."
        );
    }

    #[test]
    fn a_deletion_between_words_leaves_exactly_one_space() {
        let text = "Roe et al. v. Wade, 410 U.S. 113.";
        let d = [diag("case-name-et-al", 4, 10, Some(""))];
        let p = plan(&d);
        assert_eq!(
            apply_to_block(text, 0, &p.edits),
            "Roe v. Wade, 410 U.S. 113."
        );
    }

    #[test]
    fn a_deletion_at_the_start_of_a_block_keeps_the_following_space() {
        let text = "The Smith Co. v. Jones.";
        let d = [diag("case-name-leading-the", 0, 3, Some(""))];
        let p = plan(&d);
        assert_eq!(apply_to_block(text, 0, &p.edits), " Smith Co. v. Jones.");
    }

    #[test]
    fn two_rules_wanting_the_same_span_differently_is_a_choice_not_a_guess() {
        let d = [
            diag("reporter-ordinal-form", 18, 23, Some("F.3d")),
            diag("reporter-series-year", 18, 23, Some("F.")),
        ];
        let p = plan(&d);
        assert!(p.edits.is_empty(), "a contested span must not be applied");
        assert_eq!(p.choices.len(), 1);
        assert_eq!(
            p.choices[0].options,
            vec![
                ("F.3d".to_string(), "reporter-ordinal-form".to_string()),
                ("F.".to_string(), "reporter-series-year".to_string()),
            ]
        );
    }

    #[test]
    fn two_rules_agreeing_on_a_span_is_one_edit() {
        let d = [
            diag("reporter-ordinal-form", 18, 23, Some("F.3d")),
            diag("reporter-spacing", 18, 23, Some("F.3d")),
        ];
        let p = plan(&d);
        assert_eq!(p.edits.len(), 1);
        assert!(p.choices.is_empty());
    }

    #[test]
    fn an_edit_overlapping_a_contested_span_is_skipped_rather_than_applied_around_it() {
        let d = [
            diag("reporter-ordinal-form", 18, 23, Some("F.3d")),
            diag("reporter-series-year", 18, 23, Some("F.")),
            diag("some-wider-rule", 10, 25, Some("whatever")),
        ];
        let p = plan(&d);
        assert!(p.edits.is_empty());
        assert_eq!(p.choices.len(), 1);
        assert_eq!(p.skipped.len(), 1);
        assert_eq!(p.skipped[0].edit.rule, "some-wider-rule");
    }

    #[test]
    fn effective_spans_splice_to_the_same_text_the_applier_produces() {
        // The property a caller applying a subset depends on: naive right-to-left
        // splicing of the effective spans equals what apply_to_block does.
        for text in [
            "Smith v. Jones Company et al., 123 F.3d 456.",
            "Roe et al. v. Wade, 410 U.S. 113.",
            "The Smith Co. v. Jones.",
        ] {
            let d = [
                diag("a", 4, 10, Some("")),
                diag("b", text.len() - 1, text.len(), Some("!")),
            ];
            let p = plan(&d);
            let mut naive = text.to_string();
            for e in &effective(text, 0, &p.edits) {
                naive.replace_range(e.start..e.end, &e.replacement);
            }
            assert_eq!(naive, apply_to_block(text, 0, &p.edits), "on {text:?}");
        }
    }

    #[test]
    fn a_diagnostic_with_no_suggestion_proposes_nothing() {
        let d = [diag("reporter-unknown", 0, 4, None)];
        assert!(plan(&d).is_empty());
    }

    #[test]
    fn overlapping_edits_keep_the_first_and_record_the_second() {
        let d = [
            diag("first", 10, 20, Some("a")),
            diag("second", 15, 25, Some("b")),
        ];
        let p = plan(&d);
        assert_eq!(p.edits.len(), 1);
        assert_eq!(p.edits[0].rule, "first");
        assert_eq!(p.skipped.len(), 1);
        assert_eq!(p.skipped[0].reason, SkipReason::OverlapsAnother);
    }

    /// The `apply` fuzz target's crash, minimised: an insertion at the start of a block
    /// and a deletion of its first word. They touch rather than overlap, so `plan` keeps
    /// both, and the applier spliced them in the order they came. Insertion first, the
    /// deletion's range then lay inside the inserted text — here inside a three-byte
    /// `\u{fffd}`, so the splice panicked; with ASCII it would quietly have deleted the
    /// insertion and kept the word.
    #[test]
    fn an_insertion_where_a_deletion_starts_survives_it() {
        let text = "dcut5";
        let insert = diag("insert", 0, 0, Some("\u{fffd}\u{fffd}"));
        let delete = diag("delete", 0, 4, Some(""));
        for d in [[insert.clone(), delete.clone()], [delete, insert]] {
            let p = plan(&d);
            assert_eq!(p.edits.len(), 2, "touching is not overlapping");
            assert_eq!(
                p.edits[0].rule, "delete",
                "of two at one place the wider goes first"
            );
            assert_eq!(apply_to_block(text, 0, &p.edits), "\u{fffd}\u{fffd}5");
            let eff = effective(text, 0, &p.edits);
            assert_eq!(
                eff.iter().map(|e| e.rule.as_str()).collect::<Vec<_>>(),
                ["delete", "insert"],
                "a caller splicing these in order, or sorting them stably by start, \
                 must meet the deletion first"
            );
        }
    }

    /// The `apply` fuzz target's second crash, minimised: a Markdown paragraph ending in a
    /// space, and two edits at its end, an insertion and an empty replacement of nothing.
    /// The empty one was widened into the space, which put it before the insertion, and
    /// spliced first it left the insertion's offset past the end of the text.
    ///
    /// Handed to the applier directly, as the page's edits are: through [`plan`] the two
    /// are one span wanted two ways, which is a choice for the writer and applies neither.
    #[test]
    fn an_empty_edit_of_nothing_closes_no_gap() {
        let doc = markdown::parse("\u{fffd}\u{fffd}\u{fffd}\n1 000\n[ee \n", None);
        let text = &doc.blocks[0].text;
        assert!(text.ends_with(' '), "{text:?}");
        let at = text.len();
        let edit = |replacement: &str| Edit {
            block: 0,
            start: at,
            end: at,
            replacement: replacement.into(),
            rule: replacement.into(),
        };
        let (insert, nothing) = (edit("["), edit(""));
        for edits in [[insert.clone(), nothing.clone()], [nothing, insert]] {
            assert_eq!(apply_to_block(text, 0, &edits), format!("{text}["));
        }
        let d = [
            diag("insert", at, at, Some("[")),
            diag("nothing", at, at, Some("")),
        ];
        assert_eq!(plan(&d).choices.len(), 1, "one span wanted two ways");
    }

    #[test]
    fn a_deletion_closes_up_with_a_space_no_other_edit_claims() {
        // `Roe ` is the first edit's, space and all, so the deletion takes the space after
        // it instead; and the ranges it reports do not overlap, which is what lets the
        // page splice them itself.
        let text = "Roe et al. v. Wade";
        let d = [
            diag("name", 0, 4, Some("Doe ")),
            diag("et-al", 4, 10, Some("")),
        ];
        let p = plan(&d);
        assert_eq!(apply_to_block(text, 0, &p.edits), "Doe v. Wade");
        let eff = effective(text, 0, &p.edits);
        assert!(eff.windows(2).all(|w| w[1].end <= w[0].start), "{eff:?}");
    }

    #[test]
    fn an_edit_that_is_not_a_slice_of_the_text_is_dropped() {
        // Inside the `§`, past the end, and backwards: each one a panic in a splice.
        let text = "42 U.S.C. §1983";
        let edit = |start, end| Edit {
            block: 0,
            start,
            end,
            replacement: " ".into(),
            rule: "test".into(),
        };
        let edits = [edit(11, 11), edit(20, 21), edit(5, 3)];
        assert!(effective(text, 0, &edits).is_empty());
        assert_eq!(apply_to_block(text, 0, &edits), text);
    }
}

// ---------------------------------------------------------------------------
// Rebuilding the file
// ---------------------------------------------------------------------------

/// Why a document cannot be rebuilt from its blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRewrite {
    /// The reader kept no copy of the file — `.docx`, and anything read from blocks
    /// somebody else inferred, like a PDF.
    NoSource,
    /// A block carries no map back to the file, so an offset in it means nothing there.
    NoOffsets,
    /// Two edits map onto overlapping bytes of the file, which has no single answer.
    Overlap,
}

/// The original file with `edits` applied, or why it cannot be produced.
///
/// The edits are in block coordinates — where a rule reported them — and the file is not
/// the blocks: a plain-text reader joins hard-wrapped lines with a space, and a Markdown
/// reader drops emphasis markers, so writing the block text back out would reflow the
/// writer's paragraphs and strip their italics. Each edit is therefore mapped through the
/// block's own segment map onto the bytes it came from, and spliced there, leaving every
/// byte nobody edited exactly as it was.
///
/// `.docx` has no such map — its segments are empty by construction, because a character
/// offset in a paragraph does not identify a position in the XML — so it answers
/// [`NoRewrite::NoSource`] rather than guessing.
///
/// # Errors
///
/// [`NoRewrite::NoSource`] if the document kept no copy of its file, as a `.docx` and a
/// PDF do not; [`NoRewrite::NoOffsets`] if an edit names a block the document does not
/// have, is not a range of its block's text, or cannot be mapped through the block's
/// segments onto whole characters of the file; and [`NoRewrite::Overlap`] if two edits
/// map onto overlapping bytes of the file.
pub fn rewrite(doc: &Document, edits: &[Edit]) -> result::Result<String, NoRewrite> {
    let source = doc.source.as_deref().ok_or(NoRewrite::NoSource)?;

    let mut mapped: Vec<(usize, usize, &str)> = Vec::with_capacity(edits.len());
    for e in edits {
        let block = doc.blocks.get(e.block).ok_or(NoRewrite::NoOffsets)?;
        if e.start > e.end || e.end > block.text.len() {
            return Err(NoRewrite::NoOffsets);
        }
        let start = block.orig_offset(e.start).ok_or(NoRewrite::NoOffsets)?;
        let end = block.orig_end(e.end).ok_or(NoRewrite::NoOffsets)?;
        if start > end || end > source.len() {
            return Err(NoRewrite::NoOffsets);
        }
        mapped.push((start, end, e.replacement.as_str()));
    }

    // Two blocks can map onto the same bytes only if something is wrong; refuse rather
    // than write one of them over the other.
    mapped.sort_by_key(|&(start, end, _)| (start, end));
    for pair in mapped.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(NoRewrite::Overlap);
        }
    }

    let mut out = source.to_string();
    for &(start, end, replacement) in mapped.iter().rev() {
        if !out.is_char_boundary(start) || !out.is_char_boundary(end) {
            return Err(NoRewrite::NoOffsets);
        }
        out.replace_range(start..end, replacement);
    }
    Ok(out)
}

#[cfg(test)]
mod rewrite_tests {
    use super::*;
    use crate::source::{markdown, plain};

    fn edit(block: usize, start: usize, end: usize, replacement: &str) -> Edit {
        Edit {
            block,
            start,
            end,
            replacement: replacement.to_string(),
            rule: "test".into(),
        }
    }

    #[test]
    fn a_plain_text_file_keeps_every_byte_nobody_edited() {
        // Hard-wrapped, which the reader joins with spaces: writing the block text back
        // out would rewrap the writer's paragraph.
        let src = "Respondent relies on Smith v.\nJones Company, 12 F.3d 1 (2d Cir. 1990).\n\nIt does not help.\n";
        let doc = plain::parse(src, None);
        let at = doc.blocks[0].text.find("Company").unwrap();
        let out = rewrite(&doc, &[edit(0, at, at + 7, "Co.")]).unwrap();
        assert_eq!(
            out,
            "Respondent relies on Smith v.\nJones Co., 12 F.3d 1 (2d Cir. 1990).\n\nIt does not help.\n"
        );
    }

    #[test]
    fn a_markdown_emphasis_marker_survives_an_edit_that_ends_at_it() {
        // The bug `orig_end` exists for: mapping the exclusive end through `orig_offset`
        // lands past the closing `*`, and the splice eats the italics.
        let src = "See *Roe v. Wade*, 410 U.S. 113 (1973).\n";
        let doc = markdown::parse(src, None);
        let at = doc.blocks[0].text.find("Roe v. Wade").unwrap();
        let out = rewrite(&doc, &[edit(0, at, at + "Roe v. Wade".len(), "Roe")]).unwrap();
        assert_eq!(out, "See *Roe*, 410 U.S. 113 (1973).\n");
    }

    #[test]
    fn several_edits_across_blocks_all_land() {
        let src = "First, Smith Company v. Jones.\n\nSecond, Brown Company v. Board.\n";
        let doc = plain::parse(src, None);
        let mut edits = Vec::new();
        for (i, block) in doc.blocks.iter().enumerate() {
            let at = block.text.find("Company").unwrap();
            edits.push(edit(i, at, at + 7, "Co."));
        }
        assert_eq!(
            rewrite(&doc, &edits).unwrap(),
            "First, Smith Co. v. Jones.\n\nSecond, Brown Co. v. Board.\n"
        );
    }

    #[test]
    fn no_edits_is_the_file_unchanged() {
        let src = "Nothing to do here.\n";
        let doc = plain::parse(src, None);
        assert_eq!(rewrite(&doc, &[]).unwrap(), src);
    }

    #[test]
    fn a_document_with_no_source_refuses_rather_than_guessing() {
        // What a .docx or a PDF looks like from here: blocks, but no file behind them.
        let mut doc = plain::parse("Smith Company v. Jones.\n", None);
        doc.source = None;
        assert_eq!(rewrite(&doc, &[]), Err(NoRewrite::NoSource));
    }

    #[test]
    fn overlapping_edits_are_refused() {
        let src = "Smith Company v. Jones.\n";
        let doc = plain::parse(src, None);
        assert_eq!(
            rewrite(&doc, &[edit(0, 0, 12, "A"), edit(0, 6, 13, "B")]),
            Err(NoRewrite::Overlap)
        );
    }
}
