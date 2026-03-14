use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use sakka_content::config::SiteConfig;
use crate::serve::AppState;

use super::ApiError;

#[derive(Serialize)]
pub struct Snippet {
    pub label: String,
    pub icon: String,
    pub template: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<usize>,
    pub builtin: bool,
}

/// Built-in snippets that are always available regardless of config.
fn builtin_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            label: "Table".into(),
            icon: "table".into(),
            template: "#sort-table(\n  headers: ([Col 1], [Col 2]),\n  (\n    ([Data], [Data]),\n  ),\n)\n".into(),
            cursor: Some(23),
            builtin: true,
        },
        Snippet {
            label: "Accordion".into(),
            icon: "list".into(),
            template: "#accordion(\"Title\")[Content]\n".into(),
            cursor: Some(12),
            builtin: true,
        },
        Snippet {
            label: "Spoiler".into(),
            icon: "view-off".into(),
            template: "#spoiler[Content]\n".into(),
            cursor: Some(9),
            builtin: true,
        },
    ]
}

/// GET /api/snippets — returns built-in + user-defined snippets.
pub async fn list_snippets(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<Snippet>>, ApiError> {
    let config = SiteConfig::load(&state.project_dir)
        .map_err(|e| ApiError::internal(format!("Failed to load config: {}", e)))?;

    let mut snippets = builtin_snippets();

    for s in &config.snippets {
        snippets.push(Snippet {
            label: s.label.clone(),
            icon: s.icon.clone().unwrap_or_else(|| "code".into()),
            template: s.template.clone(),
            cursor: s.cursor,
            builtin: false,
        });
    }

    Ok(Json(snippets))
}
