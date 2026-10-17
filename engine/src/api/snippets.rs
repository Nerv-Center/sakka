use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde::Serialize;

use crate::serve::AppState;
use sakka_content::config::SiteConfig;

use super::ApiError;

#[derive(Serialize, schemars::JsonSchema)]
pub struct SnippetDef {
    pub label: String,
    pub icon: String,
    pub template: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<usize>,
    pub builtin: bool,
}

/// Built-in snippets that are always available regardless of config.
fn builtin_snippets() -> Vec<SnippetDef> {
    vec![
        SnippetDef {
            label: "Table".into(),
            icon: "table".into(),
            template: "#sort-table(\n  headers: ([Col 1], [Col 2]),\n  (\n    ([Data], [Data]),\n  ),\n)\n".into(),
            cursor: Some(23),
            builtin: true,
        },
        SnippetDef {
            label: "Accordion".into(),
            icon: "list".into(),
            template: "#accordion(\"Title\")[Content]\n".into(),
            cursor: Some(12),
            builtin: true,
        },
        SnippetDef {
            label: "Spoiler".into(),
            icon: "view-off".into(),
            template: "#spoiler[Content]\n".into(),
            cursor: Some(9),
            builtin: true,
        },
        SnippetDef {
            label: "Carousel".into(),
            icon: "carousel-horizontal".into(),
            template: "#carousel(media(\"image1.jpg\"), media(\"image2.jpg\"), media(\"image3.jpg\"))\n".into(),
            cursor: Some(16),
            builtin: true,
        },
        SnippetDef {
            label: "Compare".into(),
            icon: "compare".into(),
            template: "#compare(\"before.jpg\", \"after.jpg\")\n".into(),
            cursor: Some(10),
            builtin: true,
        },
        SnippetDef {
            label: "Media+Text".into(),
            icon: "split-screen".into(),
            template: "#grid(\n  columns: (auto, 1fr),\n  gutter: 12pt,\n  media(\"image.jpg\", width: 100%),\n  [\n    *Title*\\\n    _Description_\n\n    Content\n  ],\n)\n".into(),
            cursor: Some(66),
            builtin: true,
        },
    ]
}

/// GET /api/snippets — returns built-in + user-defined snippets.
pub async fn list_snippets(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SnippetDef>>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)
        .map_err(|e| ApiError::internal(format!("Failed to load config: {}", e)))?;

    let mut snippets = builtin_snippets();

    for s in &config.snippets {
        snippets.push(SnippetDef {
            label: s.label.clone(),
            icon: s.icon.clone().unwrap_or_else(|| "code".into()),
            template: s.template.clone(),
            cursor: s.cursor,
            builtin: false,
        });
    }

    Ok(Json(snippets))
}
