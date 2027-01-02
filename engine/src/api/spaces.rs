use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::access::require_space_read;
use crate::api::auth::AuthUser;
use crate::api::settings_manifest::{check_accent_color, check_space_name};
use crate::api::settings_scoped::space_files::{self, SpaceSaveQuery};
use crate::serve::AppState;
use sakka_content::content::post_visibility::PostVisibility;
use sakka_content::content::space::{Section, validate_sections};
use sakka_content::content::space_visibility::SpaceVisibility;
use sakka_db::spaces::SpaceRow;

use super::{ApiError, validate_media_filename, validate_new_slug, validate_slug};

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SpaceInfo {
    slug: String,
    name: String,
    category_count: i64,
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
    visibility: SpaceVisibility,
    default_visibility: Option<String>,
    default_license: Option<String>,
    backend_name: Option<String>,
    git_remote: Option<String>,
    /// In the answer to a save that made the files of the space public only:
    /// the number of its files that stayed private.
    #[serde(skip_serializing_if = "Option::is_none")]
    private_files: Option<i64>,
}

fn space_info_from_row(
    row: SpaceRow,
    theme: Option<String>,
    category_count: i64,
    include_infrastructure: bool,
) -> SpaceInfo {
    let sections: Option<Vec<Section>> = row
        .sections_json
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok());

    SpaceInfo {
        slug: row.slug,
        name: row.name,
        category_count,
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
        backend_name: include_infrastructure.then_some(row.backend_name).flatten(),
        git_remote: include_infrastructure.then_some(row.git_remote).flatten(),
        private_files: None,
    }
}

/// Resolve a space's theme OVERRIDE (not the effective theme — no "default"
/// fallback): `None` means the space has no `theme_assignments` row and
/// inherits the instance default. `spaces.theme` is not the source of truth
/// (see `sakka_db::theme_assignments::migrate_space_themes`); this is the
/// one place both the space settings write path and the scoped-settings read
/// engine (`settings_scoped::read_space`) resolve a space's theme, so the
/// `space.{slug}` scope string only ever gets built in one place.
pub(crate) async fn resolve_space_theme(pool: &sakka_db::Pool, slug: &str) -> Option<String> {
    sakka_db::theme_assignments::get(pool, &format!("space.{slug}"))
        .await
        .ok()
        .flatten()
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
    if let Some(l) = label
        && l.chars().count() > 40
    {
        return Err(ApiError::bad_request(
            "Line above title must be 40 characters or fewer",
        ));
    }
    if let Some(a) = accent {
        check_accent_color(a).map_err(ApiError::bad_request)?;
    }
    Ok(())
}

/// Card source/animation must be a known catalog value (empty = clear). Keeps
/// CARD_SOURCES/CARD_ANIMATIONS authoritative at the write boundary, the same
/// way `visibility` is checked against SpaceVisibility — the resolver's
/// permissive fallback (`resolve_card_visual`) is then defense-in-depth, not the
/// only gate, and the doc "one of CARD_SOURCES" stays true.
fn check_card_source(source: Option<&str>, animation: Option<&str>) -> Result<(), ApiError> {
    use sakka_content::content::space::{CARD_ANIMATIONS, CARD_SOURCES};
    if let Some(s) = source
        && !s.is_empty()
        && !CARD_SOURCES.contains(&s)
    {
        return Err(ApiError::bad_request(
            "Choose Auto, Identity card, Video or Animation as the card source.",
        ));
    }
    if let Some(a) = animation
        && !a.is_empty()
        && !CARD_ANIMATIONS.contains(&a)
    {
        return Err(ApiError::bad_request(
            "Choose one of the listed animations.",
        ));
    }
    Ok(())
}

