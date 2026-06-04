//! CSS-extension addon serving: the per-scope `addons.css` sheet that injects
//! every placed addon's validated, scoped CSS into a page.
//!
//! Served dynamically and `no-cache` — its content changes whenever placements
//! change, behind a stable URL — which also keeps it clear of the
//! precompress-staleness trap that bites post-build-rewritten static files.

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::json;

use sakka_content::css_addon;
use sakka_content::css_slots::{self, scan_placement};
use sakka_content::render::manifest::ThemeManifest;
use sakka_content::sakka_css::{Finding, Severity};

use crate::api::auth::AuthUser;
use crate::api::{require_admin, ApiError};
use crate::serve::AppState;

#[derive(Deserialize)]
pub struct AddonsCssQuery {
    #[serde(default = "default_scope")]
    scope: String,
}

fn default_scope() -> String {
    "default".to_string()
}

/// `GET /api/addons.css?scope=…` — the per-scope addon stylesheet. **Public**
/// (it styles public pages) and **graceful**: a missing or rejected placement
/// is skipped rather than erroring, so a slightly-off link never breaks a page.
pub async fn addons_css(
    State(state): State<Arc<AppState>>,
    Query(q): Query<AddonsCssQuery>,
) -> impl IntoResponse {
    let css = resolve_addons_css(&state.pool, &state.project_dir, &q.scope)
        .await
        .unwrap_or_default();
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        css,
    )
}

