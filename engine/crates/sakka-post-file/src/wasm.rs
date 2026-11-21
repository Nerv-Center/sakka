//! The browser binding: one function, taking and returning text.

use wasm_bindgen::prelude::*;

/// The post file the server would store for a document draft given as JSON.
/// Throws the reason as a string when the draft is refused.
#[wasm_bindgen(js_name = documentFile)]
pub fn document_file(draft_json: &str) -> Result<String, String> {
    crate::document_file(draft_json)
}
