//! Gives the media files of page backgrounds and decorations the address of
//! the storage they are in. The site's scripts read both from a configuration
//! file, so the pass over the built pages does not see them.

use crate::media_read::{LibraryFiles, library_facts};
use anyhow::Result;
use sakka_content::render::library_media::{MediaAddresses, corrected_url, media_names_in_url};
use serde_json::{Map, Value};

/// Corrects the media addresses of every scope in `scopes`. Without a remote
/// storage none can be wrong.
pub(super) async fn correct_addresses(
    scopes: &mut Map<String, Value>,
    pool: &sakka_db::Pool,
    addresses: &MediaAddresses,
) -> Result<()> {
    if !addresses.has_remote() {
        return Ok(());
    }
    let mut names = Vec::new();
    for value in media_values(scopes) {
        names.extend(media_names_in_url(&page_address(value), addresses));
    }
    names.sort_unstable();
    names.dedup();
    let facts = library_facts(pool, LibraryFiles::Named(&names)).await?;
    for value in media_values(scopes) {
        if let Some(url) = corrected_url(&page_address(value), addresses, &facts) {
            *value = url;
        }
    }
    Ok(())
}

/// The media values of each scope: a background's backdrop image and video,
/// and the file of each decoration layer.
fn media_values(scopes: &mut Map<String, Value>) -> Vec<&mut String> {
    let mut values = Vec::new();
    for scope in scopes.values_mut() {
        match scope {
            Value::Object(background) => {
                if let Some(Value::Object(backdrop)) = background.get_mut("backdrop") {
                    for (key, value) in backdrop {
                        if let ("image" | "video", Value::String(value)) = (key.as_str(), value) {
                            values.push(value);
                        }
                    }
                }
            }
            Value::Array(layers) => {
                for layer in layers {
                    if let Some(Value::String(value)) = layer.get_mut("url") {
                        values.push(value);
                    }
                }
            }
            _ => {}
        }
    }
    values.retain(|value| !value.is_empty());
    values
}

/// The address the site's scripts request for `value`: a backdrop stores the
/// media name alone.
fn page_address(value: &str) -> String {
    if value.starts_with('/') || value.starts_with("http:") || value.starts_with("https:") {
        value.to_owned()
    } else {
        format!("/media/{value}")
    }
}

#[cfg(test)]
mod tests;
