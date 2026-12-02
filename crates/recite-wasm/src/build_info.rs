//! What this build is made of.

use serde::Serialize;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use crate::js;

/// What this build is made of: the application's version, and the commit the linter
/// came from. `RECITE_SOURCE` is stamped in by build.rs from the workspace's own git
/// state, so it cannot drift from what was actually compiled.
///
/// # Errors
///
/// Only if two strings fail to serialise as JSON, which they do not.
#[wasm_bindgen]
pub fn build_info() -> Result<String, JsError> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct BuildInfo {
        app: &'static str,
        recite: &'static str,
    }
    serde_json::to_string(&BuildInfo {
        app: env!("CARGO_PKG_VERSION"),
        recite: env!("RECITE_SOURCE"),
    })
    .map_err(js)
}
