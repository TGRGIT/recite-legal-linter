//! The entry points that lint: a file the page read, or a document `recite-pdf` read.

use std::path::PathBuf;

use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use recite::catalog::Catalog;
use recite::source::{Document, SourceFormat};
use recite::{table_of_authorities, Linter, Provenance, Timings};
use recite_reading::Reading;

use crate::lookup::{self, Exchange};
use crate::project::{self, Projected};
use crate::wire::{self, Report, Stats};
use crate::{compiled, reading};

/// Lint `bytes`, named `filename` (the extension picks the reader), under `config_toml`.
///
/// `current_year` comes from the host: `SystemTime::now()` is not implemented on this
/// target, and a few rules need to know what "in the future" means.
///
/// # Errors
///
/// The page receives a `JsError` when `lookups_json` is neither empty nor a JSON array of
/// exchanges; when `config_toml` is not a configuration recite accepts, because it does
/// not parse or names a key, rule, severity or court recite does not know; when `bytes`
/// is larger than the configuration's `[general] max_file_size`; and when `filename`
/// names a `.docx` or `.docm` whose bytes are not a Word document recite can read, or
/// would expand past `[docx] max_uncompressed_bytes`. Markdown and plain text are decoded
/// leniently, and never refused for their contents.
#[wasm_bindgen]
pub fn lint(
    bytes: &[u8],
    filename: &str,
    config_toml: &str,
    current_year: i32,
    lookups_json: &str,
) -> Result<String, JsError> {
    lint_from(bytes, filename, config_toml, current_year, lookups_json, "")
}

/// [`lint`], for a document the page fetched from somewhere: `provenance_json` is a
/// `Provenance` — where, which revision, fetched when — that travels on the report and
/// into the exports. Empty means a local file, and the report carries none.
///
/// # Errors
///
/// As [`lint`], and also when `provenance_json` is something other than empty, `null` or
/// a JSON `Provenance`.
#[wasm_bindgen]
pub fn lint_from(
    bytes: &[u8],
    filename: &str,
    config_toml: &str,
    current_year: i32,
    lookups_json: &str,
    provenance_json: &str,
) -> Result<String, JsError> {
    let exchanges = lookup::exchanges_from(lookups_json)?;
    let provenance = provenance_from(provenance_json)?;
    compiled::with_compiled(config_toml, current_year, |linter| {
        let limit = linter.config().max_file_size;
        if bytes.len() as u64 > limit {
            return Err(crate::js(format!(
                "{filename} is {} bytes, over the {limit} byte limit",
                bytes.len()
            )));
        }
        let path = PathBuf::from(filename);
        let format = SourceFormat::from_path(&path);
        let doc = linter.read(bytes, Some(path), format).map_err(crate::js)?;
        report(
            &doc,
            wire::format_name(format),
            &[],
            linter,
            &exchanges,
            provenance,
        )
    })?
}

fn provenance_from(json_text: &str) -> Result<Option<Provenance>, JsError> {
    if json_text.trim().is_empty() || json_text.trim() == "null" {
        return Ok(None);
    }
    serde_json::from_str(json_text).map(Some).map_err(crate::js)
}

/// Lint a document `recite-pdf` has already read, as `reading` — its JSON, verbatim.
///
/// A PDF cannot go through [`lint`] because it does not go through a `recite` reader:
/// recite reads the formats whose paragraphs are written down, and a PDF's have to be
/// inferred from the page. That happens in a crate the page loads separately; what
/// arrives here is the result of it.
///
/// # Errors
///
/// The page receives a `JsError` when `lookups_json` is neither empty nor a JSON array of
/// exchanges; when `config_toml` is not a configuration recite accepts; when `reading` is
/// not a reading as `recite-pdf` writes one; and when the text it holds comes to more
/// bytes than the configuration's `[general] max_file_size`.
#[wasm_bindgen]
pub fn lint_document(
    reading: &str,
    filename: &str,
    config_toml: &str,
    current_year: i32,
    lookups_json: &str,
) -> Result<String, JsError> {
    lint_document_from(
        reading,
        filename,
        config_toml,
        current_year,
        lookups_json,
        "",
    )
}

