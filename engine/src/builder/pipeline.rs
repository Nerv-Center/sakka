//! Owns staged build publication; rendering alone never changes the active generation.

use crate::builder::assets::precompress_static_assets;
#[cfg(all(test, feature = "serve"))]
use crate::builder::render::render_into;
use crate::builder::render::run_hooks;
#[cfg(all(test, feature = "serve"))]
use crate::builder::{BuildReport, PageData};
use crate::publication::BuildGeneration;
use anyhow::Result;
use sakka_content::config::SiteConfig;
use std::path::Path;

#[cfg(all(test, feature = "serve"))]
pub fn build(
    project_dir: &Path,
    output_dir: &Path,
    include_drafts: bool,
    overrides: &sakka_content::config::SiteOverrides,
    spoiler_labels_json: &str,
    home: &sakka_content::page_document::PageDocument,
    standalone_pages: &[PageData],
    canary_secret: Option<&str>,
    minify: bool,
    preloaded: Option<&sakka_content::content::graph::PreloadedConfig>,
    video_variants: &std::collections::HashMap<String, bool>,
) -> Result<BuildReport> {
    let generation = BuildGeneration::begin(output_dir)?;
    let report = render_into(
        project_dir,
        generation.path(),
        include_drafts,
        overrides,
        spoiler_labels_json,
        home,
        standalone_pages,
        canary_secret,
        minify,
        preloaded,
        video_variants,
        &crate::media_read::NoMediaRows,
        Default::default(),
    )?;
    finish(project_dir, generation, minify)?;
    Ok(report)
}

pub(super) fn finish(project: &Path, generation: BuildGeneration, compress: bool) -> Result<()> {
    prepare(project, &generation, compress)?;
    activate(generation.prepare_publication()?)?.cleanup();
    Ok(())
}

pub(super) fn prepare(project: &Path, generation: &BuildGeneration, compress: bool) -> Result<()> {
    let config = SiteConfig::load(project)?;
    run_hooks(
        &config.hooks.post_build,
        "post_build",
        project,
        generation.path(),
    )?;
    prepare_output(
        #[cfg(all(test, feature = "serve"))]
        None,
        generation.path(),
        &config.base_url,
        compress,
    )
}

pub(super) fn prepare_output(
    #[cfg(all(test, feature = "serve"))] project: Option<&Path>,
    output: &Path,
    base_url: &str,
    compress: bool,
) -> Result<()> {
    crate::builder::assets::version_page_controls(output, base_url)?;
    if compress {
        #[cfg(all(test, feature = "serve"))]
        if let Some(project) = project {
            tokio::runtime::Handle::current().block_on(
                crate::api::auth::credential_race_tests::pause(
                    "build-compress",
                    &project.to_string_lossy(),
                ),
            );
        }
        precompress_static_assets(output)?;
    }
    Ok(())
}

pub(super) fn activate(
    generation: crate::publication::PreparedGeneration,
) -> Result<crate::publication::PublishedGeneration> {
    let published = generation.activate()?;
    println!(
        "Output: {}",
        tool_path(published.path())
            .unwrap_or_else(|_| published.path().to_owned())
            .display()
    );
    Ok(published)
}

#[cfg(feature = "serve")]
pub(super) async fn begin(output: std::path::PathBuf) -> Result<BuildGeneration> {
    tokio::task::spawn_blocking(move || BuildGeneration::begin(&output)).await?
}

/// Native Windows tools may reject Rust's extended-length canonical path spelling.
/// Verify the ordinary spelling still identifies this directory before using it.
pub(super) fn tool_path(path: &Path) -> Result<std::path::PathBuf> {
    let candidate = ordinary_tool_path(path);
    anyhow::ensure!(
        std::fs::canonicalize(&candidate)? == std::fs::canonicalize(path)?,
        "Hook output path cannot be represented for native tools"
    );
    Ok(candidate)
}

fn ordinary_tool_path(path: &Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut components = path.components();
        if let Some(Component::Prefix(prefix)) = components.next() {
            let mut ordinary = match prefix.kind() {
                Prefix::VerbatimDisk(drive) => {
                    std::path::PathBuf::from(format!("{}:\\", drive as char))
                }
                Prefix::VerbatimUNC(server, share) => {
                    let mut root = std::ffi::OsString::from("\\\\");
                    root.push(server);
                    root.push("\\");
                    root.push(share);
                    std::path::PathBuf::from(root)
                }
                _ => return path.to_path_buf(),
            };
            if matches!(components.clone().next(), Some(Component::RootDir)) {
                components.next();
            }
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
        assert_eq!(
            ordinary_tool_path(Path::new(r"\\?\C:\site\stage")),
            Path::new(r"C:\site\stage")
        );
        assert_eq!(
            ordinary_tool_path(Path::new(r"\\?\UNC\server\share\site")),
            Path::new(r"\\server\share\site")
        );
    }
}
