//! Comparing the case name a writer gave with the one CourtListener records.
//!
//! `lookup-case-name-mismatch` turns on `NameMatcher::agree`, and both of its arguments
//! are free text — one from the document, one from a server. Beyond not panicking on
//! either, the comparison is an equivalence in the two ways that can be stated without
//! knowing which names are the same case: every name agrees with itself, and agreement
//! does not depend on which side is the record. Neither is written down in the source,
//! and both follow from how it is built — `side_agrees` looks for an acronym in both
//! directions precisely so that it is symmetric — so a counterexample is a name the rule
//! would argue with for reasons of argument order.
//!
//! The input is the written name, a newline, and the recorded one.
#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use recite::lookup::NameMatcher;

static MATCHER: LazyLock<NameMatcher> =
    LazyLock::new(|| NameMatcher::new(recite_fuzz::linter().tables().case_words()));

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let (written, recorded) = text.split_once('\n').unwrap_or((&text, ""));
    for name in [written, recorded] {
        assert!(
            MATCHER.agree(name, name),
            "{name:?} does not agree with itself"
        );
    }
    assert_eq!(
        MATCHER.agree(written, recorded),
        MATCHER.agree(recorded, written),
        "{written:?} and {recorded:?} agree in one order and not the other"
    );
});
