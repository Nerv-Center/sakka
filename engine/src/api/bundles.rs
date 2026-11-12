use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use super::packages::compare_versions;
use super::{ApiError, validate_slug};
use crate::serve::AppState;

/// Bundle response sent to the frontend.
#[derive(Serialize, schemars::JsonSchema)]
pub struct BundleInfo {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub package: String,
    pub version: String,
    pub template: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    pub update_available: bool,
    pub frozen: bool,
}

/// Curated catalog entry — just the curation metadata.
/// Version and description are resolved live from the Typst Universe index.
struct CatalogEntry {
    slug: &'static str,
    name: &'static str,
    package: &'static str,
    usage_hint: &'static str,
    fallback_version: &'static str,
    fallback_description: &'static str,
}

fn bundle_catalog() -> Vec<CatalogEntry> {
    vec![
        CatalogEntry {
            slug: "note-me",
            name: "Note Me",
            package: "note-me",
            usage_hint: r#"#import "note-me.typ": note, tip, warning, important, caution"#,
            fallback_version: "0.6.0",
            fallback_description: "GitHub-style admonitions: note, tip, warning, important, caution",
        },
        CatalogEntry {
            slug: "showybox",
            name: "Showybox",
            package: "showybox",
            usage_hint: r#"#import "showybox.typ": showybox"#,
            fallback_version: "2.0.4",
            fallback_description: "Colorful, customizable boxes for highlighting content",
        },
        CatalogEntry {
            slug: "gentle-clues",
            name: "Gentle Clues",
            package: "gentle-clues",
            usage_hint: r#"#import "gentle-clues.typ": info, success, warning, error"#,
            fallback_version: "1.2.0",
            fallback_description: "Elegant admonition boxes: info, success, warning, error, and more",
        },
        CatalogEntry {
            slug: "codelst",
            name: "Codelst",
            package: "codelst",
            usage_hint: r#"#import "codelst.typ": sourcecode"#,
            fallback_version: "2.0.2",
            fallback_description: "Enhanced code blocks with line numbers and highlighting",
        },
        CatalogEntry {
            slug: "badgery",
            name: "Badgery",
            package: "badgery",
            usage_hint: r#"#import "badgery.typ": badge"#,
            fallback_version: "0.1.1",
            fallback_description: "Styled inline badges and labels for status indicators",
        },
        CatalogEntry {
            slug: "cetz",
            name: "CeTZ",
            package: "cetz",
            usage_hint: r#"#import "cetz.typ": canvas, draw"#,
            fallback_version: "0.3.4",
            fallback_description: "Powerful drawing library inspired by TikZ and Processing",
        },
        CatalogEntry {
            slug: "zebraw",
            name: "Zebraw",
            package: "zebraw",
            usage_hint: r#"#import "zebraw.typ": zebraw"#,
            fallback_version: "0.5.5",
            fallback_description: "Code blocks with zebra-striped line numbers",
        },
        CatalogEntry {
            slug: "datify",
            name: "Datify",
            package: "datify",
            usage_hint: r#"#import "datify.typ": day-name, month-name"#,
            fallback_version: "0.1.3",
            fallback_description: "Locale-aware date formatting and day/month names",
        },
    ]
}

/// Build the .typ template for a bundle given resolved version and description.
fn build_template(entry: &CatalogEntry, version: &str, description: &str) -> String {
    format!(
        "// {slug}.typ — installed from @preview/{pkg}:{ver}\n\
         // {desc}\n\
         // Usage: {usage}\n\
         \n\
         #import \"@preview/{pkg}:{ver}\": *\n",
        slug = entry.slug,
        pkg = entry.package,
        ver = version,
        desc = description,
        usage = entry.usage_hint,
    )
}

/// Parse the installed @preview version from a .typ file's content.
fn parse_installed_version(content: &str, package: &str) -> Option<String> {
    let prefix = format!("@preview/{}:", package);
    content.find(&prefix).and_then(|start| {
        let version_start = start + prefix.len();
        let rest = &content[version_start..];
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '.')
            .unwrap_or(rest.len());
        let version = &rest[..end];
        if version.is_empty() {
            None
        } else {
            Some(version.to_string())
        }
    })
}

/// Check whether a .typ file has the `// @frozen` marker.
fn is_frozen(content: &str) -> bool {
    content.lines().any(|line| line.trim() == "// @frozen")
}

/// GET /api/bundles — list curated bundles with live versions from the index.
pub async fn list_bundles(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<BundleInfo>>, ApiError> {
    let lib_dir = state.project_dir.join("lib");
    let catalog = bundle_catalog();

    // Resolve live versions from the Typst Universe package index
    let pkg_names: Vec<&str> = catalog.iter().map(|e| e.package).collect();
    let live: HashMap<String, (String, String)> = tokio::task::spawn_blocking({
        let cache = state.package_cache.clone();
        move || cache.lookup_packages(&pkg_names)
    })
    .await
    .unwrap_or_default();
    let installed = read_installed(lib_dir, &catalog).await?;

    let bundles = catalog
        .iter()
        .map(|entry| {
            let (version, description) = live.get(entry.package).cloned().unwrap_or_else(|| {
                (
                    entry.fallback_version.into(),
                    entry.fallback_description.into(),
                )
            });

            let template = build_template(entry, &version, &description);

            // The installed file determines version and freeze state
            let (installed, installed_version, frozen) =
                if let Some(content) = installed.get(entry.slug) {
                    let ver = parse_installed_version(content, entry.package);
                    let frozen = is_frozen(content);
                    (true, ver, frozen)
                } else {
                    (false, None, false)
                };

            let update_available = installed_version
                .as_deref()
                .is_some_and(|iv| compare_versions(&version, iv) == std::cmp::Ordering::Greater);

            BundleInfo {
                slug: entry.slug.into(),
                name: entry.name.into(),
                description,
                package: entry.package.into(),
                version,
                template,
                installed,
                installed_version,
                update_available,
                frozen,
            }
        })
        .collect();

    Ok(Json(bundles))
}

/// Installed bundle sources by slug; an unreadable file counts as not installed.
async fn read_installed(
    lib_dir: std::path::PathBuf,
    catalog: &[CatalogEntry],
) -> Result<HashMap<&'static str, String>, ApiError> {
    let slugs: Vec<&'static str> = catalog.iter().map(|entry| entry.slug).collect();
    Ok(tokio::task::spawn_blocking(move || {
        slugs
            .into_iter()
            .filter_map(|slug| {
                let source = std::fs::read_to_string(lib_dir.join(format!("{slug}.typ")));
                source.ok().map(|content| (slug, content))
            })
            .collect()
    })
    .await?)
}

