//! The post file a draft becomes, built in the browser by the code the server
//! stores drafts with, so a download and the stored file cannot differ.
//!
//! The draft's settings are patched into its front matter in place: comments,
//! key order, unknown keys and line endings stay as they are. Nothing here
//! compiles Typst, reads files or reaches the network.
#![warn(missing_docs)]

#[cfg(feature = "wasm")]
mod wasm;

use sakka_source::content::source_envelope::{DocumentDraft, SourceEnvelope};

/// The post file the server would store for `draft_json`, a document draft in
/// the API's JSON form: its front matter with the draft's settings patched in,
/// then the body. The error is the reason as text: JSON that is not a draft, or
/// a draft the server refuses.
pub fn document_file(draft_json: &str) -> Result<String, String> {
    let draft: DocumentDraft =
        serde_json::from_str(draft_json).map_err(|error| error.to_string())?;
    let envelope = SourceEnvelope::from_draft(&draft).map_err(|error| error.to_string())?;
    Ok(envelope.raw().to_owned())
}

#[cfg(test)]
mod tests;
