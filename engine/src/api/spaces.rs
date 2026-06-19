use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::access::require_space_read;
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_content::content::space::{validate_sections, Section};
use sakka_db::spaces::SpaceRow;

use super::{require_admin, require_space_admin, validate_media_filename, validate_slug, ApiError};

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpaceInfo {
    slug: String,
    name: String,
    description: Option<String>,
    theme: Option<String>,
    space_type: String,
    layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    // Section flattens HashMap<String, toml::Value>, which has no JsonSchema
    // impl — schema via free-form JSON objects instead. Without a schema
    // presence the client's Value.Clean would STRIP sections from validated
    // reads and the Portal editor would never see them.
    #[schemars(with = "Option<Vec<std::collections::HashMap<String, serde_json::Value>>>")]
    sections: Option<Vec<Section>>,
    cover: Option<String>,
    cover_remix_id: Option<i64>,
    cover_video: Option<String>,
    card_label: Option<String>,
    accent_color: Option<String>,
    card_source: Option<String>,
    card_animation: Option<String>,
    visibility: String,
    default_visibility: Option<String>,
    default_license: Option<String>,
    backend_name: Option<String>,
    git_remote: Option<String>,
}

fn space_info_from_row(row: SpaceRow, theme: Option<String>) -> SpaceInfo {
    let sections: Option<Vec<Section>> = row
        .sections_json
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok());

    SpaceInfo {
        slug: row.slug,
        name: row.name,
        description: row.description,
        theme,
        space_type: row.space_type,
        layout: row.layout,
        sections,
        cover: row.cover,
        cover_remix_id: row.cover_remix_id,
        cover_video: row.cover_video,
        card_label: row.card_label,
        accent_color: row.accent_color,
        card_source: row.card_source,
        card_animation: row.card_animation,
        visibility: row.visibility,
        default_visibility: row.default_visibility,
        default_license: row.default_license,
        backend_name: row.backend_name,
        git_remote: row.git_remote,
    }
}

async fn resolve_space_theme(pool: &sakka_db::Pool, slug: &str) -> Option<String> {
    sakka_db::theme_assignments::get(pool, &format!("space.{slug}"))
        .await.ok().flatten()
}

/// Gate every sections write behind the engine's validation: known types,
/// in-range allocation props. (SECTION_TYPES previously existed "for
/// validation" but no write path consulted it — arbitrary blobs landed in
/// sections_json.)
fn check_sections(sections: &[Section]) -> Result<(), ApiError> {
    validate_sections(sections).map_err(ApiError::bad_request)
}

/// Per-space card identity validation. Empty strings are clears (caller maps
/// them to NULL), so only non-empty values are checked.
fn check_card_identity(label: Option<&str>, accent: Option<&str>) -> Result<(), ApiError> {
    if let Some(l) = label {
        if l.chars().count() > 40 {
            return Err(ApiError::bad_request("card_label must be 40 characters or fewer"));
        }
    }
    if let Some(a) = accent {
        if !a.is_empty() {
            let ok = a.strip_prefix('#')
                .filter(|h| h.len() == 3 || h.len() == 6)
                .map_or(false, |h| h.chars().all(|c| c.is_ascii_hexdigit()));
            if !ok {
                return Err(ApiError::bad_request("accent_color must be a hex color like #21bc6b"));
            }
        }
    }
    Ok(())
}

