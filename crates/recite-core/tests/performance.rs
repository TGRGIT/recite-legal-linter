//! Performance tests.
//!
//! These are regression guards, not benchmarks: `cargo bench` measures, this file asserts
//! that nothing has fallen off a cliff. Thresholds sit far below measured performance on
//! ordinary hardware so that a loaded CI machine does not produce a false failure — the
//! point is to catch an algorithmic regression, which shows up as orders of magnitude.
//!
//! The scaling tests matter most. `lint_time_is_linear_within_one_paragraph` is the
//! regression test for a real quadratic bug: every citation re-scanned its paragraph from
//! the start to find the clause boundary, which made a document written as one very long
//! paragraph roughly a thousand times slower than the same text split up.
//!
//! Timings are meaningless in a debug build, so every test here is ignored unless the
//! suite is run with `--release`.
//!
//! The ratio tests — the ones that assert eight times the input takes less than eight-ish
//! times the time — hold on any machine, because both halves slow down together. The
//! absolute ones do not: a shared CI runner is several times slower than a developer's
//! laptop, and a wall-clock threshold calibrated on the latter fails on the former for no
//! reason worth reading. `RECITE_TIMING_SLACK` multiplies every absolute budget (and
//! divides every throughput floor) so those guards can run anywhere and still catch the
//! order-of-magnitude regression they exist for. The repository's own CI sets it to 6.

#![expect(
    clippy::disallowed_methods,
    reason = "measures elapsed time; that is the test"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, hint};

use recite::data::Tables;
use recite::parse::Patterns;
use recite::source::SourceFormat;
use recite::{Config, Host, Linter};

mod common;

/// Run `f` `runs` times after a warm-up and return the fastest result. The minimum is the
/// least noisy statistic when the machine may be doing something else.
fn best_of<T>(runs: usize, mut f: impl FnMut() -> T) -> Duration {
    f();
    let mut best = Duration::MAX;
    for _ in 0..runs {
        let t = Instant::now();
        hint::black_box(f());
        best = best.min(t.elapsed());
    }
    best
}

fn mib_per_sec(bytes: usize, d: Duration) -> f64 {
    bytes as f64 / d.as_secs_f64() / (1024.0 * 1024.0)
}

/// How much slower than this developer's machine the one running the tests may be.
///
/// One on a quiet laptop, which is where the thresholds below were calibrated. Higher on a
/// shared runner. It scales the absolute budgets only; a ratio is already a ratio.
fn slack() -> f64 {
    env::var("RECITE_TIMING_SLACK")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| *v >= 1.0)
        .unwrap_or(1.0)
}

/// An absolute time budget, widened for a slow machine.
fn budget(ms: u64) -> Duration {
    Duration::from_secs_f64(ms as f64 * slack() / 1000.0)
}

/// A throughput floor, lowered for a slow machine.
fn floor(mib_per_sec: f64) -> f64 {
    mib_per_sec / slack()
}

fn prose(paragraphs: usize) -> String {
    "The parties dispute whether the agreement required notice before the termination \
     took effect, and the record does not resolve the question.\n\n"
        .repeat(paragraphs)
}

