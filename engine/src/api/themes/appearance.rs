//! Per-scope theme appearance (animated background + decoration layers).
//!
//! A theme ships its default `background`/`decoration` in `theme.toml`
//! (`ThemeManifest`). Per-scope overrides store a whole-object replacement in
//! `theme_configs(theme, scope, "background"|"decoration")`. Resolution:
//! this-scope → default-scope → manifest default (nearest non-empty wins).
//! This is a whole-object replace, not a merge — a scope override shadows the
//! entire upstream value.

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::{Extension, Json};
use serde_json::{json, Value};

use crate::api::auth::AuthUser;
use crate::api::{require_admin, validate_slug, ApiError};
use crate::serve::AppState;
use sakka_content::render::manifest::ThemeManifest;

use super::tokens::{validate_scope, ScopeQuery};

pub(crate) const BACKGROUND_KEY: &str = "background";
pub(crate) const DECORATION_KEY: &str = "decoration";

async fn load_scope_value(
    pool: &sakka_db::Pool,
    theme: &str,
    scope: &str,
    key: &str,
) -> anyhow::Result<Option<Value>> {
    Ok(sakka_db::theme_configs::get(pool, theme, scope, key).await?)
}

fn manifest_default(themes_dir: &Path, theme: &str, key: &str) -> Option<Value> {
    let m = ThemeManifest::load(&themes_dir.join(theme)).ok().flatten()?;
    match key {
        BACKGROUND_KEY => m.background,
        DECORATION_KEY => m.decoration,
        _ => None,
    }
}

/// Resolve effective appearance for `(theme, scope, key)`: nearest of
/// this-scope → default-scope → manifest default. Whole-object replace.
pub(crate) async fn resolve_appearance(
    pool: &sakka_db::Pool,
    themes_dir: &Path,
    theme: &str,
    scope: &str,
    key: &str,
) -> anyhow::Result<Value> {
    if scope != "default" {
        if let Some(v) = load_scope_value(pool, theme, scope, key).await? {
            return Ok(v);
        }
    }
    if let Some(v) = load_scope_value(pool, theme, "default", key).await? {
        return Ok(v);
    }
    Ok(manifest_default(themes_dir, theme, key).unwrap_or(Value::Null))
}

async fn get_appearance(
    state: &Arc<AppState>,
    name: &str,
    scope: &str,
    key: &str,
) -> Result<Json<Value>, ApiError> {
    validate_slug(name)?;
    validate_scope(scope)?;
    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let resolved = resolve_appearance(&state.pool, &themes_dir, name, scope, key)
        .await
        .map_err(|e| ApiError::bad_request(format!("resolve failed: {e:#}")))?;
    let own = load_scope_value(&state.pool, name, scope, key)
        .await
        .ok()
        .flatten();
    Ok(Json(json!({ "value": resolved, "override": own })))
}

async fn put_appearance(
    state: &Arc<AppState>,
    auth: &AuthUser,
    name: &str,
    scope: &str,
    key: &str,
    body: Value,
) -> Result<Json<Value>, ApiError> {
    require_admin(auth)?;
    validate_slug(name)?;
    validate_scope(scope)?;
    let themes_dir = state.project_dir.join("themes");
    if !themes_dir.join(name).exists() {
        return Err(ApiError::not_found(format!("Theme '{name}' not found")));
    }
    let cleared = body.is_null()
        || body.as_object().map(|o| o.is_empty()).unwrap_or(false)
        || body.as_array().map(|a| a.is_empty()).unwrap_or(false);
    if cleared {
        sakka_db::theme_configs::delete(&state.pool, name, scope, key).await?;
    } else {
        sakka_db::theme_configs::set(&state.pool, name, scope, key, &body).await?;
    }

    let pool = state.pool.clone();
    let uid = auth.id;
    let detail = format!("{name} {key} [{scope}]");
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool,
            Some(uid),
            sakka_db::audit::actions::THEME_UPDATE,
            Some("theme"),
            Some(&detail),
            None,
            None,
        )
        .await;
    });

    state.build_queue.build_background();
    Ok(Json(json!({ "saved": !cleared, "scope": scope })))
}

// ── Axum handlers ──────────────────────────────────────────────────────────

/// `GET /api/themes/{name}/background?scope=…` — resolved background value
/// plus this scope's own override (if any). **Public**.
pub async fn get_background(
    State(s): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<Value>, ApiError> {
    get_appearance(&s, &name, &q.scope, BACKGROUND_KEY).await
}

/// `PUT /api/themes/{name}/background?scope=…` — store or clear a per-scope
/// background override. An empty/null body clears the override. **Admin**.
pub async fn put_background(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<AuthUser>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
    Json(b): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    put_appearance(&s, &a, &name, &q.scope, BACKGROUND_KEY, b).await
}

/// `GET /api/themes/{name}/decoration?scope=…` — resolved decoration value
/// plus this scope's own override (if any). **Public**.
pub async fn get_decoration(
    State(s): State<Arc<AppState>>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
) -> Result<Json<Value>, ApiError> {
    get_appearance(&s, &name, &q.scope, DECORATION_KEY).await
}

/// `PUT /api/themes/{name}/decoration?scope=…` — store or clear a per-scope
/// decoration override. An empty/null body clears the override. **Admin**.
pub async fn put_decoration(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<AuthUser>,
    AxumPath(name): AxumPath<String>,
    Query(q): Query<ScopeQuery>,
    Json(b): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    put_appearance(&s, &a, &name, &q.scope, DECORATION_KEY, b).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_theme(themes: &std::path::Path) {
        let t = themes.join("cosmos");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(
            t.join("theme.toml"),
            "name = \"Cosmos\"\n\n[background]\neffect = \"starfield\"\nstars = 600\n",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn resolve_background_cascades_default_then_space() {
        let tmp = TempDir::new().unwrap();
        let themes = tmp.path().join("themes");
        write_theme(&themes);
        let pool = sakka_db::init_in_memory().await.unwrap();

        // No overrides yet → manifest default surfaces.
        let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
            .await
            .unwrap();
        assert_eq!(
            v.get("effect").and_then(|x| x.as_str()),
            Some("starfield"),
            "manifest default"
        );

        // A site-wide (default-scope) override is inherited by a space scope.
        sakka_db::theme_configs::set(
            &pool,
            "cosmos",
            "default",
            BACKGROUND_KEY,
            &json!({"effect": "lava"}),
        )
        .await
        .unwrap();
        let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
            .await
            .unwrap();
        assert_eq!(
            v.get("effect").and_then(|x| x.as_str()),
            Some("lava"),
            "default inherited by space"
        );

        // The space's own override wins — whole-object replace, not merge.
        sakka_db::theme_configs::set(
            &pool,
            "cosmos",
            "space.kernel",
            BACKGROUND_KEY,
            &json!({"effect": "prism"}),
        )
        .await
        .unwrap();
        let v = resolve_appearance(&pool, &themes, "cosmos", "space.kernel", BACKGROUND_KEY)
            .await
            .unwrap();
        assert_eq!(
            v.get("effect").and_then(|x| x.as_str()),
            Some("prism"),
            "space wins"
        );
        assert!(v.get("stars").is_none(), "whole-object replace, not merge");
    }
}
