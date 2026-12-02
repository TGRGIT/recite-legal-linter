//! Edits, as the page sends them, through `apply` — against a document as recite read it.
//!
//! The input's first byte says which reader (even: plain text, odd: Markdown); then the
//! first part is a document, and each later part is an edit as the page's `rewrite` call
//! carries one: a first line of `BLOCK START END` in UTF-16 code units over the block's
//! text, and the replacement. They are converted to bytes as `recite-wasm` does, which
//! always lands on a character boundary or refuses.
//!
//! `apply::rewrite` is the function that must take whatever it is given — the page can
//! send anything — and answer an error rather than panic. `apply_to_block` and
//! `effective` are held to what they promise each other, for edits that do not overlap
//! (what `plan` hands them): splicing the ranges `effective` reports, in the order it
//! gives them, is exactly `apply_to_block`.
#![no_main]

use libfuzzer_sys::fuzz_target;
use recite::apply::{self, Edit};
use recite::source::SourceFormat;
use recite_wasm::offsets;

fuzz_target!(|data: &[u8]| {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let parts = recite_fuzz::chunks(rest);
    let Some((document, edits)) = parts.split_first() else {
        return;
    };
    let format = if selector % 2 == 1 {
        SourceFormat::Markdown
    } else {
        SourceFormat::PlainText
    };
    let doc = recite_fuzz::linter()
        .read(document.as_bytes(), None, format)
        .expect("text always reads");

    let mut parsed = Vec::new();
    for chunk in edits {
        let (head, replacement) = chunk.split_once('\n').unwrap_or((chunk, ""));
        let n: Vec<usize> = head
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect();
        let [block, s16, e16, ..] = n[..] else {
            continue;
        };
        let Some(text) = doc.blocks.get(block).map(|b| &b.text) else {
            continue;
        };
        let Some((start, end)) = offsets::byte_range(text, s16, e16) else {
            continue;
        };
        parsed.push(Edit {
            block,
            start,
            end,
            replacement: replacement.to_string(),
            rule: String::new(),
        });
    }

    if let (Some(source), Ok(rebuilt)) = (doc.source.as_deref(), apply::rewrite(&doc, &[])) {
        assert_eq!(rebuilt, source, "rewriting with no edits changed the file");
    }
    let _ = apply::rewrite(&doc, &parsed);

    // What `plan` would have kept: the first of any two that overlap.
    let mut disjoint: Vec<Edit> = Vec::new();
    for e in parsed {
        if !disjoint
            .iter()
            .any(|d| d.block == e.block && d.start < e.end && e.start < d.end)
        {
            disjoint.push(e);
        }
    }
    for (i, block) in doc.blocks.iter().enumerate() {
        let applied = apply::apply_to_block(&block.text, i, &disjoint);
        let mut spliced = block.text.clone();
        // In the order `effective` gives them, which is the order they apply in. The page
        // re-sorts them, stably, by start; that keeps this order, so it is the same splice.
        let effective = apply::effective(&block.text, i, &disjoint);
        // Widening a deletion by a space can carry it into its neighbour, and then the
        // page's splice and the library's disagree: say so rather than splice nonsense.
        // Overlap is strict, as `Edit::overlaps` has it: an insertion at the point a
        // deletion starts touches it and is not inside it.
        for w in effective.windows(2) {
            assert!(
                !(w[1].start < w[0].end && w[0].start < w[1].end),
                "effective edits overlap once widened, in block {i}: {:?} and {:?} over {:?}",
                w[1],
                w[0],
                block.text
            );
        }
        for e in &effective {
            spliced.replace_range(e.start..e.end, &e.replacement);
        }
        assert_eq!(
            spliced, applied,
            "splicing the effective edits of block {i} is not what apply_to_block does"
        );
    }
});
