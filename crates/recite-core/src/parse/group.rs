//! String-citation grouping: consecutive citations separated only by `;` (and an
//! optional signal) form one group, which is what the signal-order and
//! order-of-authorities rules reason about.

use super::{signals, Citation, SignalUse};
use crate::source::Document;

// ---------------------------------------------------------------------------
// String-citation grouping
// ---------------------------------------------------------------------------

/// Assign group ids and per-citation signals. Returns the size of each group.
pub(super) fn assign_groups(citations: &mut [Citation], doc: &Document) -> Vec<usize> {
    let mut sizes: Vec<usize> = Vec::new();
    let mut group = 0usize;
    let mut position = 0usize;
    for i in 0..citations.len() {
        let same_group = if i == 0 {
            false
        } else {
            let prev = &citations[i - 1];
            let cur = &citations[i];
            // Up to a label in front of the citation, not through it: `; **Cite** *Doe v.
            // Roe*` is joined by its semicolon as `; *Doe v. Roe*` is.
            prev.block == cur.block && {
                let text = &doc.blocks[cur.block].text;
                let lo = prev.end.min(cur.lead_end()).min(text.len());
                let hi = cur.lead_end().min(text.len());
                joins_string_cite(&text[lo..hi])
            }
        };
        if same_group {
            position += 1;
        } else {
            if i > 0 {
                sizes.push(position + 1);
            }
            group = sizes.len();
            position = 0;
        }
        let cur = &citations[i];
        let text = &doc.blocks[cur.block].text;
        let lead_end = cur.lead_end();
        let lead_start = if position == 0 {
            let floor = if i > 0 && citations[i - 1].block == cur.block {
                citations[i - 1].end
            } else {
                0
            };
            signals::signal_lead_start(text, lead_end, floor)
        } else {
            let prev_end = citations[i - 1].end.min(lead_end).min(text.len());
            let seg = &text[prev_end..lead_end.min(text.len())];
            prev_end + seg.find(';').map(|k| k + 1).unwrap_or(0)
        };
        let lead = &text[lead_start.min(lead_end)..lead_end];
        let signal = signals::classify_signal(lead).map(|(sig, issue)| {
            let t = lead.trim_end();
            let trimmed = t.trim_start();
            let off = t.len() - trimmed.len();
            SignalUse {
                signal: sig,
                text: trimmed.to_string(),
                start: lead_start + off,
                end: lead_start + off + trimmed.len(),
                issue,
                capitalised: trimmed.chars().next().is_some_and(|c| c.is_uppercase()),
            }
        });
        let cur = &mut citations[i];
        cur.group = group;
        cur.position = position;
        cur.signal = signal;
    }
    if !citations.is_empty() {
        sizes.push(position + 1);
    }
    sizes
}

/// Does the text between two citations keep them in the same string citation?
fn joins_string_cite(between: &str) -> bool {
    let t = between.trim();
    if t.is_empty() {
        return false;
    }
    let Some(rest) = t.strip_prefix(';') else {
        return false;
    };
    let rest = rest.trim();
    rest.is_empty() || signals::classify_signal(rest).is_some()
}
