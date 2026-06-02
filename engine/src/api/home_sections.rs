use std::sync::Arc;

use axum::extract::State;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use super::{require_admin, ApiError};
use super::components::ThemeQuery;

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

async fn resolve_theme(pool: &sakka_db::Pool, query_theme: Option<&str>) -> String {
    if let Some(t) = query_theme {
        if !t.is_empty() {
            return t.to_string();
        }
    }
    sakka_db::theme_assignments::get_default(pool)
        .await
        .unwrap_or_else(|_| "vanilla-base".to_string())
}

/// `GET /api/home-sections?theme=<slug>` — read current home sections + available types.
pub async fn get_home_sections(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<HomeSectionsResponse>, ApiError> {
    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;

    let sections = sakka_db::theme_configs::get(&state.pool, &theme, "portal", "sections")
        .await?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_else(|| vec![serde_json::json!({"type": "spaces"})]);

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

/// `PUT /api/home-sections?theme=<slug>` — validate and save home sections, trigger rebuild.
pub async fn update_home_sections(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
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

    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;
    let sections_value = serde_json::to_value(&body.sections)
        .map_err(|e| ApiError::bad_request(format!("Invalid JSON: {}", e)))?;

    sakka_db::theme_configs::set(&state.pool, &theme, "portal", "sections", &sections_value).await?;

    state.build_queue.build_background();

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// `POST /api/home-sections/preview?theme=<slug>` — render homepage from sections JSON.
pub async fn preview_home(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(_query): axum::extract::Query<ThemeQuery>,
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

        let html = pages::render_home_with_template(&templates, &graph, &themes_dir, &sections_json, "test-home.html")?;

        // Write to output directory so the static file server serves it
        std::fs::write(output_dir.join("_home-preview.html"), &html)?;

        Ok::<_, anyhow::Error>(())
    })
    .await
    .map_err(|e| ApiError::internal(format!("Preview task failed: {}", e)))?
    .map_err(|e| ApiError::internal(format!("Preview render failed: {}", e)))?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ── Portal config API ──────────────────────────────────────────────────────

/// Full portal config for a theme (sections + header + nav + footer).
#[derive(Serialize)]
pub struct PortalConfig {
    pub sections: Vec<serde_json::Value>,
    pub nav_links: serde_json::Value,
    pub header: serde_json::Value,
    pub footer: serde_json::Value,
}

/// `GET /api/portal/config?theme=<slug>` — read full portal config for a theme.
pub async fn get_portal_config(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
) -> Result<Json<PortalConfig>, ApiError> {
    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;

    let sections = sakka_db::theme_configs::get(&state.pool, &theme, "portal", "sections")
        .await?
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_else(|| vec![serde_json::json!({"type": "spaces"})]);

    let nav_links = sakka_db::theme_configs::get(&state.pool, &theme, "portal", "nav_links")
        .await?
        .unwrap_or_else(|| serde_json::json!([]));

    let header = sakka_db::theme_configs::get(&state.pool, &theme, "portal", "header")
        .await?
        .unwrap_or_else(|| serde_json::json!({
            "logo_url": "",
            "logo_position": "left",
            "logo_size": "medium",
            "show_title": "true"
        }));

    let footer = sakka_db::theme_configs::get(&state.pool, &theme, "portal", "footer")
        .await?
        .unwrap_or_else(|| serde_json::json!({"text": ""}));

    Ok(Json(PortalConfig { sections, nav_links, header, footer }))
}

/// Partial update for portal config — only set provided keys.
#[derive(Deserialize)]
pub struct UpdatePortalConfig {
    pub sections: Option<Vec<serde_json::Value>>,
    pub nav_links: Option<serde_json::Value>,
    pub header: Option<serde_json::Value>,
    pub footer: Option<serde_json::Value>,
}

/// `PUT /api/portal/config?theme=<slug>` — update portal config for a theme.
pub async fn update_portal_config(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(query): axum::extract::Query<ThemeQuery>,
    Json(body): Json<UpdatePortalConfig>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&user)?;

    let theme = resolve_theme(&state.pool, query.theme.as_deref()).await;

    if let Some(sections) = body.sections {
        // Validate sections
        if sections.len() > 20 {
            return Err(ApiError::bad_request("Maximum 20 sections allowed"));
        }
        for (i, sec) in sections.iter().enumerate() {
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
        let val = serde_json::to_value(&sections)?;
        sakka_db::theme_configs::set(&state.pool, &theme, "portal", "sections", &val).await?;
    }

    if let Some(nav) = body.nav_links {
        sakka_db::theme_configs::set(&state.pool, &theme, "portal", "nav_links", &nav).await?;
    }

    if let Some(header) = body.header {
        sakka_db::theme_configs::set(&state.pool, &theme, "portal", "header", &header).await?;
    }

    if let Some(footer) = body.footer {
        sakka_db::theme_configs::set(&state.pool, &theme, "portal", "footer", &footer).await?;
    }

    state.build_queue.build_background();

    Ok(Json(serde_json::json!({ "ok": true })))
}
