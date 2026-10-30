//! Validates bounded virtual CSV inputs before the compiler creates resolvers.
//! These files carry captured bytes only, never filesystem or network authority.

use crate::source_error::SourceError;
use std::collections::HashSet;

/// Maximum aggregate UTF-8 CSV bytes per document.
pub const MAX_DATA_BYTES: usize = 1024 * 1024;
/// Maximum distinct captured CSV files per document.
pub const MAX_DATA_FILES: usize = 32;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_MODULES: usize = 256;
const MAX_METADATA_BYTES: usize = 64 * 1024;

/// A captured CSV file available only under its canonical virtual path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualDataFile {
    /// Absolute virtual path, independent of all host filesystem paths.
    pub path: String,
    /// UTF-8 CSV bytes captured with the document.
    pub bytes: Vec<u8>,
}

/// Complete owned document input for a single isolated compilation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentCompileInput {
    /// Raw Typst body.
    pub body: String,
    /// Named, virtual Typst helper modules.
    pub modules: Vec<(String, String)>,
    /// Captured, virtual CSV snapshots.
    pub data: Vec<VirtualDataFile>,
    /// Existing localized spoiler-label JSON.
    pub spoiler_labels_json: String,
    /// Existing public media URL prefix.
    pub media_base: String,
}

/// Whether a path is exactly `/sakka-data/<lowercase-hyphenated-UUID>.csv`.
/// This check does not allocate or normalize aliases and can run before frame decoding.
pub fn valid_virtual_data_path(path: &str) -> bool {
    let Some(binding) = path
        .strip_prefix("/sakka-data/")
        .and_then(|value| value.strip_suffix(".csv"))
        .filter(|value| value.len() == 36)
    else {
        return false;
    };
    let Ok(id) = uuid::Uuid::parse_str(binding) else {
        return false;
    };
    let mut canonical = [0u8; 36];
    id.hyphenated().encode_lower(&mut canonical) == binding
}

/// Validate virtual paths and byte budgets without creating a resolver.
pub fn validate_virtual_data(data: &[VirtualDataFile]) -> Result<(), SourceError> {
    if data.len() > MAX_DATA_FILES {
        return Err(SourceError::Limit);
    }
    let mut total = 0usize;
    // Account bytes before allocating name bookkeeping or constructing resolvers.
    for file in data {
        total = total
            .checked_add(file.bytes.len())
            .ok_or(SourceError::Limit)?;
        if total > MAX_DATA_BYTES {
            return Err(SourceError::Limit);
        }
    }
    let mut names = HashSet::with_capacity(data.len());
    for file in data {
        if !valid_virtual_data_path(&file.path) || !names.insert(file.path.as_str()) {
            return Err(SourceError::Invalid(
                "Invalid or duplicate virtual CSV path".into(),
            ));
        }
        std::str::from_utf8(&file.bytes)
            .map_err(|_| SourceError::Invalid("Virtual CSV is not UTF-8".into()))?;
    }
    Ok(())
}

pub(crate) fn validate_compile_parts(
    body: &str,
    modules: &[(String, String)],
    data: &[VirtualDataFile],
    labels: &str,
    media: &str,
) -> Result<(), SourceError> {
    if body.len() > MAX_BODY_BYTES
        || modules.len() > MAX_MODULES
        || labels.len().saturating_add(media.len()) > MAX_METADATA_BYTES
    {
        return Err(SourceError::Limit);
    }
    validate_virtual_data(data)?;
    let mut total = body.len();
    for length in modules
        .iter()
        .map(|(_, body)| body.len())
        .chain(data.iter().map(|file| file.bytes.len()))
    {
        total = total.checked_add(length).ok_or(SourceError::Limit)?;
        if total > MAX_INPUT_BYTES {
            return Err(SourceError::Limit);
        }
    }
    let mut names = HashSet::with_capacity(modules.len());
    for (name, _) in modules {
        if name.len() <= 4
            || name.len() > 255
            || !name.ends_with(".typ")
            || name.eq_ignore_ascii_case("sakka.typ")
            || name.starts_with('.')
            || name
                .chars()
                .any(|char| char.is_control() || matches!(char, '/' | '\\' | ':'))
            || !names.insert(name.to_lowercase())
        {
            return Err(SourceError::Invalid(
                "Invalid or duplicate compiler module name".into(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
