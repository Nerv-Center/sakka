//! The complete post source file, re-exported from sakka-source, and the step
//! that turns it into Typst compiler input.
pub use sakka_source::content::source_envelope::*;

use crate::compiler::virtual_inputs::DocumentCompileInput;
use crate::source_error::SourceError;

/// Assemble body and cached CSV from this same immutable revision.
/// An unresolved connection still supplies its historical cache, never refresh authority.
pub fn compile_inputs(envelope: &SourceEnvelope) -> Result<DocumentCompileInput, SourceError> {
    use crate::compiler::virtual_inputs::{VirtualDataFile, validate_virtual_data};
    let data: Vec<_> = envelope
        .table_sources()
        .iter()
        .map(|binding| VirtualDataFile {
            path: format!("/sakka-data/{}.csv", binding.id),
            bytes: binding.snapshot.csv_utf8.as_bytes().to_vec(),
        })
        .collect();
    validate_virtual_data(&data)?;
    Ok(DocumentCompileInput {
        body: envelope.body().to_owned(),
        modules: vec![],
        data,
        spoiler_labels_json: crate::compiler::typst_compiler::default_spoiler_labels_json(),
        media_base: "/media".into(),
    })
}

#[cfg(test)]
mod tests;
