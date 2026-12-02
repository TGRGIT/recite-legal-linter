//! Structural rules: unbalanced parentheses and doubled punctuation inside a citation.

use super::{ids, Finding, RuleContext};
use crate::parse::{Citation, CiteKind};
use crate::{parse, source};

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let mut findings = Vec::new();

    let chains = ctx.chains();
    for (i, cite) in citations.iter().enumerate() {
        let text = ctx.block_text(cite.block);
        // The citation whose place in the sentence decides: the decision a history or a
        // parallel reporter belongs to, since `aff’d, 546 U.S. 100 (2006)` ends the
        // citation sentence its decision began (19.8).
        let head = super::history::history_root(ctx.doc, ctx.parsed, ctx.tables, chains, i)
            .unwrap_or(chains.head[i]);
        if let Some(at) = missing_sentence_period(text, cite, &citations[head]) {
            findings.push(Finding::new(
                ids::CITATION_SENTENCE_PERIOD,
                cite.block,
                at..at,
                "a citation sentence ends with a period",
            ));
        }
        // An unclosed parenthetical: the scanner stopped because it could not balance one.
        let i = parse::skip_whitespace(text, cite.end);
        if i < text.len() && text.as_bytes()[i] == b'(' && !closes(text, i) {
            findings.push(Finding::new(
                ids::CITATION_UNBALANCED_PARENS,
                cite.block,
                i..text.len(),
                "a parenthetical opened here is never closed",
            ));
        }

        // Look a few characters either side as well: the scanner stops *before* a
        // doubled mark (`100,, 105`, `Id..`), so the mark itself sits just outside the
        // citation's own span.
        let lo = source::floor_char_boundary(text, cite.start.saturating_sub(3));
        let hi = source::ceil_char_boundary(text, (cite.end + 3).min(text.len()));
        let span = lo..hi;
        let body = &text[span.clone()];
        for m in ctx.patterns.doubled_punct.find_iter(body) {
            findings.push(Finding::new(
                ids::DOUBLE_PUNCTUATION,
                cite.block,
                span.start + m.start()..span.start + m.end(),
                format!(
                    "doubled punctuation {:?} inside a citation",
                    m.as_str().trim_end()
                ),
            ));
        }
        for (s, e) in double_periods(body) {
            findings.push(Finding::new(
                ids::DOUBLE_PUNCTUATION,
                cite.block,
                span.start + s..span.start + e,
                "doubled period inside a citation",
            ));
        }
    }

    // `Id..` once matched both the doubled-punctuation pattern and the doubled-period scan,
    // so one defect reached the writer as two identical errors. The pattern no longer
    // looks for periods, but two findings from the two searches at one place are still one
    // defect. Keyed on the start alone: the searches match different amounts of what
    // follows a mark, so their ranges can differ by a character.
    findings.sort_by_key(|f| (f.rule, f.range.start, f.range.end));
    findings.dedup_by(|a, b| a.rule == b.rule && a.range.start == b.range.start);
    for f in findings {
        ctx.push(f);
    }
}

/// Where a citation sentence's missing final period belongs, if one is missing.
///
/// ALWD 2.1(a): a citation sentence opens with a capital letter and closes with a
/// period, as any sentence does. A citation *clause* (2.1(b)) is set off inside a
/// sentence with commas and takes no period of its own, so the test is narrow: the
/// citation has to stand alone and to end the block. Anything followed by more text is
/// left alone, because whether that text continues the sentence is not something the
/// scanner can tell.
fn missing_sentence_period(text: &str, cite: &Citation, head: &Citation) -> Option<usize> {
    // Nothing but whitespace may follow: a citation mid-paragraph may be a clause.
    let after = text.get(cite.end..)?;
    if !after.trim().is_empty() {
        return None;
    }
    // A citation clause opens after a comma; a citation sentence opens the block, or
    // follows one that ended. A label in front of the citation is neither, and is not
    // read: `**Citation** *Doe v. Roe*, ...` opens a sentence as `Citation: ...` does.
    let head = if head.block == cite.block { head } else { cite };
    let lead_end = head.lead_end();
    let lead_start = parse::clause_start(text, lead_end);
    let lead = text.get(lead_start..lead_end)?.trim();
    let opens_a_sentence = lead.is_empty() || parse::classify_signal(lead).is_some();
    if !opens_a_sentence {
        return None;
    }
    let before = text[..cite.end].trim_end();
    if before.ends_with(['.', '!', '?']) {
        return None;
    }
    // A bare `Id` with no period is id-form's business rather than this rule's; an `Id.`
    // with a pinpoint after it — `Id. at 387` — is a citation sentence like any other,
    // and its sentence ends with a period.
    if let CiteKind::Id(id) = &cite.kind {
        id.pincite.as_ref()?;
    }
    Some(before.len())
}

/// Does the parenthesis at `open` have a matching close?
///
/// Looking only for *some* later `)` is not enough: `(7th Cir. 2005 (per curiam) and on`
/// has one, but the outer parenthetical is still open. Depth has to be counted.
fn closes(text: &str, open: usize) -> bool {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    for &b in &bytes[open..] {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Exactly two consecutive periods — three or more is an ellipsis, not a typo.
fn double_periods(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'.' && b[i + 1] == b'.' {
            let before_ok = i == 0 || b[i - 1] != b'.';
            let after_ok = i + 2 >= b.len() || b[i + 2] != b'.';
            if before_ok && after_ok {
                out.push((i, i + 2));
                i += 2;
                continue;
            }
            // Skip the whole run of periods.
            while i < b.len() && b[i] == b'.' {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::double_periods;

    #[test]
    fn balance_is_counted_not_guessed() {
        assert!(super::closes("(a) rest", 0));
        assert!(super::closes("(a (b)) rest", 0));
        assert!(!super::closes("(a (b) rest", 0));
        assert!(!super::closes("(a rest", 0));
    }

    #[test]
    fn two_periods_only() {
        assert_eq!(double_periods("Id.."), vec![(2, 4)]);
        assert!(double_periods("a . . . b").is_empty());
        assert!(double_periods("a...b").is_empty());
        assert!(double_periods("U.S. 113").is_empty());
        assert_eq!(double_periods("Wade.. 410").len(), 1);
    }
}
