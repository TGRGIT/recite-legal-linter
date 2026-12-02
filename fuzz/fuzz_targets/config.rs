//! A `recite.toml`, through the configuration parser and into a working linter.
//!
//! A configuration file can arrive with a repository the writer is merely linting, so it
//! is untrusted input in exactly the way a document is. It can also do more than a
//! document can: `[[reporters]]` and `[[courts]]` entries are merged over the built-in
//! tables and compiled into the scanner's patterns, so a file that parses has to go on to
//! build a linter and lint something, or the half of the work it controls goes untested.
#![no_main]

use std::str;

use libfuzzer_sys::fuzz_target;

use recite::catalog::Catalog;
use recite::source::SourceFormat;
use recite::{Config, Host, Linter};

/// Enough citation to give extra reporters and courts something to match: a case, a
/// short form, a statute, an `Id.`, and a footnote-free paragraph break.
const SAMPLE: &str = "Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165.\n\n\
    Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005); see 42 U.S.C. § 1983 (2018).\n\n\
    Smith v. Jones, 12 Wn.2d 300 (Wash. 1942). Roe, 410 U.S. at 160.";

fuzz_target!(|data: &[u8]| {
    let Ok(text) = str::from_utf8(data) else {
        return;
    };
    let Ok(config) = Config::parse_str(text, None) else {
        return;
    };
    for rule in Catalog::get().ids() {
        let _ = config.severity(rule);
        let _ = config.schema_rule(rule);
        let _ = config.is_enabled(rule);
    }
    let linter = Linter::new(config, Host::in_year(recite_fuzz::YEAR));
    let doc = linter
        .read(SAMPLE.as_bytes(), None, SourceFormat::PlainText)
        .expect("plain text always reads");
    recite_fuzz::lint(&linter, &doc);
});
