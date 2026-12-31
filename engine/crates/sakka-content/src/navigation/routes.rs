//! Canonical public output paths and collision detection before rendering.
use anyhow::{Result, bail, ensure};
use std::collections::BTreeMap;

/// The files every site build writes at the top of the site.
const SITE_FILES: [&str; 6] = [
    "/index.html",
    "/404.html",
    "/feed.xml",
    "/sitemap.xml",
    "/search-index.json",
    "/og-image.png",
];

#[derive(Debug, Default)]
pub struct PublicRouteRegistry {
    files: BTreeMap<String, String>,
}
impl PublicRouteRegistry {
    /// The registry a site build starts with: its own files at the top of the
    /// site and the compressed copies it writes next to them.
    pub fn with_site_files() -> Result<Self> {
        let mut routes = Self::default();
        for file in SITE_FILES {
            for copy in ["", ".br", ".gz"] {
                routes.insert(&format!("{file}{copy}"), "site output")?;
            }
        }
        Ok(routes)
    }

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
        ensure!(
            !crate::identifier::is_device_name(segment),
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
