//! CSS-extension addon serving: the per-scope `addons.css` sheet that injects
//! every placed addon's validated, scoped CSS into a page.
//!
//! Served dynamically and `no-cache` — its content changes whenever placements
//! change, behind a stable URL — which also keeps it clear of the
//! precompress-staleness trap that bites post-build-rewritten static files.

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, header};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::json;

use sakka_content::css_addon;
use sakka_content::css_slots::{self, scan_placement};
use sakka_content::render::manifest::ThemeManifest;
use sakka_content::sakka_css::{Finding, Severity};

use crate::api::responses::{OkResponse, RemovedResponse};
use crate::api::{ApiError, auth::AuthUser};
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
    let css = if crate::site_themes::public_scope_theme(&state.pool, &state.project_dir, &q.scope)
        .await
        .ok()
        .flatten()
        .is_some()
    {
        resolve_addons_css(&state.pool, &state.project_dir, &q.scope)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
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
    let theme = crate::site_themes::scope_theme(pool, project_dir, scope).await?;
    let project_dir = project_dir.to_path_buf();
    // The theme manifest and the addons are read off the runtime.
    Ok(crate::blocking::run(move || {
        let manifest = ThemeManifest::load(&project_dir.join("themes").join(&theme))
            .ok()
            .flatten();
        scoped_css_for(
            &project_dir.join("addons"),
            manifest.as_ref(),
            placements
                .into_iter()
                .map(|p| (p.slot_id, p.addon_id, p.params)),
        )
    })
    .await)
}

/// Concatenate the scoped CSS for a sequence of `(slot_id, addon_id, params)`
/// placements — each addon loaded from disk, scanned + scoped under its slot's
/// container (mapped by `manifest`), with its params injected. Missing or
/// rejected placements are skipped. Shared by the served sheet
/// ([`resolve_addons_css`]) and the live-preview endpoint ([`preview_addons`]).
fn scoped_css_for(
    addons_root: &Path,
    manifest: Option<&ThemeManifest>,
    placements: impl IntoIterator<Item = (String, String, serde_json::Value)>,
) -> String {
    let mut out = String::new();
    for (slot_id, addon_id, params) in placements {
        let Ok(addon) = css_addon::load_from_root(addons_root, &addon_id) else {
            continue; // missing / invalid addon package
        };
        let container = manifest.and_then(|m| m.slot_container(&slot_id));
        if let Ok(result) = scan_placement(&addon, &slot_id, container, &params)
            && let Some(css) = result.scoped_css
        {
            out.push_str(&css);
            out.push('\n');
        }
    }
    out
}

// ── Management API (admin) — drives the /admin/addons editor ────────────────

#[derive(Serialize, schemars::JsonSchema)]
pub struct AddonSlot {
    id: &'static str,
    label: &'static str,
    container: &'static str,
    description: &'static str,
}

/// `GET /api/addon-slots` — the standard slot catalog. Admin (editor surface).
pub async fn list_slots() -> Result<Json<Vec<AddonSlot>>, ApiError> {
    let slots = css_slots::CATALOG
        .iter()
        .map(|s| AddonSlot {
            id: s.id,
            label: s.label,
            container: s.default_container,
            description: s.description,
        })
        .collect();
    Ok(Json(slots))
}

/// An installed addon package, enriched with an isolated preview render — the
/// `GET /api/addons` catalog entry that feeds the add-addon picker gallery.
#[derive(Serialize, schemars::JsonSchema)]
pub struct AddonType {
    id: String,
    manifest: sakka_content::css_addon::AddonManifest,
    /// The effect's CSS scoped to a per-addon unique class, for an isolated
    /// picker-gallery preview tile. `None` when the addon declares no slot.
    preview_css: Option<String>,
    /// The unique class the preview CSS is scoped to (`sakka-fx-<id>`).
    preview_class: String,
    /// The slot the preview tile should represent (the addon's primary slot).
    preview_slot: Option<String>,
}

