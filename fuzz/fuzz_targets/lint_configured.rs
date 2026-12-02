//! Text through the linter under every schema and document type, and with a forum.
//!
//! The other linter targets run the default configuration, which is ALWD, a practice
//! document and no forum — so the McGill rules, the Bluebook and Indigo Book variants, the
//! court-filing and academic conventions and the whole authority analysis would never be
//! reached. The first byte of the input chooses among them; the rest is the document.
//!
//! | bits | chooses |
//! |---|---|
//! | 0–1 | schema: alwd, bluebook, indigo, mcgill |
//! | 2–3 | document type: practice, court, academic (3 is practice) |
//! | 4–5 | forum: none, 9th Cir., S.D.N.Y., Cal. |
//! | 6 | `require_citation_context = false` |
//! | 7 | read as Markdown rather than plain text |
#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use recite::source::SourceFormat;
use recite::{Config, Host, Linter};

static LINTERS: LazyLock<Vec<Linter>> = LazyLock::new(|| {
    (0..128u8)
        .map(|bits| {
            let schema = ["alwd", "bluebook", "indigo", "mcgill"][usize::from(bits & 3)];
            let kind = ["practice", "court", "academic", "practice"][usize::from(bits >> 2 & 3)];
            let forum = match bits >> 4 & 3 {
                0 => String::new(),
                n => format!(
                    "[authority]\ncourt = {:?}\n",
                    ["9th Cir.", "S.D.N.Y.", "Cal."][usize::from(n - 1)]
                ),
            };
            let context = bits & 64 == 0;
            let toml = format!(
                "[general]\nschema = {schema:?}\ndocument_type = {kind:?}\n\
                 [options]\nrequire_citation_context = {context}\n{forum}"
            );
            let config = Config::parse_str(&toml, None)
                .unwrap_or_else(|e| panic!("the target's own configuration is valid: {e}\n{toml}"));
            Linter::new(config, Host::in_year(recite_fuzz::YEAR))
        })
        .collect()
});

fuzz_target!(|data: &[u8]| {
    let Some((&bits, text)) = data.split_first() else {
        return;
    };
    let linter = &LINTERS[usize::from(bits & 127)];
    let format = if bits & 128 == 0 {
        SourceFormat::PlainText
    } else {
        SourceFormat::Markdown
    };
    let doc = linter.read(text, None, format).expect("text always reads");
    recite_fuzz::lint(linter, &doc);
});
