//! Bytes, read as a PDF by `recite-pdf`, and the reading linted by `recite-wasm`.
//!
//! The PDF reader is the one part of the page that parses a binary format with a
//! third-party object layer (`lopdf`), and then runs float arithmetic over what it found
//! to infer lines, paragraphs, footnotes and underlining. A panic in either half is a tab
//! that dies with `unreachable executed`, and a loop that does not terminate is a tab
//! that never answers — which is what libFuzzer's `-timeout` is for, and what
//! `MAX_OPERATORS` and `MAX_FORM_DEPTH` say they prevent.
//!
//! A reading that comes back goes on, as JSON, through `recite_wasm::lint_document` —
//! the page's own entry point — and the report it writes is held to the wire format's
//! invariants. That call cannot fail for a reading the reader wrote and a default
//! configuration; off `wasm32` an `Err` from it would panic with "function not
//! implemented on non-wasm32 targets", and that panic is the finding.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(reading) = recite_pdf::parse(data) else {
        return;
    };
    let json = serde_json::to_string(&reading).expect("a reading serialises");
    let report = recite_wasm::lint_document(&json, "brief.pdf", "", recite_fuzz::YEAR, "[]")
        .unwrap_or_else(|_| panic!("the page could not lint a reading the PDF reader wrote"));
    recite_fuzz::check_wire(&report);
});
