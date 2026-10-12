//! Owns staged build publication; rendering alone never changes the active generation.

use anyhow::Result;
use std::path::Path;
use crate::builder::{BuildReport, PageData};
use crate::builder::assets::precompress_static_assets;
use crate::builder::render::{render_into, run_hooks};
use crate::publication::BuildGeneration;
use sakka_content::config::SiteConfig;

pub fn build(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    overrides: &sakka_db::settings::SiteOverrides,
    spoiler_labels_json: &str,
    home_sections: &str,
    standalone_pages: &[PageData],
    canary_secret: Option<&str>,
    minify: bool,
    preloaded: Option<&sakka_content::content::graph::PreloadedConfig>,
    video_variants: &std::collections::HashMap<String, bool>,
) -> Result<BuildReport> {
    let generation = BuildGeneration::begin(output_dir)?;
    let report = render_into(project_dir, generation.path(), include_drafts, overrides,
        spoiler_labels_json, home_sections, standalone_pages, canary_secret, minify,
        preloaded, video_variants)?;
    finish(project_dir, generation, minify)?;
    Ok(report)
}

pub(super) fn finish(project: &Path, generation: BuildGeneration, compress: bool) -> Result<()> {
    let config = SiteConfig::load(project)?;
    run_hooks(&config.hooks.post_build, "post_build", project, generation.path())?;
    if compress {
        precompress_static_assets(generation.path())?;
    }
    let published = generation.publish()?;
    println!("Output: {}", tool_path(&published).unwrap_or(published).display());
    Ok(())
}

pub(super) async fn begin(output: std::path::PathBuf) -> Result<BuildGeneration> {
    tokio::task::spawn_blocking(move || BuildGeneration::begin(&output)).await?
}

/// Native Windows tools may reject Rust's extended-length canonical path spelling.
/// Verify the ordinary spelling still identifies this directory before using it.
pub(super) fn tool_path(path: &Path) -> Result<std::path::PathBuf> {
    let candidate = ordinary_tool_path(path);
    anyhow::ensure!(std::fs::canonicalize(&candidate)? == std::fs::canonicalize(path)?,
        "Hook output path cannot be represented for native tools");
    Ok(candidate)
}

fn ordinary_tool_path(path: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut components = path.components();
        if let Some(Component::Prefix(prefix)) = components.next() {
            let mut ordinary = match prefix.kind() {
                Prefix::VerbatimDisk(drive) => std::path::PathBuf::from(format!("{}:\\", drive as char)),
                Prefix::VerbatimUNC(server, share) => {
                    let mut root = std::ffi::OsString::from("\\\\");
                    root.push(server);
                    root.push("\\");
                    root.push(share);
                    std::path::PathBuf::from(root)
                }
                _ => return path.to_path_buf(),
            };
            if matches!(components.clone().next(), Some(Component::RootDir)) { components.next(); }
            ordinary.push(components.as_path());
            return ordinary;
        }
    }
    path.to_path_buf()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn native_hook_paths_preserve_disk_and_unc_roots() {
        assert_eq!(ordinary_tool_path(Path::new(r"\\?\C:\site\stage")), Path::new(r"C:\site\stage"));
        assert_eq!(ordinary_tool_path(Path::new(r"\\?\UNC\server\share\site")), Path::new(r"\\server\share\site"));
    }
}
