use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_content::compiler::typst_compiler::parse_exports;

use super::responses::DeletedName;
use super::{ApiError, validate_slug};

#[derive(Serialize, schemars::JsonSchema)]
pub struct LibModule {
    pub name: String,
    pub filename: String,
    pub exports: Vec<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct LibModuleContent {
    pub name: String,
    pub filename: String,
    pub content: String,
    pub exports: Vec<String>,
}

#[derive(Deserialize)]
pub struct UpdateLibPayload {
    pub content: String,
}

/// GET /api/lib — list library modules for a space writer.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<LibModule>>, ApiError> {
    crate::api::require_any_space_writer(&state.pool, &auth_user).await?;
    let lib_dir = state.project_dir.join("lib");
    let modules = tokio::task::spawn_blocking(move || read_modules(&lib_dir)).await??;
    Ok(Json(modules))
}

/// The library modules in `lib_dir`, sorted by name; none without the directory.
fn read_modules(lib_dir: &std::path::Path) -> anyhow::Result<Vec<LibModule>> {
    if !lib_dir.is_dir() {
        return Ok(vec![]);
    }

    let mut modules = Vec::new();
    let entries = std::fs::read_dir(lib_dir)
        .map_err(|e| anyhow::anyhow!("Failed to read lib directory: {}", e))?;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("typ") {
            continue;
        }
        let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let name = filename
            .strip_suffix(".typ")
            .unwrap_or(filename)
            .to_string();
        let content = std::fs::read_to_string(&path).unwrap_or_default();
        let exports = parse_exports(&content);

        modules.push(LibModule {
            name,
            filename: filename.to_string(),
            exports,
        });
    }

    modules.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(modules)
}

/// GET /api/lib/:name — get a single module's source and exports.
pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<LibModuleContent>, ApiError> {
    validate_slug(&name)?;

    let path = state.project_dir.join("lib").join(format!("{}.typ", name));
    let content =
        tokio::task::spawn_blocking(move || path.exists().then(|| std::fs::read_to_string(&path)))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("Module '{}' not found", name)))?
            .map_err(|e| ApiError::from(anyhow::anyhow!("Failed to read module: {}", e)))?;
    let exports = parse_exports(&content);

    Ok(Json(LibModuleContent {
        name: name.clone(),
        filename: format!("{}.typ", name),
        content,
        exports,
    }))
}

/// PUT /api/lib/:name — create or update a library module. Requires admin role.
pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Json(payload): Json<UpdateLibPayload>,
) -> Result<Json<LibModuleContent>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&name)?;

        let writer = crate::api::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;

        let lib_dir = state.project_dir.join("lib");
        let path = lib_dir.join(format!("{}.typ", name));
        let content = payload.content.clone();
        tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            std::fs::create_dir_all(&lib_dir)
                .map_err(|e| anyhow::anyhow!("Failed to create lib directory: {}", e))?;
            std::fs::write(&path, content)
                .map_err(|e| anyhow::anyhow!("Failed to write module: {}", e))
        })
        .await??;
        writer.commit().await?;

        state
            .commit_queue
            .commit(format!("Update lib module: {}", name))
            .await;

        // Fire-and-forget audit event
        let pool = state.pool.clone();
        let uid = auth_user.id;
        let name_audit = name.clone();
        tokio::spawn(async move {
            let _ = sakka_db::audit::log(
                &pool,
                Some(uid),
                sakka_db::audit::actions::LIB_UPDATE,
                Some("lib"),
                Some(&name_audit),
                None,
                None,
            )
            .await;
        });

        let exports = parse_exports(&payload.content);

        Ok(Json(LibModuleContent {
            name: name.clone(),
            filename: format!("{}.typ", name),
            content: payload.content,
            exports,
        }))
    })
    .await
}

/// DELETE /api/lib/:name — delete a library module. Requires admin role.
pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<DeletedName>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&name)?;

        let writer = crate::api::settings_scoped::begin_current_admin_write(
            &state, &auth_user, &headers, true,
        )
        .await?;

        let path = state.project_dir.join("lib").join(format!("{}.typ", name));
        tokio::task::spawn_blocking(move || path.exists().then(|| std::fs::remove_file(&path)))
            .await?
            .ok_or_else(|| ApiError::not_found(format!("Module '{}' not found", name)))?
            .map_err(|e| ApiError::from(anyhow::anyhow!("Failed to delete module: {}", e)))?;
        writer.commit().await?;

        state
            .commit_queue
            .commit(format!("Delete lib module: {}", name))
            .await;

        // Fire-and-forget audit event
        let pool = state.pool.clone();
        let uid = auth_user.id;
        let name_audit = name.clone();
        tokio::spawn(async move {
            let _ = sakka_db::audit::log(
                &pool,
                Some(uid),
                sakka_db::audit::actions::LIB_DELETE,
                Some("lib"),
                Some(&name_audit),
                None,
                None,
            )
            .await;
        });

        Ok(Json(DeletedName { deleted: name }))
    })
    .await
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod inflight_tests;
