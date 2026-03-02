use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use crate::serve::AppState;
use super::ApiError;

/// A curated bundle definition, embedded in the binary.
#[derive(Clone, Serialize)]
pub struct BundleDef {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub package: String,
    pub version: String,
    pub template: String,
}

/// Bundle definition with install status.
#[derive(Serialize)]
pub struct BundleInfo {
    #[serde(flatten)]
    pub def: BundleDef,
    pub installed: bool,
}

fn bundle_catalog() -> Vec<BundleDef> {
    vec![
        BundleDef {
            slug: "note-me".into(),
            name: "Note Me".into(),
            description: "GitHub-style admonitions: note, tip, warning, important, caution".into(),
            package: "note-me".into(),
            version: "0.6.0".into(),
            template: r#"// note-me.typ — installed from @preview/note-me:0.6.0
// GitHub-style admonitions for blog posts.
// Usage: #import "note-me.typ": note, tip, warning, important, caution

#import "@preview/note-me:0.6.0": *
"#.into(),
        },
        BundleDef {
            slug: "showybox".into(),
            name: "Showybox".into(),
            description: "Colorful, customizable boxes for highlighting content".into(),
            package: "showybox".into(),
            version: "2.0.4".into(),
            template: r#"// showybox.typ — installed from @preview/showybox:2.0.4
// Colorful boxes for tips, examples, and callouts.
// Usage: #import "showybox.typ": showybox

#import "@preview/showybox:2.0.4": *
"#.into(),
        },
        BundleDef {
            slug: "gentle-clues".into(),
            name: "Gentle Clues".into(),
            description: "Elegant admonition boxes: info, success, warning, error, and more".into(),
            package: "gentle-clues".into(),
            version: "1.2.0".into(),
            template: r#"// gentle-clues.typ — installed from @preview/gentle-clues:1.2.0
// Admonition boxes for blog posts.
// Usage: #import "gentle-clues.typ": info, success, warning, error

#import "@preview/gentle-clues:1.2.0": *
"#.into(),
        },
        BundleDef {
            slug: "codelst".into(),
            name: "Codelst".into(),
            description: "Enhanced code blocks with line numbers and highlighting".into(),
            package: "codelst".into(),
            version: "2.0.2".into(),
            template: r#"// codelst.typ — installed from @preview/codelst:2.0.2
// Enhanced code display with line numbers.
// Usage: #import "codelst.typ": sourcecode

#import "@preview/codelst:2.0.2": *
"#.into(),
        },
        BundleDef {
            slug: "badgery".into(),
            name: "Badgery".into(),
            description: "Styled inline badges and labels for status indicators".into(),
            package: "badgery".into(),
            version: "0.1.1".into(),
            template: r#"// badgery.typ — installed from @preview/badgery:0.1.1
// Styled badges for posts.
// Usage: #import "badgery.typ": badge

#import "@preview/badgery:0.1.1": *
"#.into(),
        },
        BundleDef {
            slug: "cetz".into(),
            name: "CeTZ".into(),
            description: "Powerful drawing library inspired by TikZ and Processing".into(),
            package: "cetz".into(),
            version: "0.3.4".into(),
            template: r#"// cetz.typ — installed from @preview/cetz:0.3.4
// Drawing and diagrams for posts.
// Usage: #import "cetz.typ": canvas, draw

#import "@preview/cetz:0.3.4": *
"#.into(),
        },
        BundleDef {
            slug: "zebraw".into(),
            name: "Zebraw".into(),
            description: "Code blocks with zebra-striped line numbers".into(),
            package: "zebraw".into(),
            version: "0.5.5".into(),
            template: r#"// zebraw.typ — installed from @preview/zebraw:0.5.5
// Zebra-striped code blocks.
// Usage: #import "zebraw.typ": zebraw

#import "@preview/zebraw:0.5.5": *
"#.into(),
        },
        BundleDef {
            slug: "datify".into(),
            name: "Datify".into(),
            description: "Locale-aware date formatting and day/month names".into(),
            package: "datify".into(),
            version: "0.1.3".into(),
            template: r#"// datify.typ — installed from @preview/datify:0.1.3
// Locale-aware date formatting.
// Usage: #import "datify.typ": day-name, month-name

#import "@preview/datify:0.1.3": *
"#.into(),
        },
    ]
}

/// GET /api/bundles — list curated bundles with install status.
pub async fn list_bundles(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<BundleInfo>>, ApiError> {
    let lib_dir = state.project_dir.join("lib");
    let catalog = bundle_catalog();

    let bundles = catalog
        .into_iter()
        .map(|def| {
            let installed = lib_dir.join(format!("{}.typ", def.slug)).exists();
            BundleInfo { def, installed }
        })
        .collect();

    Ok(Json(bundles))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_slugs_are_valid() {
        for def in bundle_catalog() {
            assert!(!def.slug.is_empty(), "Empty slug");
            assert!(!def.slug.contains('/'), "Slug contains /: {}", def.slug);
            assert!(!def.slug.contains('\\'), "Slug contains \\: {}", def.slug);
            assert!(!def.template.is_empty(), "Empty template for {}", def.slug);
            assert!(
                def.template.contains(&format!("@preview/{}:{}", def.package, def.version)),
                "Template for {} doesn't import the package", def.slug,
            );
        }
    }

    #[test]
    fn catalog_has_entries() {
        assert!(bundle_catalog().len() >= 5, "Catalog should have at least 5 bundles");
    }
}