/// Card source/animation must be a known catalog value (empty = clear). Keeps
/// CARD_SOURCES/CARD_ANIMATIONS authoritative at the write boundary, the same
/// way `visibility` is checked against SPACE_VISIBILITIES — the resolver's
/// permissive fallback (`resolve_card_visual`) is then defense-in-depth, not the
/// only gate, and the doc "one of CARD_SOURCES" stays true.
fn check_card_source(source: Option<&str>, animation: Option<&str>) -> Result<(), ApiError> {
    use sakka_content::content::space::{CARD_ANIMATIONS, CARD_SOURCES};
    if let Some(s) = source {
        if !s.is_empty() && !CARD_SOURCES.contains(&s) {
            return Err(ApiError::bad_request("card_source must be one of: auto, og, video, animation"));
        }
    }
    if let Some(a) = animation {
        if !a.is_empty() && !CARD_ANIMATIONS.contains(&a) {
            return Err(ApiError::bad_request("card_animation is not a known animation"));
        }
    }
    Ok(())
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<SpaceInfo>>, ApiError> {
    let rows = sakka_db::spaces::list(&state.pool).await?;
    let auth_user = crate::api::posts::try_extract_auth(&state, &headers).await;

    // Filter: the /spaces directory is a discovery surface. Only `public`
    // spaces are listed to everyone; `unlisted` and `private` spaces are
    // URL-only and appear only to a user who holds a per-space role in them
    // (so a member still sees "their" spaces, but neither kind is discoverable
    // to an outsider).
    let rows = if auth_user.is_none() {
        rows.into_iter().filter(|r| r.visibility == "public").collect::<Vec<_>>()
    } else {
        let user = auth_user.as_ref().unwrap();
        // Collect this user's per-space roles in one query.
        let user_perms = sakka_db::permissions::list_for_user(&state.pool, user.id)
            .await
            .unwrap_or_default();
        let user_spaces: std::collections::HashSet<String> =
            user_perms.into_iter().map(|p| p.space_slug).collect();
        rows.into_iter()
            .filter(|r| r.visibility == "public" || user_spaces.contains(&r.slug))
            .collect::<Vec<_>>()
    };

    // Batch-load all theme assignments in one query to avoid N+1.
    let all_assignments = sakka_db::theme_assignments::get_all(&state.pool).await
        .unwrap_or_default();
    let theme_map: std::collections::HashMap<String, String> = all_assignments.into_iter()
        .filter(|(scope, _)| scope.starts_with("space."))
        .map(|(scope, theme)| (scope[6..].to_string(), theme))
        .collect();
    let spaces = rows.into_iter().map(|row| {
        let theme = theme_map.get(&row.slug).cloned();
        space_info_from_row(row, theme)
    }).collect();
    Ok(Json(spaces))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    headers: HeaderMap,
) -> Result<Json<SpaceInfo>, ApiError> {
    validate_slug(&space)?;

    // Space visibility gate: private spaces return 404 to anonymous/unprivileged callers.
    let auth_user = crate::api::posts::try_extract_auth(&state, &headers).await;
    require_space_read(&state, auth_user.as_ref(), &space).await?;

    let row = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{}' not found", space)))?;

    let theme = resolve_space_theme(&state.pool, &row.slug).await;
    Ok(Json(space_info_from_row(row, theme)))
}

#[derive(Deserialize)]
pub struct CreateSpace {
    name: String,
    description: Option<String>,
    theme: Option<String>,
    space_type: Option<String>,
    layout: Option<String>,
    sections: Option<Vec<Section>>,
    cover: Option<String>,
    cover_remix_id: Option<i64>,
    cover_video: Option<String>,
    card_label: Option<String>,
    accent_color: Option<String>,
    card_source: Option<String>,
    card_animation: Option<String>,
    visibility: Option<String>,
    default_visibility: Option<String>,
    default_license: Option<String>,
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<CreateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    require_admin(&auth_user)?;
    let slug = slug::slugify(&payload.name);
    if slug.is_empty() {
        return Err(ApiError::bad_request("Name resolves to empty slug after sanitization"));
    }
    validate_slug(&slug)?;

    if sakka_db::spaces::exists(&state.pool, &slug).await? {
        return Err(ApiError::conflict(format!("Space '{}' already exists", slug)));
    }

    if let Some(ref sections) = payload.sections {
        check_sections(sections)?;
    }
    let sections_json = payload.sections.as_ref().and_then(|s| {
        if s.is_empty() { None } else { serde_json::to_string(s).ok() }
    });

    check_card_identity(payload.card_label.as_deref(), payload.accent_color.as_deref())?;
    check_card_source(payload.card_source.as_deref(), payload.card_animation.as_deref())?;

    if let Some(ref cover) = payload.cover {
        if !cover.is_empty() { validate_media_filename(cover)?; }
    }
    if let Some(ref cover_video) = payload.cover_video {
        if !cover_video.is_empty() { validate_media_filename(cover_video)?; }
    }

    // Write theme to theme_assignments (single source of truth), not the row.
    if let Some(ref theme) = payload.theme {
        if !theme.is_empty() {
            sakka_db::theme_assignments::set(&state.pool, &format!("space.{slug}"), theme).await?;
        }
    }

    let row = SpaceRow {
        slug: slug.clone(),
        name: payload.name,
        description: payload.description,
        theme: None, // theme lives in theme_assignments, not the row
        space_type: payload.space_type.unwrap_or_else(|| "blog".into()),
        layout: payload.layout,
        sections_json,
        cover: payload.cover,
        cover_remix_id: payload.cover_remix_id,
        visibility: payload.visibility.unwrap_or_else(|| "public".into()),
        default_visibility: payload.default_visibility,
        default_license: payload.default_license,
        sort_order: 0,
        backend_name: None,
        git_remote: None,
        cover_video: payload.cover_video,
        card_label: payload.card_label.and_then(|l| {
            let t = l.trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        }),
        accent_color: payload.accent_color.and_then(|a| {
            if a.is_empty() { None } else { Some(a) }
        }),
        card_source: payload.card_source,
        card_animation: payload.card_animation,
    };
    sakka_db::spaces::insert(&state.pool, &row).await?;

    // Auto-grant the creator space-admin role so they can write to the space
    // immediately. This also ensures the space has at least one row in
    // space_permissions, which prevents the (now-removed) open-access shortcut
    // from ever triggering for new spaces.
    sakka_db::permissions::set(&state.pool, auth_user.id, &slug, "space-admin").await?;

    // Auto-create default "general" category
    sakka_db::categories::insert(&state.pool, &sakka_db::categories::CategoryRow {
        space: slug.clone(),
        slug: "general".into(),
        name: "General".into(),
        description: None,
        icon: None,
        color: None,
        sort_order: 0,
    }).await?;

    // Create content directory (posts still live on filesystem)
    let dir = state.project_dir.join("content").join(&slug).join("general");
    std::fs::create_dir_all(&dir)?;

    state.commit_queue.commit(format!("Create space {}", slug)).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let slug_audit = slug.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::SPACE_CREATE,
            Some("space"), Some(&slug_audit), None, None,
        ).await;
    });

    let theme = resolve_space_theme(&state.pool, &row.slug).await;
    Ok(Json(space_info_from_row(row, theme)))
}