/// `GET /api/addons` — installed addon packages (id + manifest: slots, params,
/// meta). Admin. Drives the add-addon picker and the per-addon param controls.
pub async fn list_addon_types(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<AddonType>>, ApiError> {
    let addons_root = state.project_dir.join("addons");
    // The addons are listed and read off the runtime.
    let list = crate::blocking::run(move || css_addon::list_installed(&addons_root))
        .await
        .into_iter()
        .map(|a| {
            // A self-contained preview of the effect for the picker gallery: the
            // addon's CSS scanned under a per-addon unique class
            // (`.sakka-fx-<id>`) with its default params, so each tile is
            // isolated even when two addons share a slot — the same scoping that
            // sandboxes the served addon, just under a tile-unique selector.
            let preview_class = format!("sakka-fx-{}", a.id);
            let preview_scope = format!(".{preview_class}");
            let preview_css = a.manifest.slots.first().and_then(|slot| {
                scan_placement(&a, slot, Some(preview_scope.as_str()), &json!({}))
                    .ok()
                    .and_then(|r| r.scoped_css)
            });
            let preview_slot = a.manifest.slots.first().cloned();
            AddonType {
                id: a.id,
                manifest: a.manifest,
                preview_css,
                preview_class,
                preview_slot,
            }
        })
        .collect();
    Ok(Json(list))
}

/// Wire-facing mirror of `sakka_css::Severity` — kept as a local enum rather
/// than adding `serde`/`schemars` derives to `Severity` itself, since
/// `sakka-css`'s dependency-free `Cargo.toml` is deliberate.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FindingSeverity {
    Reject,
    Warn,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct FindingDto {
    severity: FindingSeverity,
    rule: &'static str,
    message: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct ScanDto {
    rejected: bool,
    findings: Vec<FindingDto>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct AddonPlacement {
    slot_id: String,
    addon_id: String,
    params: serde_json::Value,
    scan: ScanDto,
}

fn finding_dto(f: &Finding) -> FindingDto {
    FindingDto {
        severity: match f.severity {
            Severity::Reject => FindingSeverity::Reject,
            Severity::Warn => FindingSeverity::Warn,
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
    Query(q): Query<AddonsCssQuery>,
) -> Result<Json<Vec<AddonPlacement>>, ApiError> {
    let placements = sakka_db::addon_placements::list_for_scope(&state.pool, &q.scope)
        .await
        .map_err(|e| ApiError::internal(format!("list placements: {e}")))?;

    let theme = crate::site_themes::scope_theme(&state.pool, &state.project_dir, &q.scope)
        .await
        .unwrap_or_default();
    let project_dir = state.project_dir.clone();
    // The theme manifest and the addons are read and scanned off the runtime.
    let out = crate::blocking::run(move || scan_placements(&project_dir, &theme, placements));
    Ok(Json(out.await))
}

/// Each stored placement with its addon's live scan result.
fn scan_placements(
    project_dir: &Path,
    theme: &str,
    placements: Vec<sakka_db::addon_placements::AddonPlacement>,
) -> Vec<AddonPlacement> {
    let manifest = ThemeManifest::load(&project_dir.join("themes").join(theme))
        .ok()
        .flatten();
    let addons_root = project_dir.join("addons");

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
                        findings: vec![FindingDto {
                            severity: FindingSeverity::Reject,
                            rule: "scope-error",
                            message: e,
                        }],
                    },
                }
            }
            Err(_) => ScanDto {
                rejected: true,
                findings: vec![FindingDto {
                    severity: FindingSeverity::Reject,
                    rule: "addon-missing",
                    message: format!("addon `{}` is not installed", p.addon_id),
                }],
            },
        };
        out.push(AddonPlacement {
            slot_id: p.slot_id,
            addon_id: p.addon_id,
            params: p.params,
            scan,
        });
    }
    out
}

#[derive(Deserialize)]
pub struct PreviewRequest {
    scope: String,
    #[serde(default)]
    placements: Vec<PreviewPlacement>,
}

#[derive(Deserialize)]
pub struct PreviewPlacement {
    slot_id: String,
    addon_id: String,
    #[serde(default)]
    params: serde_json::Value,
}

