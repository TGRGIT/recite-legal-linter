//! The whole diagnostic, not just which rule fired.
//!
//! The corpus drivers (`tests/corpus.rs`, `tests/rule_examples.rs`, `tests/schemas.rs`
//! and the rest) between them assert the *set of rule ids* each of the corpus texts
//! produces, and nothing more. That is the
//! right contract for those files — it is what the corpora are written to state — but it
//! leaves every message, severity, manual reference, span, line/column, snippet,
//! suggestion and note free to change with nothing to notice. A restructuring that
//! quietly reorders rule execution, or loses a suggestion, or shifts a span by one
//! character, passes all of them.
//!
//! So this file records the rest: for every corpus text under every schema, the complete
//! sorted diagnostics plus the document statistics, rendered into checked-in text files
//! that a human can read in a diff — one per schema and corpus, at
//! `tests/data/golden/<schema>/<corpus>.txt`, so that a corpus's goldens go where it
//! goes. It is the regression net the architecture work is done against.
//!
//! Regenerate after a deliberate change, and read the diff:
//!
//! ```text
//! RECITE_BLESS=1 cargo test --test golden
//! git diff tests/data/golden
//! ```
//!
//! Two details are deliberate.
//!
//! **The order is imposed here, not taken from `Diagnostic::cmp`.** That ordering keys on
//! `(block, start, end, rule)`, so two diagnostics from the same rule on the same span
//! tie, and `sort` is stable — meaning their relative order is really rule *execution*
//! order. Sorting the rendered form instead makes the file independent of the order the
//! rules run in, which is exactly the thing a refactor is entitled to change.
//!
//! **The three `Duration`s in `Stats` are excluded.** They are wall-clock measurements;
//! they differ every run.

#![expect(
    clippy::disallowed_methods,
    reason = "reads and writes the checked-in golden files"
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{env, fs};

use serde::Deserialize;

use recite::catalog::Schema;
use recite::source::plain;
use recite::{Config, Diagnostic, Linter};

/// The corpora, by the file name they are recorded under.
const CORPORA: &[(&str, &str)] = &[
    ("corpus.toml", include_str!("data/corpus.toml")),
    (
        "rule_examples.toml",
        include_str!("data/rule_examples.toml"),
    ),
    ("indigo.toml", include_str!("data/indigo.toml")),
    ("mcgill.toml", include_str!("data/mcgill.toml")),
];

const SCHEMAS: &[(&str, Schema)] = &[
    ("alwd", Schema::Alwd),
    ("bluebook", Schema::Bluebook),
    ("indigo", Schema::Indigo),
    ("mcgill", Schema::McGill),
];

/// Just enough of each corpus entry to run it.
///
/// The corpora do not share a shape: most use `[[check]]` with an `id`, and the
/// example corpora use `[[example]]` keyed by chapter, because there the chapter and the
/// order within it *are* the identity. Both are read into the same pair.
#[derive(Deserialize)]
struct AnyCorpus {
    #[serde(default)]
    check: Vec<Entry>,
    #[serde(default)]
    example: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    /// `[[check]]` corpora.
    #[serde(default)]
    id: Option<String>,
    /// `[[example]]` corpora, which have no id of their own.
    #[serde(default)]
    chapter: Option<String>,
    text: String,
}

/// Every entry of a corpus as `(stable id, text to lint)`.
fn entries(corpus_name: &str, raw: &str) -> Vec<(String, String)> {
    let parsed: AnyCorpus =
        toml::from_str(raw).unwrap_or_else(|e| panic!("{corpus_name} is malformed: {e}"));
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for e in parsed.check.into_iter().chain(parsed.example) {
        let base = match (&e.id, &e.chapter) {
            (Some(id), _) => id.clone(),
            (None, Some(chapter)) => chapter.clone(),
            (None, None) => panic!("{corpus_name} has an entry with neither id nor chapter"),
        };
        // A chapter names many examples, and two entries may repeat a text; the running
        // number within the key is what makes each line of the golden addressable.
        let n = seen.entry(base.clone()).or_insert(0);
        *n += 1;
        let id = if e.id.is_some() {
            base
        } else {
            format!("{base}#{n:03}")
        };
        // ` ... ` is the corpora's shorthand for "and then, later"; the other drivers
        // expand it the same way, so the golden must lint what they lint.
        out.push((id, e.text.replace(" ... ", "\n\n")));
    }
    out
}

fn linter(schema: Schema) -> Linter {
    common::linter_under(schema)
}