/// The default post visibility a request sets for a space: exactly `public`,
/// `unlisted` or `private`, or empty for no default. It becomes a new post's
/// visibility, so it is held to the same values the post API accepts.
fn parse_default_visibility(value: &str) -> Result<Option<String>, ApiError> {
    if value.is_empty() {
        return Ok(None);
    }
    PostVisibility::parse(value)
        .map(|visibility| Some(visibility.as_str().to_string()))
        .ok_or_else(|| {
            ApiError::bad_request("Default visibility must be public, unlisted or private")
        })
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    origin: crate::api::RequestOrigin,
) -> Result<Json<Vec<SpaceInfo>>, ApiError> {
    let rows = sakka_db::spaces::list(&state.pool).await?;
    let auth_user = crate::api::posts::try_extract_auth(&state, origin.0, &headers).await;

    // Filter: the /spaces directory is a discovery surface. Only `public`
    // spaces are listed to everyone; `unlisted` and `private` spaces are
    // URL-only and appear only to a user who holds a per-space role in them
    // (so a member still sees "their" spaces, but neither kind is discoverable
    // to an outsider).
    let rows = if let Some(user) = &auth_user {
        let with_role =
            crate::api::access::visible_spaces::role_space_slugs(&state.pool, user).await?;
        rows.into_iter()
            .filter(|r| crate::api::access::visible_spaces::is_visible(r, &with_role))
            .collect::<Vec<_>>()
    } else {
        rows.into_iter()
            .filter(|r| r.visibility.is_listed())
            .collect::<Vec<_>>()
    };

    // Batch-load all theme assignments in one query to avoid N+1.
    let all_assignments = sakka_db::theme_assignments::get_all(&state.pool)
        .await
        .unwrap_or_default();
    let theme_map: std::collections::HashMap<String, String> = all_assignments
        .into_iter()
        .filter(|(scope, _)| scope.starts_with("space."))
        .map(|(scope, theme)| (scope[6..].to_string(), theme))
        .collect();
    let category_counts = sakka_db::categories::counts_by_space(&state.pool).await?;
    let include_infrastructure = auth_user.as_ref().is_some_and(|user| user.role == "admin");
    let spaces = rows
        .into_iter()
        .map(|row| {
            let theme = theme_map.get(&row.slug).cloned();
            let count = category_counts.get(&row.slug).copied().unwrap_or(0);
            space_info_from_row(row, theme, count, include_infrastructure)
        })
        .collect();
    Ok(Json(spaces))
}

