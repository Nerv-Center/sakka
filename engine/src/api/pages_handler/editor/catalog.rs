//! Catalog metadata for authored section pages. Reuses Portal field schemas.

use crate::api::{
    ApiError,
    home_sections::{FieldDef, SectionTypeDef},
};
use crate::serve::AppState;
use axum::{Json, extract::State};
use sakka_content::{config::SiteConfig, page_document::ManagedSnippet};
use serde::Serialize;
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
    pub snippets: Vec<ManagedSnippet>,
    pub allow_custom_js: bool,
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

pub(super) fn section_types() -> Vec<SectionTypeDef> {
    use serde_json::json;
    let title = || field("title", "Heading", "text", json!(""));
    vec![
        SectionTypeDef {
            name: "hero",
            label: "Hero",
            fields: vec![
                title(),
                field("subtitle", "Description", "textarea", json!("")),
                field("hero_image", "Image", "image", json!("")),
                field("cta_text", "Button label", "text", json!("")),
                field("cta_url", "Button URL", "text", json!("")),
                choice("hero_style", "Layout", "split", vec!["split", "stack"]),
            ],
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
                field("layout", "Layout", "preset", json!("cards")),
                field("count", "Number of posts", "number", json!(6)),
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
                field("count", "Number of spaces", "number", json!(6)),
                field("card_style", "Card style", "card_style", json!("standard")),
            ],
        },
    ]
}

pub async fn catalog(
    State(state): State<Arc<AppState>>,
) -> Result<Json<PageEditorCatalog>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)?;
    let mut themes = Vec::new();
    for entry in std::fs::read_dir(state.project_dir.join("themes"))?.flatten() {
        let slug = entry.file_name().to_string_lossy().to_string();
        if entry.file_type()?.is_dir() && sakka_content::page_document::valid_identifier(&slug) {
            themes.push(CatalogChoice {
                name: slug.clone(),
                slug,
            });
        }
    }
    themes.sort_by(|a, b| a.slug.cmp(&b.slug));
    let spaces = sakka_db::spaces::list(&state.pool)
        .await?
        .into_iter()
        .map(|s| CatalogChoice {
            slug: s.slug,
            name: s.name,
        })
        .collect();
    let snippets = load_snippets(&state.pool).await?;
    Ok(Json(PageEditorCatalog {
        types: section_types(),
        themes,
        spaces,
        snippets,
        allow_custom_js: config.security.allow_custom_js,
    }))
}

pub(super) async fn load_snippets(pool: &sakka_db::Pool) -> Result<Vec<ManagedSnippet>, ApiError> {
    let json = sakka_db::settings::build::custom_snippets_migrated(pool).await?;
    serde_json::from_str(&json)
        .map_err(|e| ApiError::internal(format!("Invalid stored snippets: {e}")))
}