/// One diagnostic, rendered so that every field it carries appears exactly once.
fn render_diagnostic(d: &Diagnostic) -> String {
    use std::fmt::Write as _;

    let mut s = String::new();
    let loc = &d.location;
    let _ = writeln!(
        s,
        "  - {} [{}] {}",
        d.rule,
        d.severity.as_str(),
        d.schema_rule
    );
    let _ = write!(
        s,
        "    at: block {} ({}) {}..{}",
        loc.block, loc.block_label, loc.start, loc.end
    );
    match (loc.line, loc.column) {
        (Some(l), Some(c)) => {
            let _ = writeln!(s, " line {l} col {c}");
        }
        _ => {
            let _ = writeln!(s);
        }
    }
    let _ = writeln!(s, "    msg: {}", d.message);
    let _ = writeln!(s, "    snippet: {:?}", d.snippet);
    if let Some(sug) = &d.suggestion {
        let _ = writeln!(s, "    suggest: {sug:?}");
    }
    for n in &d.notes {
        let _ = writeln!(s, "    note: {n}");
    }
    s
}

/// The golden text for one corpus under one schema.
fn render(linter: &Linter, corpus_name: &str, raw: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(256 * 1024);
    for (id, text) in entries(corpus_name, raw) {
        let report = linter
            .lint_str(&text, None)
            .expect("linting a string cannot fail");

        let _ = writeln!(out, "== {corpus_name} :: {id}");
        let _ = writeln!(
            out,
            "  stats: {} blocks, {} bytes, {} citations",
            report.stats.blocks, report.stats.bytes, report.stats.citations
        );
        for w in &report.warnings {
            let _ = writeln!(out, "  warning: {w}");
        }

        // The imposed total order: sort the rendered forms, so the file does not
        // depend on the order the rules happen to run in.
        let mut rendered: Vec<String> = report.diagnostics.iter().map(render_diagnostic).collect();
        rendered.sort();
        for r in &rendered {
            out.push_str(r);
        }
        out.push('\n');
    }
    out
}

/// Where one corpus's goldens under one schema live: `golden/<schema>/<corpus>.txt`, the
/// corpus named without its `.toml`.
fn golden_path(schema: &str, corpus_name: &str) -> PathBuf {
    let stem = corpus_name.strip_suffix(".toml").unwrap_or(corpus_name);
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/golden")
        .join(schema)
        .join(format!("{stem}.txt"))
}

#[test]
fn every_diagnostic_is_what_it_was() {
    let bless = env::var("RECITE_BLESS").is_ok();
    let mut stale = Vec::new();

    for (name, schema) in SCHEMAS {
        let linter = linter(*schema);
        for (corpus_name, raw) in CORPORA {
            let actual = render(&linter, corpus_name, raw);
            let path = golden_path(name, corpus_name);

            if bless {
                fs::create_dir_all(path.parent().unwrap()).expect("create tests/data/golden");
                fs::write(&path, &actual).expect("write the golden file");
                continue;
            }

            let expected = fs::read_to_string(&path).unwrap_or_else(|_| {
                panic!(
                    "{} does not exist. Generate it with:\n    \
                     RECITE_BLESS=1 cargo test --test golden",
                    path.display()
                )
            });
            if expected != actual {
                stale.push(format!(
                    "  {name}/{corpus_name}: {}",
                    first_difference(&expected, &actual)
                ));
            }
        }
    }

    assert!(
        stale.is_empty(),
        "the diagnostics changed for {} schema and corpus pair(s):\n{}\n\nIf the change is \
         intended, regenerate and review the diff:\n    RECITE_BLESS=1 cargo test --test golden\n    \
         git diff tests/data/golden",
        stale.len(),
        stale.join("\n")
    );
}

/// The first differing line, with a little context, so a failure names the entry rather
/// than dumping half a megabyte into the terminal.
fn first_difference(expected: &str, actual: &str) -> String {
    let mut heading = "(start of file)";
    let line_pairs = expected.lines().zip(actual.lines()).enumerate();
    for (i, (e, a)) in line_pairs {
        if let Some(h) = e.strip_prefix("== ") {
            heading = h;
        }
        if e != a {
            return format!("line {} under {heading}\n    was: {e}\n    now: {a}", i + 1);
        }
    }
    format!(
        "identical for {} lines, then the length changed ({} lines expected, {} now)",
        expected.lines().count().min(actual.lines().count()),
        expected.lines().count(),
        actual.lines().count()
    )
}

