//! JSON-only worker bridge; invalid UTF-16 is rejected before source conversion.

use crate::{
    EditorSource, ParseError, Projection,
    protocol::{self, Request},
};
use wasm_bindgen::prelude::*;

/// Parser state for one worker-owned document; no compiler or host access.
#[wasm_bindgen]
pub struct WasmEditorSource {
    inner: EditorSource,
}

#[wasm_bindgen]
impl WasmEditorSource {
    /// Open a strict JSON request so lone JavaScript surrogates cannot normalize.
    #[wasm_bindgen(constructor)]
    pub fn new(json: &str) -> Result<WasmEditorSource, String> {
        let (revision, body) = protocol::open_request(json).map_err(error)?;
        Ok(Self {
            inner: EditorSource::open(revision, body).map_err(error)?,
        })
    }

    /// Validate a replacement before the worker releases its derived parser cache.
    #[wasm_bindgen(js_name = validateOpen)]
    pub fn validate_open(json: &str) -> Result<(), String> {
        protocol::open_request(json).map(|_| ()).map_err(error)
    }

    /// Apply a guarded JSON edit batch atomically and return the new projection.
    pub fn apply(&mut self, json: &str) -> Result<String, String> {
        let Request::Edit {
            base_revision,
            revision,
            edits,
        } = protocol::parse(json).map_err(error)?
        else {
            return Err(error(ParseError::InvalidRequest));
        };
        encode(
            self.inner
                .apply(base_revision, revision, &edits)
                .map_err(error)?,
        )
    }

    /// Project the current source without modifying it or compiling Typst.
    pub fn project(&self) -> Result<String, String> {
        encode(self.inner.project())
    }
}

fn encode(projection: Projection) -> Result<String, String> {
    serde_json::to_string(&projection).map_err(|_| error(ParseError::InvalidRequest))
}

fn error(error: ParseError) -> String {
    serde_json::to_string(&error).unwrap_or_else(|_| "{\"code\":\"invalid_request\"}".into())
}