#[derive(Deserialize)]
pub struct UpdateSpace {
    name: Option<String>,
    description: Option<String>,
    theme: Option<String>,
    space_type: Option<String>,
    layout: Option<String>,
    sections: Option<Vec<Section>>,
    cover: Option<String>,
    cover_remix_id: Option<i64>,
    cover_video: Option<String>,
    card_label: Option<String>,
    accent_color: Option<String>,
    card_source: Option<String>,
    card_animation: Option<String>,
    visibility: Option<String>,
    default_visibility: Option<String>,
    default_license: Option<String>,
    backend_name: Option<String>,
    git_remote: Option<String>,
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(payload): Json<UpdateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&space)?;

    let mut row = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{}' not found", space)))?;

    // Apply updates
    if let Some(name) = payload.name { row.name = name; }
    if let Some(desc) = payload.description {
        row.description = if desc.is_empty() { None } else { Some(desc) };
    }
    if let Some(theme) = payload.theme {
        let scope = format!("space.{}", space);
        if theme.is_empty() {
            sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
        } else {
            sakka_db::theme_assignments::set(&state.pool, &scope, &theme).await?;
        }
    }
    if let Some(space_type) = payload.space_type { row.space_type = space_type; }
    if let Some(layout) = payload.layout {
        row.layout = if layout.is_empty() { None } else { Some(layout) };
    }
    if let Some(sections) = payload.sections {
        check_sections(&sections)?;
        row.sections_json = if sections.is_empty() {
            None
        } else {
            serde_json::to_string(&sections).ok()
        };
    }
    if let Some(cover) = payload.cover {
        if !cover.is_empty() { validate_media_filename(&cover)?; }
        row.cover = if cover.is_empty() { None } else { Some(cover) };
    }
    if let Some(cv) = payload.cover_video {
        if !cv.is_empty() { validate_media_filename(&cv)?; }
        row.cover_video = if cv.is_empty() { None } else { Some(cv) };
    }
    check_card_identity(payload.card_label.as_deref(), payload.accent_color.as_deref())?;
    check_card_source(payload.card_source.as_deref(), payload.card_animation.as_deref())?;
    if let Some(l) = payload.card_label {
        row.card_label = if l.trim().is_empty() { None } else { Some(l.trim().to_string()) };
    }
    if let Some(a) = payload.accent_color {
        row.accent_color = if a.is_empty() { None } else { Some(a) };
    }
    if let Some(cs) = payload.card_source {
        row.card_source = if cs.is_empty() { None } else { Some(cs) };
    }
    if let Some(ca) = payload.card_animation {
        row.card_animation = if ca.is_empty() { None } else { Some(ca) };
    }
    // cover_remix_id: 0 or absent = clear, positive = set
    if let Some(rid) = payload.cover_remix_id {
        row.cover_remix_id = if rid <= 0 { None } else { Some(rid) };
    }
    if let Some(vis) = payload.visibility
        && sakka_content::content::space::SPACE_VISIBILITIES.contains(&vis.as_str()) {
            row.visibility = vis;
        }
    if let Some(dv) = payload.default_visibility {
        row.default_visibility = if dv.is_empty() { None } else { Some(dv) };
    }
    if let Some(dl) = payload.default_license {
        row.default_license = if dl.is_empty() { None } else { Some(dl) };
    }
    if let Some(bn) = payload.backend_name {
        row.backend_name = if bn.is_empty() { None } else { Some(bn) };
    }
    if let Some(gr) = payload.git_remote {
        let old_codename = row.git_remote.clone();
        if gr.is_empty() {
            row.git_remote = None;
        } else {
            if sakka_db::git_remotes::get(&state.pool, &gr).await?.is_none() {
                return Err(ApiError::bad_request(format!(
                    "Git remote '{}' does not exist", gr
                )));
            }
            row.git_remote = Some(gr);
        }
        if row.git_remote != old_codename {
            if let Some(ref codename) = row.git_remote {
                let project_dir = state.project_dir.clone();
                let cn = codename.clone();
                let sp = space.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(e) = sakka_git::full_mirror_space(&project_dir, &cn, &sp) {
                        eprintln!("Warning: initial mirror for space '{}' to '{}' failed: {}", sp, cn, e);
                    }
                }).await;
            }
        }
    }

    sakka_db::spaces::update(&state.pool, &space, &row).await?;

    state.commit_queue.commit(format!("Update space {}", space)).await;

    // A space's theme / type / layout / visibility all change rendered output;
    // rebuild so the edit shows on the site (parity with /theme-assignments,
    // which already rebuilds — the space editor previously did not).
    state.build_queue.build_background();

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let space_audit = space.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::SPACE_UPDATE,
            Some("space"), Some(&space_audit), None, None,
        ).await;
    });

    let theme = resolve_space_theme(&state.pool, &row.slug).await;
    Ok(Json(space_info_from_row(row, theme)))
}