/// Every corpus entry must appear in every schema's golden file, so that a corpus entry
/// added without regenerating fails rather than silently going unchecked.
#[test]
fn the_goldens_cover_every_corpus_entry() {
    if env::var("RECITE_BLESS").is_ok() {
        return;
    }
    for (name, _) in SCHEMAS {
        for (corpus_name, raw) in CORPORA {
            let expected_ids: Vec<String> = entries(corpus_name, raw)
                .into_iter()
                .map(|(id, _)| format!("== {corpus_name} :: {id}"))
                .collect();
            let path = golden_path(name, corpus_name);
            let text = fs::read_to_string(&path).unwrap_or_else(|_| {
                panic!("{} is missing; run with RECITE_BLESS=1", path.display())
            });
            let present: BTreeSet<&str> = text.lines().filter(|l| l.starts_with("== ")).collect();
            let missing: Vec<&String> = expected_ids
                .iter()
                .filter(|id| !present.contains(id.as_str()))
                .collect();
            assert!(
                missing.is_empty(),
                "{} is missing {} entries, the first being {:?}. \
                 Regenerate with RECITE_BLESS=1.",
                path.display(),
                missing.len(),
                missing.first()
            );
        }
    }
}

/// Every golden file is one a corpus writes, so that a corpus removed or renamed leaves
/// no stale goldens behind to be read as current.
#[test]
fn every_golden_file_belongs_to_a_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/golden");
    let mut wanted = BTreeSet::new();
    for (name, _) in SCHEMAS {
        for (corpus_name, _) in CORPORA {
            wanted.insert(golden_path(name, corpus_name));
        }
    }
    let mut stray = Vec::new();
    for schema_dir in fs::read_dir(&root).expect("read tests/data/golden") {
        let schema_dir = schema_dir.expect("an entry of tests/data/golden").path();
        let files: Vec<PathBuf> = if schema_dir.is_dir() {
            fs::read_dir(&schema_dir)
                .expect("read a schema's goldens")
                .map(|e| e.expect("a golden file").path())
                .collect()
        } else {
            vec![schema_dir]
        };
        stray.extend(files.into_iter().filter(|f| !wanted.contains(f)));
    }
    assert!(
        stray.is_empty(),
        "golden files no corpus writes: {stray:?}. Delete them, or regenerate with \
         RECITE_BLESS=1 if a corpus moved."
    );
}

/// The two ways into the rules must agree.
///
/// `Linter::lint_str` reads a document, scans it and runs the rules in one call. A host
/// that cannot use it — the browser build, which has no clock to time the phases with —
/// drives `Scanner` and `rules::run_all` by hand instead. Nothing asserted that the two
/// produce the same findings, and the browser is the route users actually meet.
#[test]
fn the_split_path_produces_the_same_diagnostics() {
    for (_, schema) in SCHEMAS {
        let linter = linter(*schema);
        for (corpus_name, raw) in CORPORA {
            for (id, text) in entries(corpus_name, raw) {
                let whole = linter.lint_str(&text, None).unwrap().diagnostics;
                let doc = plain::parse(&text, None);
                let split = linter.lint_document(&doc).diagnostics;
                assert_eq!(
                    whole, split,
                    "{corpus_name} :: {id} differs between lint_str and \
                     Scanner + rules::run_all",
                );
            }
        }
    }
}

/// The same, with `require_citation_context` turned off.
///
/// The two routes agreed under the default only because the scanner's own default
/// happened to match the configured one; `lint_document` never applied the setting at
/// all. Flipping it is what makes this test able to fail, and it did.
#[test]
fn the_split_path_honours_the_scanner_setting() {
    let mut cfg = Config::default();
    cfg.options.require_citation_context = false;
    let relaxed = common::linter_for(cfg);
    let strict = linter(Schema::Alwd);

    let mut the_setting_mattered = 0usize;
    for (corpus_name, raw) in CORPORA {
        for (id, text) in entries(corpus_name, raw) {
            let whole = relaxed.lint_str(&text, None).unwrap().diagnostics;
            let doc = plain::parse(&text, None);
            assert_eq!(
                whole,
                relaxed.lint_document(&doc).diagnostics,
                "{corpus_name} :: {id} differs with require_citation_context = false",
            );
            if whole != strict.lint_str(&text, None).unwrap().diagnostics {
                the_setting_mattered += 1;
            }
        }
    }
    // Without this the test above could pass by the setting having no effect, which is
    // how the bug it guards survived in the first place.
    assert!(
        the_setting_mattered > 0,
        "require_citation_context changed nothing anywhere, so this guard proves nothing"
    );
}
