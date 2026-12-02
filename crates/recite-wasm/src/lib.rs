//! `recite` compiled for the browser.
//!
//! The whole linter — the `.docx` reader included — runs inside the page. This crate is
//! the boundary: bytes and a TOML configuration in, JSON out. Nothing here touches the
//! filesystem, the clock or the network, because on `wasm32-unknown-unknown` the first
//! two panic and the third is the thing this application exists to avoid.
//!
//! A PDF arrives the other way round, through [`lint_document`]: `recite-pdf` is half a
//! megabyte the page fetches only when it has to, so it reads the file into blocks of
//! text and this crate turns those into a `recite` document. Everything after that —
//! the scanner, the rules, the report — is the same code either way.
//!
//! The entry points are here. `wire` is the report's shape, `offsets` is the page's
//! coordinate and the only conversion into it, `project` puts a document into those
//! coordinates, `reading` reads what the PDF module wrote, `lookup` is
//! the CourtListener half without a socket, and `catalog` is the rule table.

use std::fmt::Display;

use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

mod build_info;
mod catalog;
mod compiled;
mod connect;
mod lint;
mod lookup;
pub mod offsets;
mod project;
mod reading;
mod rewrite;
mod wire;

pub use build_info::build_info;
pub use catalog::catalog;
pub use connect::connect;
pub use lint::{lint, lint_document, lint_document_from, lint_from};
pub use lookup::{lookup_cites, lookup_plan};
pub use rewrite::rewrite;

/// Runs on instantiation. Without it a panic surfaces in the console as
/// "unreachable executed" and nothing else.
#[wasm_bindgen(start)]
pub fn install_panic_hook() {
    console_error_panic_hook::set_once();
}

/// An error as the page receives it: its message, and nothing else survives the boundary.
fn js(e: impl Display) -> JsError {
    JsError::new(&e.to_string())
}