/// Resolve the combined scoped CSS for every addon placed in `scope` — the
/// site-wide `default` placements plus this scope's own. Each placement's addon
/// is loaded from disk, scanned + scoped under its slot's container (mapped by
/// the scope's theme), its parameter values injected, and the results
/// concatenated. Missing or rejected placements are skipped (graceful).
pub(crate) async fn resolve_addons_css(
    pool: &sakka_db::Pool,
    project_dir: &Path,
    scope: &str,
) -> anyhow::Result<String> {
    let mut placements = sakka_db::addon_placements::list_for_scope(pool, "default").await?;
    if scope != "default" {
        placements.extend(sakka_db::addon_placements::list_for_scope(pool, scope).await?);
    }
    if placements.is_empty() {
        return Ok(String::new());
    }

    // The theme rendering this scope provides the slot → container mappings.
    let theme = sakka_db::theme_assignments::resolve(pool, scope).await?;
    let manifest = ThemeManifest::load(&project_dir.join("themes").join(&theme))
        .ok()
        .flatten();
    let addons_root = project_dir.join("addons");

    let mut out = String::new();
    for placement in placements {
        let Ok(addon) = css_addon::load_from_root(&addons_root, &placement.addon_id) else {
            continue; // missing / invalid addon package
        };
        let container = manifest
            .as_ref()
            .and_then(|m| m.slot_container(&placement.slot_id));
        if let Ok(result) =
            scan_placement(&addon, &placement.slot_id, container, &placement.params)
        {
            if let Some(css) = result.scoped_css {
                out.push_str(&css);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

// ── Management API (admin) — drives the /admin/addons editor ────────────────

#[derive(Serialize)]
pub struct SlotDto {
    id: &'static str,
    label: &'static str,
    container: &'static str,
    description: &'static str,
}

/// `GET /api/addon-slots` — the standard slot catalog. Admin (editor surface).
pub async fn list_slots(
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<SlotDto>>, ApiError> {
    require_admin(&auth_user)?;
    let slots = css_slots::CATALOG
        .iter()
        .map(|s| SlotDto {
            id: s.id,
            label: s.label,
            container: s.default_container,
            description: s.description,
        })
        .collect();
    Ok(Json(slots))
}

/// `GET /api/addons` — installed addon packages (id + manifest: slots, params,
/// meta). Admin. Drives the add-addon picker and the per-addon param controls.
pub async fn list_addon_types(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    let list: Vec<_> = css_addon::list_installed(&state.project_dir.join("addons"))
        .into_iter()
        .map(|a| json!({ "id": a.id, "manifest": a.manifest }))
        .collect();
    Ok(Json(json!(list)))
}

#[derive(Serialize)]
pub struct FindingDto {
    severity: &'static str,
    rule: &'static str,
    message: String,
}

#[derive(Serialize)]
pub struct ScanDto {
    rejected: bool,
    findings: Vec<FindingDto>,
}

#[derive(Serialize)]
pub struct PlacementDto {
    slot_id: String,
    addon_id: String,
    params: serde_json::Value,
    scan: ScanDto,
}

fn finding_dto(f: &Finding) -> FindingDto {
    FindingDto {
        severity: match f.severity {
            Severity::Reject => "reject",
            Severity::Warn => "warn",
        },
        rule: f.rule,
        message: f.message.clone(),
    }
}

/// `GET /api/addon-placements?scope=` — placements for a scope, each enriched
/// with its live scan result (rejected + findings) so the editor can show the
/// security/perf report. Admin.
pub async fn list_placements(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(q): Query<AddonsCssQuery>,
) -> Result<Json<Vec<PlacementDto>>, ApiError> {
    require_admin(&auth_user)?;
    let placements = sakka_db::addon_placements::list_for_scope(&state.pool, &q.scope)
        .await
        .map_err(|e| ApiError::internal(format!("list placements: {e}")))?;

    let theme = sakka_db::theme_assignments::resolve(&state.pool, &q.scope)
        .await
        .unwrap_or_default();
    let manifest = ThemeManifest::load(&state.project_dir.join("themes").join(&theme))
        .ok()
        .flatten();
    let addons_root = state.project_dir.join("addons");

    let mut out = Vec::new();
    for p in placements {
        let scan = match css_addon::load_from_root(&addons_root, &p.addon_id) {
            Ok(addon) => {
                let container = manifest.as_ref().and_then(|m| m.slot_container(&p.slot_id));
                match scan_placement(&addon, &p.slot_id, container, &p.params) {
                    Ok(r) => ScanDto {
                        rejected: r.rejected,
                        findings: r.findings.iter().map(finding_dto).collect(),
                    },
                    Err(e) => ScanDto {
                        rejected: true,
                        findings: vec![FindingDto { severity: "reject", rule: "scope-error", message: e }],
                    },
                }
            }
            Err(_) => ScanDto {
                rejected: true,
                findings: vec![FindingDto {
                    severity: "reject",
                    rule: "addon-missing",
                    message: format!("addon `{}` is not installed", p.addon_id),
                }],
            },
        };
        out.push(PlacementDto { slot_id: p.slot_id, addon_id: p.addon_id, params: p.params, scan });
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct PutPlacement {
    scope: String,
    slot_id: String,
    addon_id: String,
    #[serde(default)]
    params: serde_json::Value,
}

/// `PUT /api/addon-placements` — place / update an addon on a slot. Admin.
pub async fn put_placement(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(body): Json<PutPlacement>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    if css_slots::slot(&body.slot_id).is_none() {
        return Err(ApiError::bad_request(format!("unknown slot `{}`", body.slot_id)));
    }
    let params = if body.params.is_null() { json!({}) } else { body.params };
    sakka_db::addon_placements::place(&state.pool, &body.scope, &body.slot_id, &body.addon_id, &params)
        .await
        .map_err(|e| ApiError::internal(format!("place addon: {e}")))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct RemovePlacement {
    scope: String,
    slot_id: String,
    addon_id: String,
}

/// `DELETE /api/addon-placements?scope=&slot_id=&addon_id=` — remove a
/// placement. Admin.
pub async fn delete_placement(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Query(q): Query<RemovePlacement>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    let removed = sakka_db::addon_placements::remove(&state.pool, &q.scope, &q.slot_id, &q.addon_id)
        .await
        .map_err(|e| ApiError::internal(format!("remove placement: {e}")))?;
    Ok(Json(json!({ "removed": removed })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn seed_addon(root: &Path, id: &str, css: &str) {
        let dir = root.join("addons").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("style.css"), css).unwrap();
    }

    #[tokio::test]
    async fn resolves_placed_addon_scoped() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        seed_addon(tmp.path(), "scanlines", ".frame { opacity: 0.5; }");
        sakka_db::addon_placements::place(
            &pool, "default", "page-background", "scanlines", &serde_json::json!({}),
        )
        .await
        .unwrap();

        let css = resolve_addons_css(&pool, tmp.path(), "default").await.unwrap();
        assert!(css.contains(".sakka-page"), "scoped under the slot container: {css}");
        assert!(css.contains("opacity"), "addon declaration present: {css}");
    }

    #[tokio::test]
    async fn empty_when_no_placements() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        let css = resolve_addons_css(&pool, tmp.path(), "default").await.unwrap();
        assert!(css.is_empty());
    }

    #[tokio::test]
    async fn skips_missing_addon_package() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        // Placement references an addon that isn't on disk → skipped, not an error.
        sakka_db::addon_placements::place(&pool, "default", "card", "ghost", &serde_json::json!({}))
            .await
            .unwrap();
        let css = resolve_addons_css(&pool, tmp.path(), "default").await.unwrap();
        assert!(css.is_empty(), "missing addon skipped gracefully: {css}");
    }

    #[tokio::test]
    async fn includes_both_default_and_page_scope() {
        let pool = sakka_db::init_in_memory().await.unwrap();
        let tmp = TempDir::new().unwrap();
        seed_addon(tmp.path(), "a", ".a { color: red; }");
        seed_addon(tmp.path(), "b", ".b { color: blue; }");
        sakka_db::addon_placements::place(&pool, "default", "card", "a", &serde_json::json!({})).await.unwrap();
        sakka_db::addon_placements::place(&pool, "space.blog", "masthead", "b", &serde_json::json!({})).await.unwrap();

        let css = resolve_addons_css(&pool, tmp.path(), "space.blog").await.unwrap();
        assert!(css.contains(".a"), "default-scope addon included: {css}");
        assert!(css.contains(".b"), "page-scope addon included: {css}");
    }
}