#[derive(Deserialize)]
pub struct FreezeRequest {
    pub frozen: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct FrozenResponse {
    pub frozen: bool,
}

/// PUT /api/bundles/{slug}/freeze — toggle freeze on an installed bundle.
pub async fn freeze_bundle(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(body): Json<FreezeRequest>,
) -> Result<Json<FrozenResponse>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&slug)?;

        let mut writer =
            crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, false)
                .await?;

        let file_path = state.project_dir.join("lib").join(format!("{}.typ", slug));
        let content = tokio::task::spawn_blocking({
            let file_path = file_path.clone();
            move || {
                file_path
                    .exists()
                    .then(|| std::fs::read_to_string(&file_path))
            }
        })
        .await?
        .ok_or_else(|| ApiError::not_found("Bundle is not installed"))?
        .map_err(|e| ApiError::bad_request(format!("Failed to read file: {}", e)))?;

        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        let already_frozen = is_frozen(&content);

        let new_content = if body.frozen && !already_frozen {
            format!("// @frozen\n{}", content)
        } else if !body.frozen && already_frozen {
            content
                .lines()
                .filter(|line| line.trim() != "// @frozen")
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        } else {
            // Already in the desired state
            operation.finish(writer.commit().await).await?;
            return Ok(Json(FrozenResponse {
                frozen: body.frozen,
            }));
        };

        operation.write(&file_path, new_content.as_bytes()).await?;
        operation.finish(writer.commit().await).await?;

        Ok(Json(FrozenResponse {
            frozen: body.frozen,
        }))
    })
    .await
}

#[cfg(test)]
mod inflight_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Installed bundles are read without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn installed_bundles_are_read_off_the_runtime_thread() {
        let tmp = tempfile::TempDir::new().unwrap();
        let lib_dir = tmp.path().join("lib");
        std::fs::create_dir_all(&lib_dir).unwrap();
        let source = b"// @frozen\n#import \"@preview/note-me:0.5.0\": *\n";
        let installed = crate::test_fifo::assert_reads_off_runtime(
            &lib_dir.join("note-me.typ"),
            source,
            async move { read_installed(lib_dir, &bundle_catalog()).await },
        )
        .await
        .unwrap();
        assert_eq!(installed["note-me"].as_bytes(), source);
    }

    #[test]
    fn catalog_slugs_are_valid() {
        for entry in bundle_catalog() {
            assert!(!entry.slug.is_empty(), "Empty slug");
            assert!(!entry.slug.contains('/'), "Slug contains /: {}", entry.slug);
            assert!(
                !entry.slug.contains('\\'),
                "Slug contains \\: {}",
                entry.slug
            );
            assert!(
                !entry.package.is_empty(),
                "Empty package for {}",
                entry.slug
            );
            assert!(
                !entry.fallback_version.is_empty(),
                "Empty fallback version for {}",
                entry.slug,
            );
        }
    }

    #[test]
    fn catalog_has_entries() {
        assert!(
            bundle_catalog().len() >= 5,
            "Catalog should have at least 5 bundles",
        );
    }

    #[test]
    fn template_generation() {
        let entry = &bundle_catalog()[0];
        let template = build_template(entry, "1.0.0", "Test description");
        assert!(
            template.contains(&format!("@preview/{}:1.0.0", entry.package)),
            "Template should contain @preview import with resolved version",
        );
        assert!(template.contains("Test description"));
        assert!(template.contains(entry.usage_hint));
    }

    #[test]
    fn parse_version_from_content() {
        let content = r#"// datify.typ — installed from @preview/datify:0.1.3
// Locale-aware date formatting.
// Usage: #import "datify.typ": day-name, month-name

#import "@preview/datify:0.1.3": *
"#;
        assert_eq!(
            parse_installed_version(content, "datify"),
            Some("0.1.3".into()),
        );
        assert_eq!(parse_installed_version(content, "other-pkg"), None);
    }

    #[test]
    fn frozen_detection() {
        let frozen = "// @frozen\n// datify.typ\n#import \"@preview/datify:0.1.3\": *\n";
        let normal = "// datify.typ\n#import \"@preview/datify:0.1.3\": *\n";
        assert!(is_frozen(frozen));
        assert!(!is_frozen(normal));
    }

    #[test]
    fn update_detection() {
        // Installed 0.1.3, latest 0.2.0 → update available
        assert_eq!(
            compare_versions("0.2.0", "0.1.3"),
            std::cmp::Ordering::Greater,
        );
        // Installed 0.2.0, latest 0.2.0 → no update
        assert_eq!(
            compare_versions("0.2.0", "0.2.0"),
            std::cmp::Ordering::Equal,
        );
    }
}
