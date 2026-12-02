//! A reading as another module claims it — blocks of text with style spans — linted.
//!
//! `recite-reading` is the JSON between the PDF module and the linter, and its spans are
//! "the reader's claim, not a guarantee": a span past the end of its text, inside a
//! character, backwards, or overlapping another is a slice that panics somewhere else
//! entirely. `Block::from_foreign_spans` is the one place that is checked, and this is
//! everything a reader could claim, through the page's own entry point and held to the
//! wire format's invariants after. As in the `pdf` target, an `Err` from
//! `lint_document` is a panic off `wasm32`, and is the finding.
//!
//! Each part of the input is one block: a first line of `page=N [note=TEXT]
//! [spans=START:END:FLAGS,…]`, in bytes as the reader would write them, then the text.
//! The flags are `recite_reading::Emphasis`'s bits: 1 italic, 2 bold, 4 underline,
//! 8 small capitals.
#![no_main]

use libfuzzer_sys::fuzz_target;
use recite::source::{Block, BlockKind, Style};
use recite_fuzz::Words;
use recite_reading::{Emphasis, ReadBlock, Reading};

fn spans(list: &str) -> Vec<(usize, usize, u8)> {
    list.split(',')
        .filter_map(|s| {
            let mut it = s.split(':');
            Some((
                it.next()?.parse().ok()?,
                it.next()?.parse().ok()?,
                it.next()
                    .and_then(|f| f.parse().ok())
                    .unwrap_or(Emphasis::ITALIC),
            ))
        })
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let blocks: Vec<ReadBlock> = recite_fuzz::chunks(data)
        .into_iter()
        .map(|chunk| {
            let (head, text) = chunk.split_once('\n').unwrap_or(("", &chunk));
            let w = Words::new(head);
            ReadBlock {
                note: w.get("note").map(str::to_string),
                page: w.num("page", 1, 0..=u64::from(u32::MAX)) as u32,
                text: text.to_string(),
                spans: w.get("spans").map(spans).unwrap_or_default(),
            }
        })
        .collect();

    // The check the reading's spans meet before anything reads them, asked directly:
    // what survives is sorted, disjoint, and on character boundaries.
    for (i, b) in blocks.iter().enumerate() {
        let block = Block::from_foreign_spans(
            i,
            BlockKind::Body { paragraph: i + 1 },
            b.text.clone(),
            b.spans.iter().map(|&(s, e, _)| {
                (
                    s,
                    e,
                    Style {
                        italic: true,
                        ..Style::default()
                    },
                )
            }),
        );
        for w in block.spans.windows(2) {
            assert!(
                w[0].end <= w[1].start,
                "foreign spans overlap: {:?}",
                block.spans
            );
        }
        for s in &block.spans {
            assert!(
                s.start < s.end
                    && s.end <= block.text.len()
                    && block.text.is_char_boundary(s.start)
                    && block.text.is_char_boundary(s.end),
                "a foreign span {}..{} survived that is not a slice of {:?}",
                s.start,
                s.end,
                block.text
            );
        }
    }

    let reading = Reading {
        warnings: Vec::new(),
        blocks,
    };
    let json = serde_json::to_string(&reading).expect("a reading serialises");
    let report = recite_wasm::lint_document(&json, "brief.pdf", "", recite_fuzz::YEAR, "[]")
        .unwrap_or_else(|_| panic!("the page could not lint a well-formed reading"));
    recite_fuzz::check_wire(&report);
});