// ---------------------------------------------------------------------------
// Throughput floors
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn throughput_on_prose_without_citations() {
    let linter = common::linter();
    let text = prose(20_000);
    let d = best_of(3, || linter.lint_str(&text, None).unwrap());
    let rate = mib_per_sec(text.len(), d);
    println!("prose: {:.1} MiB/s ({} bytes in {:?})", rate, text.len(), d);
    assert!(
        rate > floor(20.0),
        "prose throughput fell to {rate:.1} MiB/s; expected well above {:.1}",
        floor(20.0)
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn throughput_on_citation_dense_text() {
    let linter = common::linter();
    let text = recite_testkit::synthetic_document(10_000);
    let d = best_of(3, || linter.lint_str(&text, None).unwrap());
    let rate = mib_per_sec(text.len(), d);
    let report = linter.lint_str(&text, None).unwrap();
    println!(
        "citation-dense: {:.1} MiB/s ({} bytes, {} citations, {} findings in {:?})",
        rate,
        text.len(),
        report.stats.citations,
        report.diagnostics.len(),
        d
    );
    assert!(
        rate > floor(2.0),
        "citation-dense throughput fell to {rate:.1} MiB/s; expected well above {:.1}",
        floor(2.0)
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn throughput_on_docx() {
    use recite_testkit as testkit;
    use recite_testkit::DocxBuilder;
    let mut b = DocxBuilder::new();
    for line in recite_testkit::synthetic_document(4_000).lines() {
        if !line.is_empty() {
            b = b.runs(vec![testkit::italic(line)]);
        }
    }
    let bytes = b.build();
    let linter = common::linter();
    let d = best_of(3, || {
        linter.lint_bytes(&bytes, None, SourceFormat::Docx).unwrap()
    });
    let report = linter.lint_bytes(&bytes, None, SourceFormat::Docx).unwrap();
    println!(
        "docx: {} paragraphs, {} citations in {:?}",
        report.stats.blocks, report.stats.citations, d
    );
    assert!(budget(600) > d, "a 4,000-paragraph .docx took {d:?}");
}

// ---------------------------------------------------------------------------
// Scaling
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn lint_time_is_linear_in_document_length() {
    let linter = common::linter();
    let small = recite_testkit::synthetic_document(1_000);
    let large = recite_testkit::synthetic_document(8_000);
    let ds = best_of(5, || linter.lint_str(&small, None).unwrap());
    let dl = best_of(5, || linter.lint_str(&large, None).unwrap());
    let ratio = dl.as_secs_f64() / ds.as_secs_f64();
    println!("8x paragraphs -> {ratio:.2}x time ({ds:?} -> {dl:?})");
    assert!(
        ratio < 20.0,
        "8x the input took {ratio:.1}x the time; scaling is not linear"
    );
}

/// The quadratic-behaviour guard. Same content, same byte count, but every citation lives
/// in a single paragraph rather than one paragraph each.
#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn lint_time_is_linear_within_one_paragraph() {
    let linter = common::linter();
    let one = recite_testkit::synthetic_document(500).replace("\n\n", " ");
    let eight = recite_testkit::synthetic_document(4_000).replace("\n\n", " ");
    let d1 = best_of(5, || linter.lint_str(&one, None).unwrap());
    let d8 = best_of(5, || linter.lint_str(&eight, None).unwrap());
    let ratio = d8.as_secs_f64() / d1.as_secs_f64();
    println!("8x citations in one paragraph -> {ratio:.2}x time ({d1:?} -> {d8:?})");
    assert!(
        ratio < 25.0,
        "8x the citations in one paragraph took {ratio:.1}x the time; the per-citation \
         work is scanning the whole paragraph again"
    );
}

/// A column is counted from where its line begins, and a line is as long as its author
/// made it: text pasted out of a PDF or exported from a database is often a single line.
/// Counting each citation's column from the start of that line was quadratic, and too
/// small to see at the size the test above uses: at 32,000 citations on one line,
/// locating them took ten times as long as reading them.
#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn locating_citations_is_linear_in_the_length_of_a_line() {
    let linter = common::linter();
    let cite = "Roe v. Wade, 410 U.S. 113, 120 (1973). ";
    let small = cite.repeat(4_000);
    let large = cite.repeat(32_000);
    let ds = best_of(3, || linter.lint_str(&small, None).unwrap());
    let dl = best_of(3, || linter.lint_str(&large, None).unwrap());
    let ratio = dl.as_secs_f64() / ds.as_secs_f64();
    println!("8x citations on one line -> {ratio:.2}x time ({ds:?} -> {dl:?})");
    assert!(
        ratio < 16.0,
        "8x the citations on one line took {ratio:.1}x the time; each one's column is \
         being counted from the start of the line"
    );
}

/// Splitting a document into paragraphs must not change its cost by an order of
/// magnitude — the same text is the same work.
#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn paragraph_structure_does_not_dominate_cost() {
    let linter = common::linter();
    let split = recite_testkit::synthetic_document(2_000);
    let joined = split.replace("\n\n", " ");
    let a = best_of(5, || linter.lint_str(&split, None).unwrap());
    let b = best_of(5, || linter.lint_str(&joined, None).unwrap());
    let ratio = b.as_secs_f64() / a.as_secs_f64();
    println!("one paragraph vs many: {ratio:.2}x ({a:?} vs {b:?})");
    assert!(
        ratio < 8.0,
        "the same text as one paragraph took {ratio:.1}x as long as split into paragraphs"
    );
}

// ---------------------------------------------------------------------------
// Adversarial input must stay cheap
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn pathological_input_stays_cheap() {
    let linter = common::linter();
    let cases: Vec<(&str, String)> = vec![
        ("open parens", "(".repeat(200_000)),
        ("close parens", ")".repeat(200_000)),
        ("commas", ",".repeat(200_000)),
        ("periods", ".".repeat(200_000)),
        ("section symbols", "\u{a7}".repeat(200_000)),
        ("quotation marks", "\"".repeat(200_000)),
        ("digits", "1234567890".repeat(20_000)),
        ("volume-like", "410 U.S. ".repeat(20_000)),
        ("id repeated", "Id. ".repeat(50_000)),
        ("supra repeated", "X, supra, at 1. ".repeat(12_000)),
        (
            "supra with distinct unseen names",
            (0..6_000)
                .map(|i| format!("Name{i}zz, supra, at 1. "))
                .collect::<String>(),
        ),
        ("nested parens", "(".repeat(50_000) + &")".repeat(50_000)),
        ("asterisks", "*".repeat(200_000)),
        ("mixed noise", "(,.;\u{a7}\"*-".repeat(25_000)),
    ];
    for (name, text) in &cases {
        let d = best_of(1, || linter.lint_str(text, None).unwrap());
        println!("{name}: {} bytes in {d:?}", text.len());
        assert!(budget(800) > d, "{name} ({} bytes) took {d:?}", text.len());
    }
}

/// Markdown emphasis matching was quadratic in the number of delimiters: a paragraph of
/// unmatched asterisks, or of many small emphasised spans, dominated the whole run.
#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn markdown_emphasis_is_linear_in_delimiters() {
    let linter = common::linter();
    let unmatched_small = "a* ".repeat(20_000);
    let unmatched_large = "a* ".repeat(160_000);
    let matched = "*a* ".repeat(40_000);
    for (name, text) in [
        ("unmatched delimiters (small)", &unmatched_small),
        ("unmatched delimiters (large)", &unmatched_large),
        ("matched pairs", &matched),
    ] {
        let d = best_of(1, || {
            linter
                .lint_bytes(text.as_bytes(), None, SourceFormat::Markdown)
                .unwrap()
        });
        println!("markdown {name}: {} bytes in {d:?}", text.len());
        assert!(
            budget(100) > d,
            "markdown {name} ({} bytes) took {d:?}",
            text.len()
        );
    }

    let small = best_of(3, || {
        linter
            .lint_bytes(unmatched_small.as_bytes(), None, SourceFormat::Markdown)
            .unwrap()
    });
    let large = best_of(3, || {
        linter
            .lint_bytes(unmatched_large.as_bytes(), None, SourceFormat::Markdown)
            .unwrap()
    });
    let ratio = large.as_secs_f64() / small.as_secs_f64();
    println!("8x markdown delimiters -> {ratio:.2}x time");
    assert!(ratio < 25.0, "8x the delimiters took {ratio:.1}x the time");
}

