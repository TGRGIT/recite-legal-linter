//! Throughput benchmarks.
//!
//! The three phases are measured separately, because they scale differently: reading is
//! dominated by the input format, scanning by the size of the reporter alternation, and
//! the rules by how many citations were found.

// `criterion_group!` defines the group as an undocumented `pub fn benches()`.
#![expect(
    missing_docs,
    reason = "criterion_group! generates an undocumented public function"
)]

use std::hint;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

use recite::source::docx::DocxOptions;
use recite::source::{docx, plain, SourceFormat};
use recite::{Config, Host, Linter};
use recite_testkit::DocxBuilder;

/// Text with no citations at all: measures the cost of the scan on ordinary prose.
fn prose(paragraphs: usize) -> String {
    let line = "The parties dispute whether the agreement required notice before the \
                termination took effect, and the record does not resolve the question.\n\n";
    line.repeat(paragraphs)
}

fn linter() -> Linter {
    Linter::new(Config::default(), Host::in_year(2026))
}

/// The synthetic document as a `.docx`, one italic paragraph per line.
///
/// Built by the testkit, so the archive carries the parts a real `.docx` has —
/// `[Content_Types].xml`, `_rels/.rels`, `word/styles.xml` — beside `word/document.xml`.
/// That is a few hundred bytes more than the bare archive this bench once wrote, so the
/// `docx` group's byte throughput is not comparable with criterion baselines recorded
/// before it; re-baseline rather than read a regression into the difference.
fn build_docx(paragraphs: usize) -> Vec<u8> {
    recite_testkit::synthetic_document(paragraphs)
        .lines()
        .filter(|line| !line.is_empty())
        .fold(DocxBuilder::new(), |b, line| {
            b.runs(vec![recite_testkit::italic(line)])
        })
        .build()
}

fn bench_startup(c: &mut Criterion) {
    let mut g = c.benchmark_group("startup");
    // Building the reporter alternation and compiling the regexes happens once per run.
    g.bench_function("linter_construction", |b| {
        b.iter(|| hint::black_box(Linter::new(Config::default(), Host::in_year(2026))))
    });
    g.finish();
}

fn bench_plain_text(c: &mut Criterion) {
    let linter = linter();
    let mut g = c.benchmark_group("plain_text");
    for paragraphs in [100usize, 1_000, 10_000] {
        let text = recite_testkit::synthetic_document(paragraphs);
        g.throughput(Throughput::Bytes(text.len() as u64));
        g.bench_with_input(BenchmarkId::from_parameter(paragraphs), &text, |b, text| {
            b.iter(|| {
                hint::black_box(
                    linter
                        .lint_str(text, None)
                        .expect("the benchmark input lints"),
                )
            })
        });
    }
    g.finish();
}

fn bench_prose(c: &mut Criterion) {
    let linter = linter();
    let mut g = c.benchmark_group("prose_without_citations");
    for paragraphs in [1_000usize, 10_000] {
        let text = prose(paragraphs);
        g.throughput(Throughput::Bytes(text.len() as u64));
        g.bench_with_input(BenchmarkId::from_parameter(paragraphs), &text, |b, text| {
            b.iter(|| {
                hint::black_box(
                    linter
                        .lint_str(text, None)
                        .expect("the benchmark input lints"),
                )
            })
        });
    }
    g.finish();
}

fn bench_phases(c: &mut Criterion) {
    let linter = linter();
    let text = recite_testkit::synthetic_document(2_000);
    let doc = plain::parse(&text, None);
    let mut g = c.benchmark_group("phases");
    g.throughput(Throughput::Bytes(text.len() as u64));
    g.bench_function("read", |b| {
        b.iter(|| hint::black_box(plain::parse(&text, None)))
    });
    g.bench_function("scan_and_rules", |b| {
        b.iter(|| hint::black_box(linter.lint_document(&doc)))
    });
    g.finish();
}

fn bench_docx(c: &mut Criterion) {
    let linter = linter();
    let mut g = c.benchmark_group("docx");
    for paragraphs in [100usize, 1_000, 5_000] {
        let bytes = build_docx(paragraphs);
        g.throughput(Throughput::Bytes(bytes.len() as u64));
        g.bench_with_input(
            BenchmarkId::from_parameter(paragraphs),
            &bytes,
            |b, bytes| {
                b.iter(|| {
                    hint::black_box(
                        linter
                            .lint_bytes(bytes, None, SourceFormat::Docx)
                            .expect("the benchmark input lints"),
                    )
                })
            },
        );
    }
    g.bench_function("read_only_1000", |b| {
        let bytes = build_docx(1_000);
        let opts = DocxOptions::default();
        b.iter(|| {
            hint::black_box(docx::parse(&bytes, None, &opts).expect("the benchmark input reads"))
        })
    });
    g.finish();
}

fn bench_markdown(c: &mut Criterion) {
    let linter = linter();
    let text: String = recite_testkit::synthetic_document(1_000)
        .lines()
        .map(|l| {
            if l.is_empty() {
                String::from("\n")
            } else {
                format!("*{l}*\n")
            }
        })
        .collect();
    let mut g = c.benchmark_group("markdown");
    g.throughput(Throughput::Bytes(text.len() as u64));
    g.bench_function("1000_paragraphs", |b| {
        b.iter(|| {
            hint::black_box(
                linter
                    .lint_bytes(text.as_bytes(), None, SourceFormat::Markdown)
                    .expect("the benchmark input lints"),
            )
        })
    });
    g.finish();
}

fn bench_pathological(c: &mut Criterion) {
    let linter = linter();
    let mut g = c.benchmark_group("pathological");
    let cases: Vec<(&str, String)> = vec![
        ("many_open_parens", "(".repeat(20_000)),
        ("many_commas", ",".repeat(20_000)),
        ("many_section_symbols", "\u{a7}".repeat(20_000)),
        (
            "one_huge_paragraph",
            recite_testkit::synthetic_document(2_000).replace("\n\n", " "),
        ),
        (
            "citation_dense",
            "Roe v. Wade, 410 U.S. 113, 164 (1973); ".repeat(2_000),
        ),
        ("many_quotes", "\"a b c\" ".repeat(5_000)),
    ];
    for (name, text) in &cases {
        g.throughput(Throughput::Bytes(text.len() as u64));
        g.bench_with_input(BenchmarkId::from_parameter(name), text, |b, text| {
            b.iter(|| {
                hint::black_box(
                    linter
                        .lint_str(text, None)
                        .expect("the benchmark input lints"),
                )
            })
        });
    }
    g.finish();
}

criterion_group!(
    benches,
    bench_startup,
    bench_plain_text,
    bench_prose,
    bench_phases,
    bench_docx,
    bench_markdown,
    bench_pathological
);
criterion_main!(benches);