/// The combined scoped CSS for a set of addon placements — shared by the
/// draft preview endpoint below.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CssResponse {
    pub css: String,
}

/// `POST /api/addon-preview` — resolve the combined scoped CSS for a set of
/// **draft** placements (not necessarily saved yet), so the editor can preview
/// unsaved edits live. Admin. Identical resolution to the served sheet, but the
/// placements come from the request body rather than the database.
pub async fn preview_addons(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<crate::api::auth::AuthUser>,
    headers: HeaderMap,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<CssResponse>, ApiError> {
    let (user, sources) = crate::api::mutation::read_for_request(&state, user, &headers).await?;
    crate::api::operator_access::require(&state.pool, &user).await?;
    let theme = crate::site_themes::scope_theme(&state.pool, &state.project_dir, &body.scope)
        .await
        .unwrap_or_default();

    // Mirror the serve path's inheritance: a non-default scope also renders the
    // site-wide `default` placements. Those are edited under the `default`
    // scope, so they are read-only here and come from the DB; the request body
    // carries this scope's own draft (with unsaved edits) on top.
    let mut items: Vec<(String, String, serde_json::Value)> = Vec::new();
    if body.scope != "default" {
        let inherited = sakka_db::addon_placements::list_for_scope(&state.pool, "default")
            .await
            .unwrap_or_default();
        items.extend(
            inherited
                .into_iter()
                .map(|p| (p.slot_id, p.addon_id, p.params)),
        );
    }
    items.extend(
        body.placements
            .into_iter()
            .map(|p| (p.slot_id, p.addon_id, p.params)),
    );

    let project_dir = state.project_dir.clone();
    // The theme manifest and the addons are read off the runtime.
    let css = crate::blocking::run(move || {
        let _sources = sources;
        let manifest = ThemeManifest::load(&project_dir.join("themes").join(&theme))
            .ok()
            .flatten();
        scoped_css_for(&project_dir.join("addons"), manifest.as_ref(), items)
    });
    Ok(Json(CssResponse { css: css.await }))
}

#[derive(Deserialize)]
pub struct PutPlacement {
    scope: String,
    slot_id: String,
    addon_id: String,
    #[serde(default)]
    params: serde_json::Value,
}

/// Pages load addons for site-wide (`default`), the homepage and
/// `space.<slug>`, the scopes the Addons page offers. A placement under any
/// other scope, or for a space that does not exist, would never show.
async fn check_placement_scope(pool: &sakka_db::Pool, scope: &str) -> Result<(), ApiError> {
    let space = scope.strip_prefix("space.");
    if !crate::api::themes::tokens::is_valid_scope(scope) || space == Some("") {
        return Err(ApiError::bad_request(
            "Add-on target must be the site default, the homepage or one space",
        ));
    }
    if let Some(slug) = space
        && !sakka_db::spaces::exists(pool, slug).await?
    {
        return Err(ApiError::bad_request(format!(
            "Space '{slug}' does not exist"
        )));
    }
    Ok(())
}

/// `PUT /api/addon-placements` — place / update an addon on a slot. Admin.
pub async fn put_placement(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Json(body): Json<PutPlacement>,
) -> Result<Json<OkResponse>, ApiError> {
    check_placement_scope(&state.pool, &body.scope).await?;
    if css_slots::slot(&body.slot_id).is_none() {
        return Err(ApiError::bad_request(format!(
            "unknown slot `{}`",
            body.slot_id
        )));
    }
    let params = if body.params.is_null() {
        json!({})
    } else {
        body.params
    };
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
            .await?;
    writer
        .place_addon(&body.scope, &body.slot_id, &body.addon_id, &params)
        .await
        .map_err(|e| ApiError::internal(format!("place addon: {e}")))?;
    writer.commit().await?;
    Ok(Json(OkResponse { ok: true }))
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
    Extension(actor): Extension<AuthUser>,
    headers: HeaderMap,
    Query(q): Query<RemovePlacement>,
) -> Result<Json<RemovedResponse>, ApiError> {
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("addon-delete", &actor.username).await;
    let mut writer =
        crate::api::settings_scoped::begin_current_admin_write(&state, &actor, &headers, true)
            .await?;
    let removed = writer
        .remove_addon(&q.scope, &q.slot_id, &q.addon_id)
        .await
        .map_err(|e| ApiError::internal(format!("remove placement: {e}")))?;
    writer.commit().await?;
    Ok(Json(RemovedResponse { removed }))
}

#[cfg(test)]
mod inflight_tests;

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

    /// The served sheet, the placement scan, the draft preview and the addon
    /// list wait for an addon's stylesheet without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn addon_reads_leave_the_runtime_thread_free() {
        use crate::test_fifo::assert_reads_off_runtime;
        const CSS: &str = ".frame { opacity: 0.5; }";
        let pool = sakka_db::test_support::pool().await;
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("sakka.toml"), "title = \"Test\"\n").unwrap();
        seed_addon(tmp.path(), "scanlines", CSS);
        let style = tmp.path().join("addons/scanlines/style.css");
        let slot = "page-background";
        sakka_db::addon_placements::place(&pool, "default", slot, "scanlines", &json!({}))
            .await
            .unwrap();
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);

        let request = {
            let (pool, project) = (pool.clone(), tmp.path().to_path_buf());
            async move { resolve_addons_css(&pool, &project, "default").await }
        };
        let css = assert_reads_off_runtime(&style, CSS.as_bytes(), request)
            .await
            .unwrap();
        assert!(css.contains("opacity"), "{css}");
        let scope = Query(AddonsCssQuery {
            scope: "default".into(),
        });
        let request = list_placements(State(state.clone()), scope);
        let placements = assert_reads_off_runtime(&style, CSS.as_bytes(), request)
            .await
            .unwrap();
        assert!(!placements.0[0].scan.rejected);
        let body = Json(PreviewRequest {
            scope: "default".into(),
            placements: vec![PreviewPlacement {
                slot_id: slot.into(),
                addon_id: "scanlines".into(),
                params: json!({}),
            }],
        });
        let (id, token) = crate::api::rbac_http_test::create_test_user(
            &pool,
            "addon-preview-operator",
            sakka_db::users::Role::Admin,
        )
        .await;
        sakka_db::operators::grant(&pool, id).await.unwrap();
        let user = crate::api::auth::AuthUser {
            id,
            username: "addon-preview-operator".into(),
            role: "admin".into(),
        };
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            format!("sakka_session={token}").parse().unwrap(),
        );
        let request = preview_addons(State(state.clone()), Extension(user), headers, body);
        let preview = assert_reads_off_runtime(&style, CSS.as_bytes(), request)
            .await
            .unwrap();
        assert!(preview.0.css.contains("opacity"), "{}", preview.0.css);
        let request = list_addon_types(State(state));
        let types = assert_reads_off_runtime(&style, CSS.as_bytes(), request)
            .await
            .unwrap();
        assert_eq!(types.0[0].id, "scanlines");
    }

    #[tokio::test]
    async fn resolves_placed_addon_scoped() {
        let pool = sakka_db::test_support::pool().await;
        let tmp = TempDir::new().unwrap();
        seed_addon(tmp.path(), "scanlines", ".frame { opacity: 0.5; }");
        sakka_db::addon_placements::place(
            &pool,
            "default",
            "page-background",
            "scanlines",
            &serde_json::json!({}),
        )
        .await
        .unwrap();

        let css = resolve_addons_css(&pool, tmp.path(), "default")
            .await
            .unwrap();
        assert!(
            css.contains(".sakka-page"),
            "scoped under the slot container: {css}"
        );
        assert!(css.contains("opacity"), "addon declaration present: {css}");
    }

    #[tokio::test]
    async fn empty_when_no_placements() {
        let pool = sakka_db::test_support::pool().await;
        let tmp = TempDir::new().unwrap();
        let css = resolve_addons_css(&pool, tmp.path(), "default")
            .await
            .unwrap();
        assert!(css.is_empty());
    }

    #[tokio::test]
    async fn skips_missing_addon_package() {
        let pool = sakka_db::test_support::pool().await;
        let tmp = TempDir::new().unwrap();
        // Placement references an addon that isn't on disk → skipped, not an error.
        sakka_db::addon_placements::place(
            &pool,
            "default",
            "card",
            "ghost",
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        let css = resolve_addons_css(&pool, tmp.path(), "default")
            .await
            .unwrap();
        assert!(css.is_empty(), "missing addon skipped gracefully: {css}");
    }

    #[tokio::test]
    async fn includes_both_default_and_page_scope() {
        let pool = sakka_db::test_support::pool().await;
        let tmp = TempDir::new().unwrap();
        seed_addon(tmp.path(), "a", ".a { color: red; }");
        seed_addon(tmp.path(), "b", ".b { color: blue; }");
        sakka_db::addon_placements::place(&pool, "default", "card", "a", &serde_json::json!({}))
            .await
            .unwrap();
        sakka_db::addon_placements::place(
            &pool,
            "space.blog",
            "masthead",
            "b",
            &serde_json::json!({}),
        )
        .await
        .unwrap();

        let css = resolve_addons_css(&pool, tmp.path(), "space.blog")
            .await
            .unwrap();
        assert!(css.contains(".a"), "default-scope addon included: {css}");
        assert!(css.contains(".b"), "page-scope addon included: {css}");
    }

    async fn state_with_space(tmp: &Path, space: &str) -> Arc<AppState> {
        let pool = sakka_db::test_support::pool().await;
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $2, 'public')",
        ))
        .bind(space)
        .bind(space)
        .execute(&pool)
        .await
        .unwrap();
        Arc::new(crate::serve::test_app_state(tmp, pool).await)
    }

    fn placement(scope: &str) -> Json<PutPlacement> {
        Json(
            serde_json::from_value(json!({
                "scope": scope,
                "slot_id": "card",
                "addon_id": "scanlines",
                "params": {},
            }))
            .unwrap(),
        )
    }

    /// The Addons page offers site-wide, the homepage and each space, and
    /// pages load addons for exactly those scopes. A placement stored under
    /// any other scope would never show.
    #[tokio::test]
    async fn placements_accept_only_scopes_pages_render() {
        let tmp = TempDir::new().unwrap();
        let state = state_with_space(tmp.path(), "blog").await;
        let headers = crate::api::settings_scoped::test_headers_for(&state, 1).await;
        sakka_db::operators::grant(&state.pool, 1).await.unwrap();

        const NOT_A_SCOPE: &str =
            "Add-on target must be the site default, the homepage or one space";
        let refused = [
            ("", NOT_A_SCOPE),
            ("page", NOT_A_SCOPE),
            ("Default", NOT_A_SCOPE),
            ("space.", NOT_A_SCOPE),
            ("space.nope", "Space 'nope' does not exist"),
        ];
        let mut accepted = Vec::new();
        for (scope, message) in refused {
            match put_placement(
                State(state.clone()),
                Extension(crate::api::settings::tests_support::admin_auth()),
                headers.clone(),
                placement(scope),
            )
            .await
            {
                Ok(_) => accepted.push(scope),
                Err(error) => {
                    assert_eq!(error.0, axum::http::StatusCode::BAD_REQUEST, "{scope:?}");
                    assert_eq!(error.1, message, "{scope:?}");
                }
            }
        }
        assert!(accepted.is_empty(), "accepted the scopes {accepted:?}");
        for (scope, _) in refused {
            let stored = sakka_db::addon_placements::list_for_scope(&state.pool, scope)
                .await
                .unwrap();
            assert!(stored.is_empty(), "stored a placement under {scope:?}");
        }

        for scope in ["default", "homepage", "space.blog"] {
            let Json(response) = put_placement(
                State(state.clone()),
                Extension(crate::api::settings::tests_support::admin_auth()),
                headers.clone(),
                placement(scope),
            )
            .await
            .unwrap();
            assert!(response.ok, "{scope}");
            let stored = sakka_db::addon_placements::list_for_scope(&state.pool, scope)
                .await
                .unwrap();
            assert_eq!(stored.len(), 1, "{scope}");
        }
    }
}
