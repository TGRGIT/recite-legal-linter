//! Bytes, read as a Markdown file, through the whole linter.
//!
//! Markdown is the reader that rewrites the most: emphasis markers are dropped and
//! recorded as style spans, so typeface rules run, and every block keeps a segment map
//! back to the file so that a fix can be spliced into the original bytes. That map is
//! what `apply::rewrite` walks, and an empty set of edits must give back the file exactly
//! as it was — "leaving every byte nobody edited exactly as it was" is its promise.
#![no_main]

use libfuzzer_sys::fuzz_target;
use recite::apply;
use recite::source::SourceFormat;

fuzz_target!(|data: &[u8]| {
    let linter = recite_fuzz::linter();
    let doc = linter
        .read(data, None, SourceFormat::Markdown)
        .expect("Markdown always reads");
    recite_fuzz::lint(linter, &doc);
    if let (Some(source), Ok(rebuilt)) = (doc.source.as_deref(), apply::rewrite(&doc, &[])) {
        assert_eq!(rebuilt, source, "rewriting with no edits changed the file");
    }
});