/// Narrow payload for the per-space space-admin settings endpoint.
///
/// Intentionally omits `git_remote`, `backend_name`, and `space_type` — these
/// are infrastructure fields that only a system admin may change via the full
/// `PUT /api/spaces/{slug}` endpoint. The exclusion is structural (not a
/// runtime gate): a per-space space-admin's request body is parsed into this
/// type, so it is UNCOMPILABLE to include those fields in such a request.
#[derive(Deserialize, Default)]
pub struct SpaceSettingsUpdate {
    pub name: Option<String>,
    pub description: Option<String>,
    pub visibility: Option<String>,
    pub theme: Option<String>,
    pub default_visibility: Option<String>,
    pub default_license: Option<String>,
    // Presentation: how this space's card/landing render. Space-admin territory —
    // it affects only this space's own look, never infrastructure.
    pub layout: Option<String>,
    pub sections: Option<Vec<Section>>,
    pub cover: Option<String>,
    pub cover_remix_id: Option<i64>,
    pub cover_video: Option<String>,
    pub card_label: Option<String>,
    pub accent_color: Option<String>,
    pub card_source: Option<String>,
    pub card_animation: Option<String>,
}

/// `PUT /api/spaces/{slug}/settings`
///
/// A per-space space-admin (or system admin) updates their OWN space's everyday
/// settings — identity (name, description, visibility, theme, defaults) and
/// presentation (layout, cover image/video/display, custom card composition).
/// Infrastructure fields (`git_remote`, `backend_name`) and `space_type` are
/// intentionally absent from `SpaceSettingsUpdate`; they can only be changed
/// via the full `PUT /api/spaces/{slug}` (system admin only).
pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(payload): Json<SpaceSettingsUpdate>,
) -> Result<Json<SpaceInfo>, ApiError> {
    require_space_admin(&state.pool, &auth_user, &space).await?;
    validate_slug(&space)?;

    let mut row = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{}' not found", space)))?;

    // Apply only the narrow set of everyday fields.
    if let Some(name) = payload.name { row.name = name; }
    if let Some(desc) = payload.description {
        row.description = if desc.is_empty() { None } else { Some(desc) };
    }
    if let Some(theme) = payload.theme {
        let scope = format!("space.{}", space);
        if theme.is_empty() {
            sakka_db::theme_assignments::delete(&state.pool, &scope).await?;
        } else {
            sakka_db::theme_assignments::set(&state.pool, &scope, &theme).await?;
        }
    }
    if let Some(vis) = payload.visibility
        && sakka_content::content::space::SPACE_VISIBILITIES.contains(&vis.as_str()) {
            row.visibility = vis;
        }
    if let Some(dv) = payload.default_visibility {
        row.default_visibility = if dv.is_empty() { None } else { Some(dv) };
    }
    if let Some(dl) = payload.default_license {
        row.default_license = if dl.is_empty() { None } else { Some(dl) };
    }
    // Presentation fields — same clear-on-empty semantics as the full handler.
    if let Some(layout) = payload.layout {
        row.layout = if layout.is_empty() { None } else { Some(layout) };
    }
    if let Some(sections) = payload.sections {
        check_sections(&sections)?;
        row.sections_json = if sections.is_empty() {
            None
        } else {
            serde_json::to_string(&sections).ok()
        };
    }
    if let Some(cover) = payload.cover {
        if !cover.is_empty() { validate_media_filename(&cover)?; }
        row.cover = if cover.is_empty() { None } else { Some(cover) };
    }
    if let Some(rid) = payload.cover_remix_id {
        row.cover_remix_id = if rid <= 0 { None } else { Some(rid) };
    }
    if let Some(cv) = payload.cover_video {
        if !cv.is_empty() { validate_media_filename(&cv)?; }
        row.cover_video = if cv.is_empty() { None } else { Some(cv) };
    }
    check_card_identity(payload.card_label.as_deref(), payload.accent_color.as_deref())?;
    check_card_source(payload.card_source.as_deref(), payload.card_animation.as_deref())?;
    if let Some(l) = payload.card_label {
        row.card_label = if l.trim().is_empty() { None } else { Some(l.trim().to_string()) };
    }
    if let Some(a) = payload.accent_color {
        row.accent_color = if a.is_empty() { None } else { Some(a) };
    }
    if let Some(cs) = payload.card_source {
        row.card_source = if cs.is_empty() { None } else { Some(cs) };
    }
    if let Some(ca) = payload.card_animation {
        row.card_animation = if ca.is_empty() { None } else { Some(ca) };
    }

    sakka_db::spaces::update(&state.pool, &space, &row).await?;

    state.commit_queue.commit(format!("Update space settings {}", space)).await;
    state.build_queue.build_background();

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let space_audit = space.clone();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::SPACE_UPDATE,
            Some("space"), Some(&space_audit), None, None,
        ).await;
    });

    let theme = resolve_space_theme(&state.pool, &row.slug).await;
    Ok(Json(space_info_from_row(row, theme)))
}