pub async fn get_one(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    headers: HeaderMap,
    origin: crate::api::RequestOrigin,
) -> Result<Json<SpaceInfo>, ApiError> {
    validate_slug(&space)?;

    // Space visibility gate: private spaces return 404 to anonymous/unprivileged callers.
    let auth_user = crate::api::posts::try_extract_auth(&state, origin.0, &headers).await;
    require_space_read(&state, auth_user.as_ref(), &space).await?;

    let row = sakka_db::spaces::get(&state.pool, &space)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Space '{}' not found", space)))?;

    let theme = resolve_space_theme(&state.pool, &row.slug).await;
    let count = sakka_db::categories::count(&state.pool, &row.slug).await?;
    Ok(Json(space_info_from_row(
        row,
        theme,
        count,
        auth_user.as_ref().is_some_and(|user| user.role == "admin"),
    )))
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

#[cfg(test)]
async fn creation_headers(pool: &sakka_db::Pool, user_id: i64) -> HeaderMap {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, user_id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={token}").parse().unwrap(),
    );
    headers
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    headers: HeaderMap,
    Json(payload): Json<CreateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let slug = sakka_content::identifier::slug_from_name(&payload.name);
        if slug.is_empty() {
            return Err(ApiError::bad_request(
                "Name resolves to empty slug after sanitization",
            ));
        }
        validate_new_slug(&slug)?;

        if sakka_db::spaces::exists(&state.pool, &slug).await? {
            return Err(ApiError::conflict(format!(
                "Space '{}' already exists",
                slug
            )));
        }

        if let Some(ref sections) = payload.sections {
            check_sections(sections)?;
        }
        let sections_json = payload.sections.as_ref().and_then(|s| {
            if s.is_empty() {
                None
            } else {
                serde_json::to_string(s).ok()
            }
        });

        check_card_identity(
            payload.card_label.as_deref(),
            payload.accent_color.as_deref(),
        )?;
        check_card_source(
            payload.card_source.as_deref(),
            payload.card_animation.as_deref(),
        )?;

        if let Some(ref cover) = payload.cover
            && !cover.is_empty()
        {
            validate_media_filename(cover)?;
        }
        if let Some(ref cover_video) = payload.cover_video
            && !cover_video.is_empty()
        {
            validate_media_filename(cover_video)?;
        }
        let visibility = payload
            .visibility
            .as_deref()
            .map(str::parse::<SpaceVisibility>)
            .transpose()
            .map_err(ApiError::bad_request)?
            .unwrap_or_default();
        crate::api::access::require_cover_allowed(
            &state,
            &auth_user,
            &slug,
            Some(visibility),
            payload.cover.as_deref(),
        )
        .await?;
        let default_visibility = payload
            .default_visibility
            .as_deref()
            .map(parse_default_visibility)
            .transpose()?
            .flatten();

        let theme = payload.theme.filter(|theme| !theme.is_empty());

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
            visibility,
            default_visibility,
            default_license: payload.default_license,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: payload.cover_video,
            card_label: payload.card_label.and_then(|l| {
                let t = l.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            }),
            accent_color: payload.accent_color.filter(|color| !color.is_empty()),
            card_source: payload.card_source,
            card_animation: payload.card_animation,
        };
        use sakka_db::grant_authority::GrantActor;
        use sakka_db::spaces::authorized_create::BeginSpaceCreate;
        let hash = if auth_user.id == 0 {
            None
        } else {
            Some(
                super::presented_credential_hash(&headers, state.is_https).ok_or_else(|| {
                    ApiError::from_auth(super::auth_core::AuthError::InvalidCredentials)
                })?,
            )
        };
        let actor = match hash.as_deref() {
            Some(presenting_hash) => GrantActor::Personal {
                user_id: auth_user.id,
                presenting_hash,
            },
            None => GrantActor::GlobalToken,
        };
        let mut writer =
            match sakka_db::spaces::authorized_create::begin(&state.pool, actor).await? {
                BeginSpaceCreate::Granted(writer) => writer,
                BeginSpaceCreate::CredentialRevoked => {
                    return Err(ApiError::from_auth(
                        super::auth_core::AuthError::InvalidCredentials,
                    ));
                }
                BeginSpaceCreate::AuthorityRevoked => {
                    return Err(ApiError::forbidden("Administrator permission required"));
                }
            };
        if !writer.insert(&row, auth_user.id, theme.as_deref()).await? {
            return Err(ApiError::conflict(format!(
                "Space '{}' already exists",
                slug
            )));
        }

        let general_dir = state
            .project_dir
            .join("content")
            .join(&slug)
            .join("general");
        operation
            .enlist(writer.record_filesystem_mutation(operation.id()).await?)
            .await?;
        operation.mkdir(&general_dir).await?;
        operation.finish(writer.commit().await).await?;

        state
            .commit_queue
            .commit(format!("Create space {}", slug))
            .await;

        let theme = resolve_space_theme(&state.pool, &row.slug).await;
        let count = sakka_db::categories::count(&state.pool, &row.slug).await?;
        Ok(Json(space_info_from_row(row, theme, count, true)))
    })
    .await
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