/// [`lint_document`], with a provenance, as [`lint_from`] is to [`lint`].
///
/// # Errors
///
/// As [`lint_document`], and also when `provenance_json` is something other than empty,
/// `null` or a JSON `Provenance`.
#[wasm_bindgen]
pub fn lint_document_from(
    reading: &str,
    filename: &str,
    config_toml: &str,
    current_year: i32,
    lookups_json: &str,
    provenance_json: &str,
) -> Result<String, JsError> {
    let exchanges = lookup::exchanges_from(lookups_json)?;
    let provenance = provenance_from(provenance_json)?;
    compiled::with_compiled(config_toml, current_year, |linter| {
        let reading: Reading = serde_json::from_str(reading).map_err(crate::js)?;
        let (doc, pages) = reading::into_document(reading, PathBuf::from(filename));
        let limit = linter.config().max_file_size;
        if doc.total_bytes() as u64 > limit {
            return Err(crate::js(format!(
                "{filename} holds {} bytes of text, over the {limit} byte limit",
                doc.total_bytes()
            )));
        }
        report(&doc, "pdf", &pages, linter, &exchanges, provenance)
    })?
}

/// Scan, run the rules, and write the report. The half of `lint` that does not depend
/// on where the document came from — which is all of it after the reader.
fn report(
    doc: &Document,
    format: &'static str,
    pages: &[u32],
    linter: &Linter,
    exchanges: &[Exchange],
    provenance: Option<Provenance>,
) -> Result<String, JsError> {
    let config = linter.config();
    let tables = linter.tables();

    // The same phases the command line runs, in the same order, through the same entry
    // points. `Timings::default()`, because the page measures the whole call with
    // `performance.now()` and reports it as `elapsedMs`: there is no clock on this
    // target to measure the phases with, and the report does not pretend otherwise.
    let parsed = linter.scan(doc);
    let diagnostics = linter.check(doc, &parsed);
    let mut report = linter.assemble(doc, &parsed, diagnostics, Timings::default());
    report.provenance = provenance;

    // A lookup's findings are findings like any other: under the reader's severities,
    // in document order, and — this is the point of folding them in here rather than
    // showing them beside the report — in `corrections`, so that a citation whose only
    // problem is that CourtListener has never heard of it is one the walkthrough stops
    // at. The rules cannot know that; only the database can.
    let verdicts = lookup::merge_verdicts(exchanges);
    linter.apply_verdicts(&mut report, &verdicts);

    let catalog = Catalog::get();
    let Projected {
        findings,
        blocks,
        mut citations,
        corrections,
        wire_index,
    } = project::project(doc, &report.diagnostics, &parsed, pages, tables);
    let table_of_authorities =
        table_of_authorities::build(doc, &parsed, tables, config.forum(tables).as_ref());
    let authorities = project::authorities_out(table_of_authorities, &wire_index, &mut citations);

    let out = Report {
        lookups: lookup::verdicts_out(&verdicts, tables),
        path: report.path.clone(),
        format,
        schema: config.schema.as_str(),
        schema_name: catalog.schema_name(config.schema).to_string(),
        schema_edition: catalog.conventions(config.schema).edition.clone(),
        document_type: config.document_type.as_str(),
        stats: Stats {
            blocks: report.stats.blocks,
            bytes: report.stats.bytes,
            citations: report.stats.citations,
            errors: report.errors(),
            warnings: report.warnings_count(),
        },
        read_warnings: report.warnings.clone(),
        provenance: report.provenance.clone(),
        diagnostics: findings,
        blocks,
        citations,
        corrections,
        authorities,
    };
    serde_json::to_string(&out).map_err(crate::js)
}
