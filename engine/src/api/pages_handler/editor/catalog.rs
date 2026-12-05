//! Catalog metadata for authored section pages. Reuses Portal field schemas.

use crate::api::{
    ApiError,
    section_types::{FieldDef, SectionTypeDef},
};
use crate::serve::AppState;
use axum::{Json, extract::State};
use sakka_content::page_document::ManagedSnippet;
use sakka_content::render::manifest::ThemeManifest;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Serialize, schemars::JsonSchema)]
pub struct CatalogChoice {
    pub slug: String,
    pub name: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct PageEditorCatalog {
    pub types: Vec<SectionTypeDef>,
    pub themes: Vec<CatalogChoice>,
    pub spaces: Vec<CatalogChoice>,
    pub categories: Vec<CategoryChoice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bylines: Vec<BylineChoice>,
    pub snippets: Vec<ManagedSnippet>,
    pub allow_custom_js: bool,
    pub styles: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct CategoryChoice {
    pub space: String,
    pub slug: String,
    pub name: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct BylineChoice {
    pub space: String,
    pub name: String,
}

fn field(
    name: &'static str,
    label: &'static str,
    kind: &'static str,
    default: serde_json::Value,
) -> FieldDef {
    FieldDef {
        name,
        label,
        field_type: kind,
        default: Some(default),
        ..Default::default()
    }
}

fn choice(
    name: &'static str,
    label: &'static str,
    default: &'static str,
    options: Vec<&'static str>,
) -> FieldDef {
    FieldDef {
        options,
        ..field(name, label, "select", serde_json::json!(default))
    }
}

pub(crate) fn section_types() -> Vec<SectionTypeDef> {
    use serde_json::json;
    let title = || field("title", "Heading", "text", json!(""));
    let mut types = vec![
        SectionTypeDef {
            name: "hero",
            label: "Hero",
            fields: vec![
                title(),
                field("subtitle", "Description", "textarea", json!("")),
                field("hero_image", "Image", "image", json!("")),
                field("background_video", "Video", "video", json!("")),
                field("video_poster", "Poster", "image", json!("")),
                field("video_autoplay", "Autoplay", "boolean", json!(false)),
                field("video_loop", "Loop", "boolean", json!(false)),
                field("cta_text", "Button label", "text", json!("")),
                field("cta_url", "Button URL", "text", json!("")),
                choice("hero_style", "Layout", "split", vec!["split", "stack"]),
                field("layers", "Image layers", "layers", json!([])),
                field("buttons", "Buttons", "buttons", json!([])),
            ],
        },
        SectionTypeDef {
            name: "carousel",
            label: "Carousel",
            fields: vec![
                title(),
                field("slides", "Slides", "slides", json!([])),
                field("loop_slides", "Loop", "boolean", json!(true)),
                field("autoplay", "Autoplay", "boolean", json!(false)),
                field("interval", "Slide interval (ms)", "number", json!(5000)),
            ],
        },
        SectionTypeDef {
            name: "video",
            label: "Video",
            fields: vec![
                title(),
                field("url", "Video URL", "text", json!("")),
                field("poster", "Poster", "image", json!("")),
                choice(
                    "presentation",
                    "Player",
                    "inline",
                    vec!["inline", "overlay"],
                ),
            ],
        },
        SectionTypeDef {
            name: "tabs",
            label: "Tabs",
            fields: vec![title(), field("tabs", "Tabs", "tabs", json!([]))],
        },
        SectionTypeDef {
            name: "group",
            label: "Group",
            fields: vec![field("sections", "Sections", "sections", json!([]))],
        },
        SectionTypeDef {
            name: "gallery",
            label: "Gallery",
            fields: vec![title(), field("images", "Images", "images", json!([]))],
        },
        SectionTypeDef {
            name: "text",
            label: "Text",
            fields: vec![
                title(),
                field("body", "Content (HTML)", "textarea", json!("")),
            ],
        },
        SectionTypeDef {
            name: "buttons",
            label: "Buttons",
            fields: vec![
                title(),
                field("body", "Description", "textarea", json!("")),
                field("items", "Buttons", "buttons", json!([])),
            ],
        },
        SectionTypeDef {
            name: "posts",
            label: "Posts",
            fields: vec![
                title(),
                choice("source", "Source", "recent", vec!["recent", "featured"]),
                field("allocation", "Allocation", "hidden", json!("independent")),
                field(
                    "presentation",
                    "Layout",
                    "presentation",
                    json!({"kind":"cards","layout":"cards"}),
                ),
                field("count", "Posts per page", "number", json!(6)),
                field("pagination", "Pagination", "boolean", json!(false)),
                field("space", "Filter by space", "text", json!("")),
                field("slugs", "Post slugs", "slugs", json!([])),
            ],
        },
        SectionTypeDef {
            name: "spaces",
            label: "Spaces",
            fields: vec![
                title(),
                field("layout", "Layout", "preset", json!("cards")),
                FieldDef {
                    optional: true,
                    ..field("count", "Number of spaces", "number", json!(6))
                },
                field("card_style", "Card style", "card_style", json!("standard")),
            ],
        },
    ];
    for mut definition in crate::api::spaces::section_type_defs() {
        if definition.name == "hero" {
            definition.name = "featured_posts";
            definition.label = "Featured posts";
            for field in &mut definition.fields {
                field.hint = None;
                if field.name == "source" {
                    field.options = vec!["recent", "picked", "spaces"];
                    field.label = "Source";
                }
                if field.name == "top_bar" {
                    field.label = "Navigation in header";
                }
            }
            types.push(definition);
        } else if definition.name == "masthead" {
            types.push(definition);
        }
    }
    for section in &mut types {
        section
            .fields
            .push(field("style", "Style", "select", json!("")));
        section.fields.push(choice(
            "reveal",
            "Entrance",
            "none",
            vec![
                "none",
                "fade-up",
                "fade-down",
                "fade-left",
                "fade-right",
                "fade-in",
                "zoom-in",
            ],
        ));
    }
    types
}

pub async fn catalog(
    State(state): State<Arc<AppState>>,
) -> Result<Json<PageEditorCatalog>, ApiError> {
    let config = crate::site_config::load(&state.project_dir).await?;
    let themes_dir = state.project_dir.join("themes");
    let (themes, styles) =
        tokio::task::spawn_blocking(move || theme_choices(&themes_dir)).await??;
    let spaces = sakka_db::spaces::list(&state.pool)
        .await?
        .into_iter()
        .map(|s| CatalogChoice {
            slug: s.slug,
            name: s.name,
        })
        .collect();
    let snippets = load_snippets(&state.pool).await?;
    let categories = sakka_db::categories::list_all(&state.pool)
        .await?
        .into_iter()
        .map(|c| CategoryChoice {
            space: c.space,
            slug: c.slug,
            name: c.name,
        })
        .collect();
    let preloaded = super::preview::context::preload(&state).await?;
    let project_dir = state.project_dir.clone();
    let graph_config = config.clone();
    let bylines = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<BylineChoice>> {
        let graph = sakka_content::content::graph::ContentGraph::load(
            &project_dir.join("content"),
            graph_config,
            false,
            Some(&preloaded),
        )?;
        Ok(sakka_content::render::pages::collection_bylines(&graph)
            .into_iter()
            .map(|(space, name)| BylineChoice { space, name })
            .collect())
    })
    .await??;
    Ok(Json(PageEditorCatalog {
        types: section_types(),
        themes,
        spaces,
        categories,
        bylines,
        snippets,
        allow_custom_js: config.security.allow_custom_js,
        styles,
    }))
}

/// Installed themes, sorted by slug, with each theme's section styles.
fn theme_choices(
    themes_dir: &std::path::Path,
) -> Result<
    (
        Vec<CatalogChoice>,
        BTreeMap<String, BTreeMap<String, Vec<String>>>,
    ),
    ApiError,
> {
    let mut themes = Vec::new();
    let mut styles = BTreeMap::new();
    for entry in std::fs::read_dir(themes_dir)?.flatten() {
        let slug = entry.file_name().to_string_lossy().to_string();
        if entry.file_type()?.is_dir() && sakka_content::page_document::valid_identifier(&slug) {
            styles.insert(slug.clone(), section_styles(themes_dir, &slug)?);
            themes.push(CatalogChoice {
                name: slug.clone(),
                slug,
            });
        }
    }
    themes.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok((themes, styles))
}

// Use the existing named structure variants. A theme may declare
// [structure.section-carousel], for example, with options consumed by its
// data-section-style selectors. Post arrangements are a different catalog.
pub(crate) fn section_styles(
    themes: &std::path::Path,
    theme: &str,
) -> Result<BTreeMap<String, Vec<String>>, ApiError> {
    let mut choices = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut current = Some(theme.to_owned());
    while let Some(theme) = current {
        if !sakka_content::page_document::valid_identifier(&theme) || !seen.insert(theme.clone()) {
            break;
        }
        let Some(manifest) = ThemeManifest::load(&themes.join(&theme))? else {
            break;
        };
        for (key, variant) in manifest.structure {
            if let Some(kind) = key.strip_prefix("section-") {
                choices.entry(kind.to_owned()).or_insert_with(|| {
                    variant
                        .options
                        .into_iter()
                        .filter(|key| sakka_content::page_document::valid_identifier(key))
                        .collect()
                });
            }
        }
        current = manifest.inherits;
    }
    Ok(choices)
}

pub(crate) async fn load_snippets(pool: &sakka_db::Pool) -> Result<Vec<ManagedSnippet>, ApiError> {
    let json = sakka_db::settings::build::custom_snippets_migrated(pool).await?;
    serde_json::from_str(&json)
        .map_err(|e| ApiError::internal(format!("Invalid stored snippets: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalog reads theme manifests without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn catalog_reads_theme_manifests_off_the_runtime_thread() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title = \"Test\"\nbase_url = \"https://example.com\"\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(tmp.path()).unwrap();
        std::fs::create_dir(tmp.path().join("themes/held")).unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
        // The catalog's own theme scan opens the manifest first; the preview
        // preload reads it again later.
        let catalog = crate::test_fifo::assert_reads_off_runtime(
            &tmp.path().join("themes/held/theme.toml"),
            b"[structure.section-carousel]\ncontrol='select'\noptions=['cards']\n",
            catalog(State(state)),
        )
        .await
        .unwrap();
        assert!(catalog.themes.iter().any(|theme| theme.slug == "held"));
    }

    #[test]
    fn section_variants_inherit_and_filter_invalid_style_keys() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["base", "child"] {
            std::fs::create_dir(tmp.path().join(name)).unwrap();
        }
        std::fs::write(tmp.path().join("base/theme.toml"), "[structure.section-carousel]\ncontrol='select'\noptions=['cards','banners']\n[structure.section-video]\ncontrol='select'\noptions=['wide','bad key']\n").unwrap();
        std::fs::write(tmp.path().join("child/theme.toml"), "inherits='base'\n[structure.section-carousel]\ncontrol='select'\noptions=['characters']\n").unwrap();
        let styles = section_styles(tmp.path(), "child").unwrap();
        assert_eq!(styles["carousel"], ["characters"]);
        assert_eq!(styles["video"], ["wide"]);
    }

    #[test]
    fn spaces_count_is_the_only_optional_field() {
        let types = section_types();
        let spaces = types
            .iter()
            .find(|section| section.name == "spaces")
            .expect("spaces section type");
        let spaces_count = spaces
            .fields
            .iter()
            .find(|field| field.name == "count")
            .expect("spaces count field");

        assert!(spaces_count.optional);

        let optional_fields = types
            .iter()
            .flat_map(|section| section.fields.iter().map(|field| (section.name, field)))
            .filter(|(_, field)| field.optional)
            .map(|(section, field)| (section, field.name))
            .collect::<Vec<_>>();
        assert_eq!(optional_fields, vec![("spaces", "count")]);

        let spaces_count_json = serde_json::to_value(spaces_count).unwrap();
        assert_eq!(spaces_count_json["optional"], serde_json::json!(true));

        let posts_count = types
            .iter()
            .find(|section| section.name == "posts")
            .and_then(|section| section.fields.iter().find(|field| field.name == "count"))
            .expect("posts count field");
        let posts_count_json = serde_json::to_value(posts_count).unwrap();
        assert!(
            !posts_count_json
                .as_object()
                .unwrap()
                .contains_key("optional")
        );
    }
}
