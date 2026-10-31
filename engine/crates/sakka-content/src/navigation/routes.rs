//! Canonical public output paths and collision detection before rendering.
use anyhow::{Result, bail, ensure};
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct PublicRouteRegistry {
    files: BTreeMap<String, String>,
}
impl PublicRouteRegistry {
    pub fn insert(&mut self, path: &str, source: &str) -> Result<()> {
        let file = output_file(path)?;
        if let Some(previous) = self.files.get(&file) {
            bail!("Public route {path} conflicts between {previous} and {source}");
        }
        // A file must not also be an ancestor directory, in either insertion order.
        let mut parent = file.as_str();
        while let Some((head, _)) = parent.rsplit_once('/') {
            ensure!(
                !self.files.contains_key(head),
                "Public route {path} conflicts with an output file"
            );
            parent = head;
        }
        let prefix = format!("{file}/");
        if let Some((next, _)) = self.files.range(prefix.clone()..).next() {
            ensure!(
                !next.starts_with(&prefix),
                "Public route {path} conflicts with an output directory"
            );
        }
        self.files.insert(file, source.into());
        Ok(())
    }
}

/// Generated paths are literal output names, never browser-normalized aliases.
pub fn output_file(path: &str) -> Result<String> {
    ensure!(
        path.starts_with('/') && !path.starts_with("//"),
        "Expected a local public path"
    );
    ensure!(
        !path.chars().any(|c| c.is_control()
            || matches!(
                c,
                '\\' | '%' | '?' | '#' | ':' | '*' | '"' | '<' | '>' | '|'
            )),
        "Invalid public path character"
    );
    let trimmed = path.trim_matches('/');
    for segment in trimmed.split('/').filter(|_| !trimmed.is_empty()) {
        ensure!(
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && !segment.ends_with(['.', ' ']),
            "Invalid public path segment"
        );
        let stem = segment.split('.').next().unwrap_or("").to_ascii_uppercase();
        ensure!(
            !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && matches!(stem.as_bytes()[3], b'1'..=b'9')),
            "Reserved public path name"
        );
    }
    let file = if path.ends_with('/') || !trimmed.rsplit('/').next().unwrap_or("").contains('.') {
        if trimmed.is_empty() {
            "index.html".into()
        } else {
            format!("{trimmed}/index.html")
        }
    } else {
        trimmed.into()
    };
    // Reject collisions on case-insensitive export hosts as well as Linux.
    Ok(portable_key(&file))
}

/// Fold a validated literal route name consistently across export hosts and storage.
/// This uses Rust Unicode lowercase, independent of database locale or ASCII LOWER.
pub fn portable_key(value: &str) -> String {
    value.to_lowercase()
}

#[cfg(test)]
mod tests;