pub async fn update_authorized(
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Query(query): Query<SpaceSaveQuery>,
    Json(payload): Json<UpdateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    validate_slug(&space)?;
    crate::api::require_space_admin(&state.pool, &auth_user, &space).await?;
    #[cfg(test)]
    inflight_update_tests::pause_after_auth(&space).await;
    let mutation =
        crate::mutation_store::recovery::acquire(&state.project_dir, &state.pool).await?;
    if let Some(name) = payload
        .backend_name
        .as_deref()
        .filter(|name| !name.is_empty())
    {
        let config = crate::site_config::load(&state.project_dir).await?;
        if !config.media.resolved_backends().contains_key(name) {
            return Err(ApiError::conflict(
                "This storage is no longer configured. Choose another storage location.",
            ));
        }
    }
    let changes_layout = payload.layout.is_some()
        || payload.sections.is_some()
        || payload
            .space_type
            .as_deref()
            .is_some_and(|kind| kind != "blog");
    if let Some(name) = payload.name.as_deref() {
        check_space_name(name).map_err(ApiError::bad_request)?;
    }
    let visibility = payload
        .visibility
        .as_deref()
        .map(str::parse::<SpaceVisibility>)
        .transpose()
        .map_err(ApiError::bad_request)?;
    let default_visibility = payload
        .default_visibility
        .as_deref()
        .map(parse_default_visibility)
        .transpose()?;
    if let Some(sections) = payload.sections.as_deref() {
        check_sections(sections)?;
    }
    let (changed_cover, cover_page_visibility) = if let Some(cover) = payload.cover.as_deref() {
        let stored = sakka_db::spaces::get(&state.pool, &space)
            .await?
            .ok_or_else(|| ApiError::not_found(format!("Space '{}' not found", space)))?;
        (
            (stored.cover.as_deref() != Some(cover)).then_some(cover),
            visibility.or(Some(stored.visibility)),
        )
    } else {
        (None, visibility)
    };
    for filename in [changed_cover, payload.cover_video.as_deref()]
        .into_iter()
        .flatten()
        .filter(|value| !value.is_empty())
    {
        validate_media_filename(filename)?;
    }
    crate::api::access::require_cover_allowed(
        &state,
        &auth_user,
        &space,
        cover_page_visibility,
        changed_cover,
    )
    .await?;
    check_card_identity(
        payload.card_label.as_deref(),
        payload.accent_color.as_deref(),
    )?;
    check_card_source(
        payload.card_source.as_deref(),
        payload.card_animation.as_deref(),
    )?;

    use sakka_db::grant_authority::GrantActor;
    use sakka_db::spaces::authorized_write::{BeginSpaceWrite, ThemeChange};
    let hash = if auth_user.id == 0 {
        None
    } else {
        Some(
            super::presented_credential_hash(&headers, state.is_https).ok_or_else(|| {
                ApiError(
                    axum::http::StatusCode::UNAUTHORIZED,
                    "Credential revoked".into(),
                )
            })?,
        )
    };
    let actor = match hash.as_deref() {
        Some(presenting_hash) => GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash,
        },
        None => GrantActor::GlobalToken,
    };
    let local = crate::api::media::destination::local_storages(&state.project_dir).await;
    let before = crate::builder::change_counters(&state.pool).await;
    let mut writer = match sakka_db::spaces::authorized_write::begin_authorized_write(
        &state.pool,
        actor,
        &space,
    )
    .await?
    {
        BeginSpaceWrite::Granted(writer) => writer,
        BeginSpaceWrite::CredentialRevoked => {
            return Err(ApiError(
                axum::http::StatusCode::UNAUTHORIZED,
                "Credential revoked".into(),
            ));
        }
        BeginSpaceWrite::DeniedPublic => {
            return Err(ApiError::forbidden(
                "Space administrator permission required",
            ));
        }
        BeginSpaceWrite::HiddenOrMissing => {
            return Err(ApiError::not_found(format!("Space '{}' not found", space)));
        }
    };
    if !writer.check_layout_change(changes_layout).await? {
        return Err(ApiError::conflict(
            "This space has a published Portal. Edit its layout in Portal.",
        ));
    }
    let mut row = writer.row().clone();
    let old_git_remote = row.git_remote.clone();
    let mut theme_change = ThemeChange::Unchanged;

    // Apply updates
    if let Some(name) = payload.name {
        row.name = name;
    }
    if let Some(desc) = payload.description {
        row.description = if desc.is_empty() { None } else { Some(desc) };
    }
    if let Some(theme) = payload.theme {
        theme_change = if theme.is_empty() {
            ThemeChange::Clear
        } else {
            ThemeChange::Set(theme)
        };
    }
    if let Some(space_type) = payload.space_type {
        row.space_type = space_type;
    }
    if let Some(layout) = payload.layout {
        row.layout = if layout.is_empty() {
            None
        } else {
            Some(layout)
        };
    }
    if let Some(sections) = payload.sections {
        row.sections_json = if sections.is_empty() {
            None
        } else {
            serde_json::to_string(&sections).ok()
        };
    }
    if let Some(cover) = payload.cover {
        row.cover = if cover.is_empty() { None } else { Some(cover) };
    }
    if let Some(cv) = payload.cover_video {
        row.cover_video = if cv.is_empty() { None } else { Some(cv) };
    }
    if let Some(l) = payload.card_label {
        row.card_label = if l.trim().is_empty() {
            None
        } else {
            Some(l.trim().to_string())
        };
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
    if let Some(vis) = visibility {
        row.visibility = vis;
    }
    if let Some(dv) = default_visibility {
        row.default_visibility = dv;
    }
    if let Some(dl) = payload.default_license {
        row.default_license = if dl.is_empty() { None } else { Some(dl) };
    }
    // A storage the request names stays, also for a space it makes private.
    if let Some(bn) = payload.backend_name {
        row.backend_name = if bn.is_empty() { None } else { Some(bn) };
    } else {
        writer.leave_remote_storage_when_made_private(&mut row, local)?;
    }
    if let Some(gr) = payload.git_remote {
        if gr.is_empty() {
            row.git_remote = None;
        } else {
            if !writer.git_remote_exists(&gr).await? {
                return Err(ApiError::bad_request(format!(
                    "Git remote '{}' does not exist",
                    gr
                )));
            }
            row.git_remote = Some(gr);
        }
    }
    space_files::apply(&query, &mut writer, &row)?;

    // A space made private closes the publication gate in this save; only a
    // build opens it again. The save and the full mirror of a newly set Git
    // remote run in a task the request does not own: a dropped request
    // cannot come between the commit and the build request, or leave a saved
    // remote that never received the space. The build is armed only once the
    // save committed.
    let (queue, pool) = (state.build_queue.clone(), state.pool.clone());
    let (project_dir, slug) = (state.project_dir.clone(), space.clone());
    let actor_id = auth_user.account_id();
    #[cfg(test)]
    let username = auth_user.username.clone();
    let (row, rebuild, private_files) = crate::api::mutation::run_owned(async move {
        let private_files = match writer.save(&row, theme_change, actor_id).await {
            Ok(private_files) => private_files,
            Err(error) => {
                drop(mutation);
                crate::builder::build_if_changed_since(&queue, &pool, before).await;
                return Err(ApiError::from(error));
            }
        };
        let mut rebuild = crate::builder::RebuildOnChange::new(&queue);
        rebuild.changed();
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause("space-update-saved", &username).await;
        match row.git_remote.clone() {
            Some(codename) if row.git_remote != old_git_remote => {
                let _ = tokio::task::spawn_blocking(move || {
                    let _mutation = mutation;
                    #[cfg(test)]
                    inflight_update_tests::record_mirror(&slug);
                    if let Err(e) = sakka_git::full_mirror_space(&project_dir, &codename, &slug) {
                        eprintln!(
                            "Warning: initial mirror for space '{}' to '{}' failed: {}",
                            slug, codename, e
                        );
                    }
                })
                .await;
            }
            _ => drop(mutation),
        }
        Ok((row, rebuild, private_files))
    })
    .await?;

    state
        .commit_queue
        .commit(format!("Update space {}", space))
        .await;

    // A space's theme / type / layout / visibility all change rendered output;
    // rebuild so the edit shows on the site (parity with /theme-assignments,
    // which already rebuilds — the space editor previously did not).
    drop(rebuild);

    let _sources = crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?;
    let theme = resolve_space_theme(&state.pool, &row.slug).await;
    let count = sakka_db::categories::count(&state.pool, &row.slug).await?;
    let mut info = space_info_from_row(row, theme, count, true);
    info.private_files = private_files;
    Ok(Json(info))
}

