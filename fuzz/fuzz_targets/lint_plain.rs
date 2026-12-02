//! Bytes, read as a plain-text file, through the whole linter.
//!
//! The reader decodes leniently and joins hard-wrapped lines, the scanner and the twelve
//! rule families run over what it made, and the report, the table of authorities and the
//! citation list are rendered in every format and the fixes applied. Twice, because
//! linting is meant to be a pure function: a `HashMap` iterated where order matters gives
//! a different answer from a second map in the same process, and nothing else would see
//! it.
#![no_main]

use libfuzzer_sys::fuzz_target;
use recite::source::SourceFormat;

fuzz_target!(|data: &[u8]| {
    let linter = recite_fuzz::linter();
    let doc = linter
        .read(data, None, SourceFormat::PlainText)
        .expect("plain text always reads");
    let first = recite_fuzz::lint(linter, &doc);
    let again = linter.lint_document(&doc);
    assert_eq!(
        first.diagnostics, again.diagnostics,
        "the same document linted twice gave two answers"
    );
});
