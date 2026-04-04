use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};

/// Available section types and their field schemas.
#[derive(Serialize)]
pub struct SectionTypeDef {
    name: &'static str,
    label: &'static str,
    fields: Vec<FieldDef>,
}

#[derive(Serialize)]
pub struct FieldDef {
    name: &'static str,
    label: &'static str,
    field_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<serde_json::Value>,
}

/// Layout fields shared by all section types.
fn layout_fields() -> Vec<FieldDef> {
    vec![
        FieldDef { name: "bg_color",      label: "Background Color",   field_type: "text",    default: None },
        FieldDef { name: "full_bleed",     label: "Full Bleed",         field_type: "boolean", default: Some(serde_json::json!(false)) },
        FieldDef { name: "sticky",         label: "Sticky Content",     field_type: "boolean", default: Some(serde_json::json!(false)) },
        FieldDef { name: "sticky_height",  label: "Scroll Height",      field_type: "text",    default: Some(serde_json::json!("200vh")) },
    ]
}

fn section_type_defs() -> Vec<SectionTypeDef> {
    vec![
        SectionTypeDef {
            name: "hero",
            label: "Hero Banner",
            fields: vec![
                FieldDef { name: "title",    label: "Title",       field_type: "text",  default: None },
                FieldDef { name: "subtitle", label: "Subtitle",    field_type: "text",  default: None },
                FieldDef { name: "cta_text", label: "Button Text", field_type: "text",  default: None },
                FieldDef { name: "cta_url",  label: "Button URL",  field_type: "text",  default: None },
                FieldDef { name: "bg_image", label: "Background Image", field_type: "image", default: None },
            ],
        },
        SectionTypeDef {
            name: "recent_posts",
            label: "Recent Posts",
            fields: vec![
                FieldDef { name: "layout", label: "Layout", field_type: "preset", default: Some(serde_json::json!("cards")) },
                FieldDef { name: "count", label: "Number of posts", field_type: "number", default: Some(serde_json::json!(6)) },
                FieldDef { name: "space", label: "Filter by space (slug)", field_type: "text", default: None },
            ],
        },
        SectionTypeDef {
            name: "featured_posts",
            label: "Featured Posts",
            fields: vec![
                FieldDef { name: "layout", label: "Layout", field_type: "preset", default: Some(serde_json::json!("cards")) },
                FieldDef { name: "title", label: "Section title", field_type: "text", default: None },
                FieldDef { name: "slugs", label: "Post slugs (space/category/post)", field_type: "slugs", default: Some(serde_json::json!([])) },
            ],
        },
        SectionTypeDef {
            name: "spaces",
            label: "Spaces",
            fields: vec![
                FieldDef { name: "layout", label: "Layout", field_type: "preset", default: Some(serde_json::json!("cards")) },
                FieldDef { name: "count", label: "Max spaces to show", field_type: "number", default: Some(serde_json::json!(6)) },
            ],
        },
        SectionTypeDef {
            name: "text",
            label: "Text Block",
            fields: vec![
                FieldDef { name: "title", label: "Heading", field_type: "text", default: None },
                FieldDef { name: "body",  label: "Content (HTML)", field_type: "textarea", default: None },
            ],
        },
    ]
}

const VALID_TYPES: &[&str] = &["hero", "recent_posts", "featured_posts", "spaces", "text"];

#[derive(Serialize)]
pub struct HomeSectionsResponse {
    sections: Vec<serde_json::Value>,
    types: Vec<SectionTypeDef>,
    /// Layout fields shared across all section types (bg_color, full_bleed, sticky, etc.)
    layout_fields: Vec<FieldDef>,
}

/// `GET /api/home-sections` — read current home sections + available types.
pub async fn get_home_sections(
    State(state): State<Arc<AppState>>,
) -> Result<Json<HomeSectionsResponse>, ApiError> {
    use sakka_db::settings as s;
    let raw = s::home_sections(&state.pool).await;
    let sections: Vec<serde_json::Value> = serde_json::from_str(&raw)
        .unwrap_or_else(|_| vec![serde_json::json!({"type": "spaces"})]);

    Ok(Json(HomeSectionsResponse {
        sections,
        types: section_type_defs(),
        layout_fields: layout_fields(),
    }))
}

#[derive(Deserialize)]
pub struct UpdateSections {
    sections: Vec<serde_json::Value>,
}

/// `PUT /api/home-sections` — validate and save home sections, trigger rebuild.
pub async fn update_home_sections(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<UpdateSections>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&user)?;

    // Validate: max 20 sections, each must have a valid type
    if body.sections.len() > 20 {
        return Err(ApiError::bad_request("Maximum 20 sections allowed"));
    }
    for (i, sec) in body.sections.iter().enumerate() {
        let sec_type = sec.get("type")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ApiError::bad_request(
                format!("Section {} is missing 'type' field", i)
            ))?;
        if !VALID_TYPES.contains(&sec_type) {
            return Err(ApiError::bad_request(
                format!("Unknown section type '{}' at index {}", sec_type, i)
            ));
        }
    }

    let json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;

    use sakka_db::settings as s;
    s::set(&state.pool, s::HOME_SECTIONS, &json).await?;

    state.build_queue.build_background();

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// `POST /api/home-sections/preview` — render homepage from sections JSON,
/// write to a temp file in the output directory so the iframe can load it
/// as a normal static page with all asset paths resolving correctly.
pub async fn preview_home(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<UpdateSections>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&user)?;

    let sections_json = serde_json::to_string(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;

    let project_dir = state.project_dir.clone();
    let output_dir = state.output_dir.clone();

    tokio::task::spawn_blocking(move || {
        use sakka_content::config::SiteConfig;
        use sakka_content::content::graph::ContentGraph;
        use sakka_content::render::pages;
        use sakka_content::render::templates::TemplateEngine;

        let config = SiteConfig::load(&project_dir)?;
        let content_dir = project_dir.join("content");
        let themes_dir = project_dir.join("themes");

        let graph = ContentGraph::load(&content_dir, config, false, None)?;
        let theme_names: Vec<&str> = graph.unique_themes().into_iter().collect();
        let templates = TemplateEngine::load(&themes_dir, &theme_names)?;

        let html = pages::render_home_with_template(&templates, &graph, &sections_json, "test-home.html")?;

        // Write to output directory so the static file server serves it
        std::fs::write(output_dir.join("_home-preview.html"), &html)?;

        Ok::<_, anyhow::Error>(())
    })
    .await
    .map_err(|e| ApiError::internal(format!("Preview task failed: {}", e)))?
    .map_err(|e| ApiError::internal(format!("Preview render failed: {}", e)))?;

    Ok(Json(serde_json::json!({ "ok": true })))
}
