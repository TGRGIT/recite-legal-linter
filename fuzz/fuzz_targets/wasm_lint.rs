//! Bytes through the browser module's `lint`, held to the wire format the page reads.
//!
//! Each input is linted as a `.txt` and as a `.md`.
//!
//! The core hands out byte offsets; the page indexes in UTF-16 code units, and legal prose
//! is full of characters where the two disagree — `§` is two bytes and one unit. One
//! field that escaped the conversion was the bug `tests/offsets.rs` was written for:
//! `42 U.S.C. §1983` silently became `42 U.S.C. § 983` in the file the writer downloaded.
//! That test checks four sentences; this checks the same promises of anything:
//!
//! * every span is inside its block, in code units, and splits no surrogate pair;
//! * every finding's span covers its snippet, and every correction's original is its
//!   citation's text;
//! * splicing a correction's edits into its original, as the page does, gives exactly
//!   its `corrected`; and a contested span quotes what it covers;
//! * and "accept all" — every correction moved into block coordinates, as
//!   `rebuildEdits` does, and handed to `rewrite` — rebuilds the file. A refusal there
//!   is the page telling the writer that an edit it offered "does not line up with the
//!   document", and off `wasm32` it panics with "function not implemented on non-wasm32
//!   targets" instead, which is the finding.
//!
//! Plain text and Markdown only: those are the paths through `lint` that cannot fail, so
//! any `Err` is a bug rather than a bad file.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    for name in ["brief.txt", "brief.md"] {
        let json = recite_wasm::lint(data, name, "", recite_fuzz::YEAR, "[]")
            .unwrap_or_else(|_| panic!("the page could not lint {name}"));
        let report = recite_fuzz::check_wire(&json);
        let edits = recite_fuzz::accept_all(&report);
        recite_wasm::rewrite(data, name, &edits).unwrap_or_else(|_| {
            panic!("accepting every correction in {name} could not be written back: {edits}")
        });
    }
});
