//! Rebuilding a document with the citations the writer chose.

use std::path::PathBuf;

use serde::Deserialize;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use recite::apply;
use recite::apply::{Edit, NoRewrite};
use recite::source::{markdown, plain, SourceFormat};

use crate::offsets;

/// Rebuild a document with the citations the writer chose.
///
/// `edits` is JSON: `[{ "block": n, "start": n, "end": n, "text": "…" }]`, with the
/// offsets in **UTF-16 code units over the block's text**, the same coordinates every
/// other span in this wire format uses. They are converted back to byte offsets here,
/// because the page counts in UTF-16 and Rust counts in bytes, and a section symbol is
/// enough to make the two disagree.
///
/// The answer is the whole file, so the page can hand it straight to a download. Only
/// the formats that kept their source can be rebuilt: a `.docx` records no mapping from
/// a character in a paragraph to a position in its XML, and a PDF's blocks are inferred
/// from where the ink is rather than read, so both refuse rather than produce something
/// that looks like the writer's document and is not.
///
/// # Errors
///
/// When the file is a `.docx`; when `edits` is not JSON of the shape above; when an edit
/// names a block the document does not have, or offsets that do not fall on its
/// characters; or when two edits cover the same text.
#[wasm_bindgen]
pub fn rewrite(bytes: &[u8], filename: &str, edits: &str) -> Result<String, JsError> {
    #[derive(Deserialize)]
    struct EditIn {
        block: usize,
        start: usize,
        end: usize,
        text: String,
    }

    let incoming: Vec<EditIn> = serde_json::from_str(edits).map_err(crate::js)?;

    // No compiled configuration and no linting: this reads the document and splices, and
    // neither the tables nor the rules have anything to say about that. The bytes are
    // decoded leniently, so a stray invalid sequence becomes a replacement character
    // rather than a refusal.
    let path = PathBuf::from(filename);
    let text = String::from_utf8_lossy(bytes);
    let doc = match SourceFormat::from_path(&path) {
        SourceFormat::Docx => {
            return Err(crate::js(
                "a .docx keeps no map from a paragraph's text back to its XML, so it \
                 cannot be rebuilt this way",
            ))
        }
        SourceFormat::Markdown => markdown::parse(&text, Some(path)),
        SourceFormat::PlainText => plain::parse(&text, Some(path)),
    };

    let mut edits = Vec::with_capacity(incoming.len());
    for e in &incoming {
        let block = doc
            .blocks
            .get(e.block)
            .ok_or_else(|| crate::js(format!("no block {}", e.block)))?;
        let (start, end) = offsets::byte_range(&block.text, e.start, e.end)
            .ok_or_else(|| crate::js("an edit does not line up with the document"))?;
        edits.push(Edit {
            block: e.block,
            start,
            end,
            replacement: e.text.clone(),
            rule: String::new(),
        });
    }

    apply::rewrite(&doc, &edits).map_err(|why| {
        crate::js(match why {
            NoRewrite::NoSource => {
                "this document was not read from a file this way, so it cannot be rebuilt"
            }
            NoRewrite::NoOffsets => "an edit does not line up with the document it came from",
            NoRewrite::Overlap => "two edits cover the same text",
        })
    })
}