#[cfg(test)]
pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(payload): Json<UpdateSpace>,
) -> Result<Json<SpaceInfo>, ApiError> {
    let mut headers = HeaderMap::new();
    if auth_user.id != 0 {
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &token, auth_user.id, 3600).await?;
        headers.insert(
            axum::http::header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
    }
    update_authorized(
        headers,
        State(state),
        Extension(auth_user),
        Path(space),
        Query(SpaceSaveQuery::default()),
        Json(payload),
    )
    .await
}

/// `GET /api/spaces/section-types` — the space landing-page section vocabulary
/// for the Portal editor. Static metadata, same shape as the page editor's
/// catalog. Two types: `posts` — a post collection whose arrangement is a
/// `section_style` catalog pick (grid / editorial / a custom authored style) with
/// a `limit` count — and `masthead`, the space identity banner (no fields). The
/// legacy `post_<arr>` arrangement types still render (the engine maps them to the
/// matching built-in style) but are no longer offered here.
///
/// [`section_post_demand`]: sakka_content::content::space::section_post_demand
pub async fn section_types() -> Json<Vec<super::section_types::SectionTypeDef>> {
    Json(section_type_defs())
}

pub(crate) fn section_type_defs() -> Vec<super::section_types::SectionTypeDef> {
    use super::section_types::{FieldDef, SectionTypeDef};

    vec![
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
                    ..Default::default()
                },
                // No default: an absent limit means "all remaining posts".
                FieldDef {
                    name: "limit",
                    label: "Posts to show",
                    field_type: "number",
                    default: None,
                    options: vec![],
                    ..Default::default()
                },
            ],
        },
        SectionTypeDef {
            name: "masthead",
            label: "Masthead",
            fields: vec![],
        },
        SectionTypeDef {
            name: "hero",
            label: "Hero",
            fields: vec![
                FieldDef {
                    name: "hero_style",
                    label: "Hero style",
                    field_type: "hero_style",
                    default: Some(serde_json::json!("focus")),
                    ..Default::default()
                },
                FieldDef {
                    name: "decorator",
                    label: "Decorator",
                    field_type: "hero_decorator",
                    default: Some(serde_json::json!("rune")),
                    ..Default::default()
                },
                FieldDef {
                    name: "source",
                    label: "What the hero features",
                    field_type: "select",
                    default: Some(serde_json::json!("recent")),
                    options: vec!["recent", "picked"],
                    group: Some("Content"),
                    ..Default::default()
                },
                FieldDef {
                    name: "slugs",
                    label: "Picked posts",
                    field_type: "slugs",
                    default: Some(serde_json::json!([])),
                    group: Some("Content"),
                    show_when: Some(super::section_types::ShowWhen {
                        field: "source",
                        eq: serde_json::json!("picked"),
                    }),
                    ..Default::default()
                },
                FieldDef {
                    name: "limit",
                    label: "Items shown",
                    field_type: "number",
                    default: Some(serde_json::json!(5)),
                    group: Some("Content"),
                    ..Default::default()
                },
                FieldDef {
                    name: "top_bar",
                    label: "Site nav rides inside the band",
                    field_type: "boolean",
                    default: Some(serde_json::json!(false)),
                    group: Some("Band"),
                    ..Default::default()
                },
                FieldDef {
                    name: "sidebar_bg",
                    label: "Sidebar backdrop",
                    field_type: "select",
                    default: Some(serde_json::json!("transparent")),
                    options: vec!["transparent", "solid"],
                    group: Some("Band"),
                    control: Some("segmented"),
                    ..Default::default()
                },
                FieldDef {
                    name: "hero_image",
                    label: "Image",
                    field_type: "image",
                    default: None,
                    group: Some("Mascot"),
                    collapsible: true,
                    hint: Some("A character or emblem pinned to the hero band."),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_size",
                    label: "Size",
                    field_type: "select",
                    default: Some(serde_json::json!("lg")),
                    options: vec!["sm", "md", "lg", "xl"],
                    group: Some("Mascot"),
                    collapsible: true,
                    control: Some("segmented"),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_layer",
                    label: "Layer",
                    field_type: "select",
                    default: Some(serde_json::json!("behind")),
                    options: vec!["behind", "front"],
                    group: Some("Mascot"),
                    collapsible: true,
                    control: Some("segmented"),
                    hint: Some(
                        "Behind: peeks out from under the hero content. In front: overlaps it.",
                    ),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_anchor",
                    label: "Anchor",
                    field_type: "select",
                    default: Some(serde_json::json!("bottom-right")),
                    options: vec!["bottom-right", "bottom-left", "right", "bottom-center"],
                    group: Some("Mascot"),
                    collapsible: true,
                    control: Some("segmented"),
                    ..Default::default()
                },
                FieldDef {
                    name: "mascot_flip",
                    label: "Mirror horizontally",
                    field_type: "boolean",
                    default: Some(serde_json::json!(false)),
                    group: Some("Mascot"),
                    collapsible: true,
                    ..Default::default()
                },
            ],
        },
    ]
}

#[cfg(test)]
mod accent_tests;
#[cfg(test)]
mod inflight_create_tests;
#[cfg(test)]
mod inflight_update_tests;
#[cfg(test)]
mod name_tests;
#[cfg(test)]
mod private_link_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod visibility_tests;