/// `GET /api/spaces/section-types` — the space landing-page section vocabulary
/// for the Portal editor. Static metadata, same shape as the home-sections
/// catalog. Two types: `posts` — a post collection whose arrangement is a
/// `section_style` catalog pick (grid / editorial / a custom authored style) with
/// a `limit` count — and `masthead`, the space identity banner (no fields). The
/// legacy `post_<arr>` arrangement types still render (the engine maps them to the
/// matching built-in style) but are no longer offered here.
///
/// [`section_post_demand`]: sakka_content::content::space::section_post_demand
pub async fn section_types() -> Json<Vec<super::home_sections::SectionTypeDef>> {
    use super::home_sections::{FieldDef, SectionTypeDef};

    Json(vec![
        SectionTypeDef {
            name: "posts",
            label: "Posts",
            fields: vec![
                FieldDef {
                    name: "section_style",
                    label: "Style",
                    field_type: "section_style",
                    default: Some(serde_json::json!("grid")),
                    options: vec![],
                },
                // No default: an absent limit means "all remaining posts".
                FieldDef { name: "limit", label: "Posts to show", field_type: "number", default: None, options: vec![] },
            ],
        },
        SectionTypeDef { name: "masthead", label: "Masthead", fields: vec![] },
        // NOTE: this SPACE `hero` (catalog-driven decorator×hero banner) is a
        // distinct type from the home-page `hero` in
        // `home_sections::section_type_defs` (title/subtitle/cta). Separate
        // registries + validators — no shared path despite the shared name.
        SectionTypeDef {
            name: "hero",
            label: "Hero",
            fields: vec![
                FieldDef { name: "hero_style",    label: "Hero style",            field_type: "hero_style",    default: Some(serde_json::json!("focus")),         options: vec![] },
                FieldDef { name: "decorator",     label: "Decorator",             field_type: "hero_decorator",default: Some(serde_json::json!("rune")),          options: vec![] },
                FieldDef { name: "source",        label: "Source",                field_type: "select",        default: Some(serde_json::json!("recent")),        options: vec!["recent", "picked"] },
                FieldDef { name: "slugs",         label: "Picked posts",          field_type: "slugs",         default: Some(serde_json::json!([])),              options: vec![] },
                FieldDef { name: "limit",         label: "Item count",            field_type: "number",        default: Some(serde_json::json!(5)),               options: vec![] },
                FieldDef { name: "top_bar",       label: "Top bar (nav in band)", field_type: "boolean",       default: Some(serde_json::json!(false)),           options: vec![] },
                FieldDef { name: "sidebar_bg",    label: "Sidebar background",    field_type: "select",        default: Some(serde_json::json!("transparent")),   options: vec!["transparent", "solid"] },
                FieldDef { name: "hero_image",    label: "Mascot image",          field_type: "image",         default: None,                                     options: vec![] },
                FieldDef { name: "mascot_size",   label: "Mascot size",           field_type: "select",        default: Some(serde_json::json!("lg")),            options: vec!["sm", "md", "lg", "xl"] },
                FieldDef { name: "mascot_layer",  label: "Mascot layer",          field_type: "select",        default: Some(serde_json::json!("behind")),        options: vec!["behind", "front"] },
                FieldDef { name: "mascot_anchor", label: "Mascot anchor",         field_type: "select",        default: Some(serde_json::json!("bottom-right")),  options: vec!["bottom-right", "bottom-left", "right", "bottom-center"] },
                FieldDef { name: "mascot_flip",   label: "Mirror mascot",         field_type: "boolean",       default: Some(serde_json::json!(false)),           options: vec![] },
            ],
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use tempfile::TempDir;

    #[test]
    fn check_card_source_allowlists_known_values() {
        // Known sources pass; empty (= clear) passes; unknown is rejected.
        assert!(check_card_source(Some("auto"), None).is_ok());
        assert!(check_card_source(Some("og"), None).is_ok());
        assert!(check_card_source(Some("video"), None).is_ok());
        assert!(check_card_source(Some("animation"), None).is_ok());
        assert!(check_card_source(Some(""), None).is_ok());
        assert!(check_card_source(None, None).is_ok());
        assert!(check_card_source(Some("garbage"), None).is_err());
        assert!(check_card_source(Some("OG"), None).is_err()); // case-sensitive
        // card_animation: empty (= clear) passes; a curated catalog id passes; an
        // unknown id is rejected.
        assert!(check_card_source(None, Some("")).is_ok());
        assert!(check_card_source(None, Some("aurora")).is_ok());
        assert!(check_card_source(None, Some("nonexistent-fx")).is_err());
    }

    async fn make_state(tmp: &std::path::Path) -> Arc<AppState> {
        let pool = sakka_db::init_in_memory().await.expect("in-memory DB");
        Arc::new(crate::serve::test_app_state(tmp, pool.clone()).await)
    }

    async fn create_user(state: &AppState, username: &str, role: sakka_db::users::Role) -> i64 {
        let hash = crate::api::auth_core::hash_password("password12345").unwrap();
        sakka_db::users::create(&state.pool, username, &hash, role).await.unwrap()
    }

    fn admin_auth(id: i64) -> AuthUser {
        AuthUser { id, username: "admin".to_string(), role: "admin".to_string() }
    }

    fn user_auth(id: i64) -> AuthUser {
        AuthUser { id, username: "member".to_string(), role: "user".to_string() }
    }

    /// Create a space via the create handler (as a system admin) and return the slug.
    async fn create_space_as_admin(state: &Arc<AppState>, admin_id: i64, name: &str) -> String {
        create(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Json(CreateSpace {
                name: name.to_string(),
                description: None,
                theme: None,
                space_type: None,
                layout: None,
                sections: None,
                cover: None,
                cover_remix_id: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
                visibility: None,
                default_visibility: None,
                default_license: None,
            }),
        )
        .await
        .expect("create space must succeed")
        .0
        .slug
    }

    /// The full `update` handler (system admin, used by the space editor) sets a
    /// video cover for the highlight card, persists it, and clears it on empty.
    #[tokio::test]
    async fn update_sets_and_clears_cover_video() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space = create_space_as_admin(&state, admin_id, "reel").await;

        let resp = update(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space.clone()),
            Json(UpdateSpace {
                name: None, description: None, theme: None, space_type: None,
                layout: None, sections: None,
                cover: Some("poster.jpg".into()),
                cover_remix_id: None,
                cover_video: Some("loop.webm".into()),
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
                visibility: None, default_visibility: None, default_license: None,
                backend_name: None, git_remote: None,
            }),
        )
        .await
        .expect("update must succeed");
        assert_eq!(resp.0.cover_video.as_deref(), Some("loop.webm"));

        // Persisted on the row.
        let row = sakka_db::spaces::get(&state.pool, &space).await.unwrap().unwrap();
        assert_eq!(row.cover_video.as_deref(), Some("loop.webm"));

        // An empty string clears the video but leaves the image cover (poster).
        let resp2 = update(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space.clone()),
            Json(UpdateSpace {
                name: None, description: None, theme: None, space_type: None,
                layout: None, sections: None, cover: None,
                cover_remix_id: None,
                cover_video: Some(String::new()),
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
                visibility: None, default_visibility: None, default_license: None,
                backend_name: None, git_remote: None,
            }),
        )
        .await
        .expect("clear update must succeed");
        assert_eq!(resp2.0.cover_video, None);
        assert_eq!(resp2.0.cover.as_deref(), Some("poster.jpg"));
    }

    // ── update_settings tests ─────────────────────────────────────────

    #[tokio::test]
    async fn space_admin_can_update_own_space_settings() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "myspace").await;

        // Grant space-admin role to a regular user
        let sa_id = create_user(&state, "sa", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
            .await
            .unwrap();

        let resp = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                name: Some("Updated Name".to_string()),
                description: Some("A new desc".to_string()),
                default_license: Some("CC-BY-4.0".to_string()),
                ..Default::default()
            }),
        )
        .await
        .expect("space-admin update must succeed");

        assert_eq!(resp.0.name, "Updated Name");
        assert_eq!(resp.0.description, Some("A new desc".to_string()));
        assert_eq!(resp.0.default_license, Some("CC-BY-4.0".to_string()));
    }

    /// Presentation fields (layout, cover image/video) are settable by a PLAIN
    /// space-admin through the narrow settings endpoint — they shape only this
    /// space's own look. Regression for the gap where they were stranded on the
    /// instance-admin-only space console.
    #[tokio::test]
    async fn space_admin_can_update_presentation() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "lookbook").await;

        let sa_id = create_user(&state, "sa-pres", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
            .await
            .unwrap();

        let resp = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                layout: Some("magazine".to_string()),
                cover: Some("poster.jpg".to_string()),
                cover_video: Some("loop.webm".to_string()),
                ..Default::default()
            }),
        )
        .await
        .expect("space-admin presentation update must succeed");

        assert_eq!(resp.0.layout.as_deref(), Some("magazine"));
        assert_eq!(resp.0.cover.as_deref(), Some("poster.jpg"));
        assert_eq!(resp.0.cover_video.as_deref(), Some("loop.webm"));

        // Empty string clears, same as the full handler.
        let resp = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                cover_video: Some(String::new()),
                ..Default::default()
            }),
        )
        .await
        .expect("clearing presentation must succeed");
        assert_eq!(resp.0.cover_video, None);
        assert_eq!(resp.0.cover.as_deref(), Some("poster.jpg"), "untouched fields persist");

        // A malicious media path is rejected at the boundary.
        let err = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                cover: Some("../../etc/passwd".to_string()),
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    /// Sections travel the space-admin settings endpoint: explicit list
    /// persists, empty list clears back to the preset path. Regression — the
    /// field used to exist only on the instance-admin console, so a space
    /// admin's Portal editor would have had no write path (serde silently
    /// dropping the unknown field).
    #[tokio::test]
    async fn space_admin_can_edit_sections() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "frontpage").await;

        let sa_id = create_user(&state, "sa-sections", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
            .await
            .unwrap();

        // Space starts on a named preset…
        let _ = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { layout: Some("magazine".into()), ..Default::default() }),
        )
        .await
        .expect("preset update must succeed");

        let sections: Vec<Section> = serde_json::from_value(serde_json::json!([
            { "type": "masthead" },
            { "type": "post_grid", "limit": 6 },
        ]))
        .unwrap();

        // …then the editor saves explicit sections and clears the preset in
        // one call, leaving a single source of truth.
        let resp = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { sections: Some(sections), layout: Some(String::new()), ..Default::default() }),
        )
        .await
        .expect("space-admin sections update must succeed");

        let got = resp.0.sections.as_ref().expect("sections returned");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].section_type, "masthead");
        assert_eq!(got[1].section_type, "post_grid");
        assert_eq!(resp.0.layout, None, "explicit sections clear the preset");

        // Persisted, not just echoed.
        let row = sakka_db::spaces::get(&state.pool, &space_slug).await.unwrap().unwrap();
        let stored = row.sections_json.expect("sections_json persisted");
        assert!(stored.contains("post_grid"));

        // Empty list clears back to NULL (preset fallback path).
        let resp = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { sections: Some(vec![]), ..Default::default() }),
        )
        .await
        .expect("clearing sections must succeed");
        assert!(resp.0.sections.is_none());
        let row = sakka_db::spaces::get(&state.pool, &space_slug).await.unwrap().unwrap();
        assert!(row.sections_json.is_none());
    }

    #[tokio::test]
    async fn space_admin_can_set_card_identity_and_bad_values_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "chapters").await;
        let sa_id = create_user(&state, "sa-card", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin").await.unwrap();

        // Valid: label + hex accent persist.
        let resp = update_settings(
            State(state.clone()), Extension(user_auth(sa_id)), Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                card_label: Some("Chapter 1".into()),
                accent_color: Some("#21bc6b".into()),
                ..Default::default()
            }),
        ).await.expect("valid card identity must save");
        assert_eq!(resp.0.card_label.as_deref(), Some("Chapter 1"));
        assert_eq!(resp.0.accent_color.as_deref(), Some("#21bc6b"));

        // Empty clears to NULL.
        let resp = update_settings(
            State(state.clone()), Extension(user_auth(sa_id)), Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { accent_color: Some(String::new()), ..Default::default() }),
        ).await.expect("clear must save");
        assert!(resp.0.accent_color.is_none());

        // Invalid hex rejected.
        let err = update_settings(
            State(state.clone()), Extension(user_auth(sa_id)), Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { accent_color: Some("not-a-color".into()), ..Default::default() }),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);

        // Over-length label rejected.
        let err = update_settings(
            State(state.clone()), Extension(user_auth(sa_id)), Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { card_label: Some("x".repeat(41)), ..Default::default() }),
        ).await.unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
    }

    /// Every sections write path rejects invalid payloads. Regression —
    /// SECTION_TYPES existed "for validation" but no handler consulted it,
    /// so arbitrary type strings and unbounded props landed in sections_json.
    #[tokio::test]
    async fn sections_validation_guards_all_write_paths() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "guarded").await;

        let unknown: Vec<Section> = serde_json::from_value(
            serde_json::json!([{ "type": "post_carousel" }]),
        )
        .unwrap();
        let err = update_settings(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate { sections: Some(unknown.clone()), ..Default::default() }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);

        let bad_limit: Vec<Section> = serde_json::from_value(
            serde_json::json!([{ "type": "post_grid", "limit": 0 }]),
        )
        .unwrap();
        let err = update(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space_slug.clone()),
            Json(UpdateSpace {
                name: None, description: None, theme: None, space_type: None,
                layout: None, sections: Some(bad_limit), cover: None,
                cover_remix_id: None, cover_video: None,
                card_label: None, accent_color: None,
                card_source: None, card_animation: None,
                visibility: None, default_visibility: None,
                default_license: None, backend_name: None, git_remote: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);

        // Nothing was persisted by the rejected writes.
        let row = sakka_db::spaces::get(&state.pool, &space_slug).await.unwrap().unwrap();
        assert!(row.sections_json.is_none());
    }

    /// Every type in the catalog must be engine-known; posts/masthead/hero are
    /// all offered, with engine-consumed fields only.
    #[tokio::test]
    async fn section_types_catalog_matches_engine_vocabulary() {
        let catalog = section_types().await.0;
        let names: Vec<&str> = catalog.iter().map(|t| t.name).collect();
        assert_eq!(names, vec!["posts", "masthead", "hero"]);
        for t in &catalog {
            assert!(
                sakka_content::content::space::SECTION_TYPES.contains(&t.name),
                "catalog type '{}' must be engine-known", t.name
            );
        }
        // Every field name in the catalog must be one the engine actually consumes.
        // This guards against typo'd magic strings in section_types() going unnoticed
        // (the engine reads them via props.get("...") with no compile-time tie).
        for t in &catalog {
            for f in &t.fields {
                assert!(
                    matches!(
                        f.name,
                        "section_style" | "limit"                               // posts
                        | "hero_style" | "decorator" | "source" | "slugs"       // hero
                        | "top_bar" | "sidebar_bg" | "hero_image"
                        | "mascot_size" | "mascot_layer" | "mascot_anchor" | "mascot_flip"
                    ),
                    "catalog field '{}' on type '{}' is not engine-consumed",
                    f.name,
                    t.name
                );
            }
        }
        let posts = catalog.iter().find(|t| t.name == "posts").unwrap();
        let style = posts.fields.iter().find(|f| f.name == "section_style").unwrap();
        assert_eq!(style.field_type, "section_style");
        assert_eq!(style.default, Some(serde_json::json!("grid")));
        let masthead = catalog.iter().find(|t| t.name == "masthead").unwrap();
        assert!(masthead.fields.is_empty());
    }

    #[tokio::test]
    async fn section_types_includes_hero() {
        let Json(defs) = section_types().await;
        let hero = defs.iter().find(|d| d.name == "hero").expect("hero type");
        let names: Vec<_> = hero.fields.iter().map(|f| f.name).collect();
        assert!(names.contains(&"hero_style"));
        assert!(names.contains(&"decorator"));
        assert!(names.contains(&"mascot_size"));
    }

    #[tokio::test]
    async fn per_space_reader_cannot_update_settings() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "myspace2").await;

        // Grant only reader role — below space-admin
        let reader_id = create_user(&state, "reader", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, reader_id, &space_slug, "reader")
            .await
            .unwrap();

        let err = update_settings(
            State(state.clone()),
            Extension(user_auth(reader_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                name: Some("Hacked".to_string()),
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn space_admin_cannot_update_other_space_settings() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_a = create_space_as_admin(&state, admin_id, "space-a").await;
        let space_b = create_space_as_admin(&state, admin_id, "space-b").await;

        // Grant space-admin only for space A
        let sa_id = create_user(&state, "sa", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_a, "space-admin")
            .await
            .unwrap();

        // Attempt to update space B (a different space) → must fail
        let err = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_b.clone()),
            Json(SpaceSettingsUpdate {
                name: Some("Trespass".to_string()),
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn system_admin_can_update_space_settings() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "adminspace").await;

        let resp = update_settings(
            State(state.clone()),
            Extension(admin_auth(admin_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                name: Some("Admin Updated".to_string()),
                ..Default::default()
            }),
        )
        .await
        .expect("system admin must be able to update space settings");

        assert_eq!(resp.0.name, "Admin Updated");
    }

    #[tokio::test]
    async fn space_settings_update_clears_override_when_sent_empty() {
        // Regression: sending Some("") for default_license / default_visibility
        // must clear the existing DB override (set the column to NULL).
        // Previously the frontend omitted empty values entirely (undefined →
        // omitted by JSON.stringify), so the backend's `if let Some(…)` branch
        // never fired and the old value stayed in the DB.
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "clear-test").await;

        // Seed the space with known override values.
        let mut row = sakka_db::spaces::get(&state.pool, &space_slug)
            .await
            .unwrap()
            .expect("space must exist after creation");
        row.default_license = Some("CC-BY-4.0".to_string());
        row.default_visibility = Some("unlisted".to_string());
        sakka_db::spaces::update(&state.pool, &space_slug, &row)
            .await
            .unwrap();

        // Grant space-admin to a regular user.
        let sa_id = create_user(&state, "sa-clear", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
            .await
            .unwrap();

        // Call update_settings with empty strings — the backend must clear both columns.
        let _ = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                default_visibility: Some("".to_string()),
                default_license: Some("".to_string()),
                ..Default::default()
            }),
        )
        .await
        .expect("clearing overrides via empty string must succeed");

        // Re-fetch from DB: both columns must be None (cleared).
        let after = sakka_db::spaces::get(&state.pool, &space_slug)
            .await
            .unwrap()
            .expect("space must still exist after settings update");

        assert!(
            after.default_license.is_none(),
            "default_license must be cleared when sent as empty string; got {:?}",
            after.default_license,
        );
        assert!(
            after.default_visibility.is_none(),
            "default_visibility must be cleared when sent as empty string; got {:?}",
            after.default_visibility,
        );
    }

    #[tokio::test]
    async fn space_settings_update_preserves_infra_fields() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let admin_id = create_user(&state, "sysadmin", sakka_db::users::Role::Admin).await;
        let space_slug = create_space_as_admin(&state, admin_id, "infra-check").await;

        // Seed the infrastructure fields that the narrow endpoint must NOT touch.
        let mut row = sakka_db::spaces::get(&state.pool, &space_slug)
            .await
            .unwrap()
            .expect("space must exist after creation");
        row.git_remote = Some("origin-mirror".to_string());
        row.backend_name = Some("cdn-east".to_string());
        row.space_type = "wiki".to_string();
        row.cover = Some("hero.jpg".to_string());
        row.layout = Some("wide".to_string());
        sakka_db::spaces::update(&state.pool, &space_slug, &row)
            .await
            .unwrap();

        // Grant a regular user space-admin on this space.
        let sa_id = create_user(&state, "sa-infra", sakka_db::users::Role::User).await;
        sakka_db::permissions::set(&state.pool, sa_id, &space_slug, "space-admin")
            .await
            .unwrap();

        // The space-admin renames the space — nothing else.
        // We re-fetch from DB below, so the returned SpaceInfo is intentionally discarded.
        let _ = update_settings(
            State(state.clone()),
            Extension(user_auth(sa_id)),
            Path(space_slug.clone()),
            Json(SpaceSettingsUpdate {
                name: Some("Renamed".to_string()),
                ..Default::default()
            }),
        )
        .await
        .expect("space-admin settings update must succeed");

        // Re-fetch and verify: name changed, infra fields untouched.
        let after = sakka_db::spaces::get(&state.pool, &space_slug)
            .await
            .unwrap()
            .expect("space must still exist after settings update");

        assert_eq!(after.name, "Renamed", "name must be updated by narrow endpoint");
        assert_eq!(
            after.git_remote.as_deref(),
            Some("origin-mirror"),
            "git_remote must not be wiped by narrow settings update"
        );
        assert_eq!(
            after.backend_name.as_deref(),
            Some("cdn-east"),
            "backend_name must not be wiped by narrow settings update"
        );
        assert_eq!(
            after.space_type, "wiki",
            "space_type must not be wiped by narrow settings update"
        );
        assert_eq!(
            after.cover.as_deref(),
            Some("hero.jpg"),
            "cover must not be wiped by narrow settings update"
        );
        assert_eq!(
            after.layout.as_deref(),
            Some("wide"),
            "layout must not be wiped by narrow settings update"
        );
    }
}
