//! Bytes, read as a `.docx`, through the whole linter.
//!
//! The archive layer: a zip that is truncated, lies about its sizes, names a part twice
//! or holds one in UTF-16 has to come back as an error or a document, never a panic. The
//! seeds are real archives, so most of what this tries is a damaged one.
//!
//! Every optional part is switched on — headers, footers, comments, tables, notes — so
//! that none of their readers is skipped, and the input's length chooses whether tracked
//! changes are accepted or rejected. The archive limit is lowered from 512 MiB to 8: the
//! check is still made, and a fuzzer has no use for a run that inflates half a gigabyte.
#![no_main]

use libfuzzer_sys::fuzz_target;
use recite::source::docx::{self, DocxOptions, TrackedChanges};

fuzz_target!(|data: &[u8]| {
    let opts = DocxOptions {
        include_footnotes: true,
        include_endnotes: true,
        include_headers: true,
        include_footers: true,
        include_tables: true,
        include_comments: true,
        tracked_changes: if data.len().is_multiple_of(2) {
            TrackedChanges::Accept
        } else {
            TrackedChanges::Reject
        },
        max_uncompressed_bytes: 8 << 20,
    };
    if let Ok(doc) = docx::parse(data, None, &opts) {
        recite_fuzz::lint(recite_fuzz::linter(), &doc);
    }
});