/// Findings cost something too: every diagnostic maps its offset back to a line, and a
/// paragraph hard-wrapped into thousands of lines with a finding on each must stay linear
/// in the number of lines.
#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn emitting_findings_is_linear_in_wrapped_lines() {
    let linter = common::linter();
    let line = "Roe v. Wade, 410 U.S. 113, 98 (1973).\n";
    let small = line.repeat(5_000);
    let large = line.repeat(40_000);
    let ds = best_of(3, || linter.lint_str(&small, None).unwrap());
    let dl = best_of(3, || linter.lint_str(&large, None).unwrap());
    let report = linter.lint_str(&large, None).unwrap();
    assert!(
        report.diagnostics.len() >= 40_000,
        "every line carries a finding"
    );
    let ratio = dl.as_secs_f64() / ds.as_secs_f64();
    println!("8x wrapped lines with findings -> {ratio:.2}x time ({ds:?} -> {dl:?})");
    assert!(
        ratio < 20.0,
        "8x the lines took {ratio:.1}x the time; offset mapping is not linear"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn very_wide_documents_are_handled() {
    let linter = common::linter();
    // 200,000 short paragraphs.
    let text = "Roe v. Wade, 410 U.S. 113, 164 (1973).\n\n".repeat(200_000);
    let d = best_of(1, || linter.lint_str(&text, None).unwrap());
    println!("200k paragraphs: {} bytes in {d:?}", text.len());
    assert!(budget(8_000) > d, "200k paragraphs took {d:?}");
}

// ---------------------------------------------------------------------------
// Fixed costs
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn building_a_linter_is_free_after_the_first() {
    // `best_of` warms the closure before it measures, and both caches this reaches are
    // process-wide — so this deliberately measures the *warm* path, which is the one a
    // long run and a browser settings change actually take: `Config::build_engine`
    // reuses the compiled patterns, and this is what notices if it stops.
    let d = best_of(3, || Linter::new(Config::default(), Host::in_year(2026)));
    println!("linter construction (warm): {d:?}");
    assert!(
        budget(2) > d,
        "building a linter from the shipped tables took {d:?}; it should be reusing \
         Tables::builtin and Patterns::builtin"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn cold_construction_is_bounded() {
    // The other half, and the one the previous guard could not see: parsing 445 KB of
    // embedded tables and compiling an alternation over every reporter in them. A fresh
    // process pays this once, and a configuration carrying its own `[[reporters]]` pays
    // it on every construction, because the caches are keyed by system and such a
    // configuration is not using the shipped tables.
    //
    // Measured directly rather than through `Linter::new`, since by the time any test
    // runs the process-wide caches are warm and the real cost would be timed zero times.
    let system = Config::default().conventions().system;

    let tables = best_of(1, || Tables::with_extra(system, Vec::new(), Vec::new()));
    println!("tables, uncached: {tables:?}");
    assert!(
        budget(120) > tables,
        "parsing the embedded tables took {tables:?}"
    );

    let built = Arc::new(Tables::with_extra(system, Vec::new(), Vec::new()));
    let patterns = best_of(1, || Patterns::new(&built));
    println!("patterns, uncached: {patterns:?}");
    assert!(
        budget(150) > patterns,
        "compiling the patterns took {patterns:?}"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timings are only meaningful in release")]
fn a_small_file_lints_quickly() {
    // The interactive case: one brief-sized document, start to finish.
    let linter = common::linter();
    let text = recite_testkit::synthetic_document(400); // ~37 KB, a long brief
    let d = best_of(5, || linter.lint_str(&text, None).unwrap());
    println!("brief-sized document ({} bytes): {d:?}", text.len());
    assert!(budget(60) > d, "a {} byte document took {d:?}", text.len());
}
