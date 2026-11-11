use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_content::content::frontmatter::parse_frontmatter;

use super::post_documents::PrivateJson;
use super::responses::DeletedName;
use super::{ApiError, validate_slug};

#[derive(Serialize, schemars::JsonSchema)]
pub struct TrashedPost {
    pub slug: String,
    pub title: String,
    pub date: String,
    pub tags: Vec<String>,
    pub summary: Option<String>,
    pub draft: bool,
    pub space: String,
    pub category: String,
    pub deleted_at: String,
    #[serde(rename = "managedPostId", skip_serializing_if = "Option::is_none")]
    pub managed_post_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
}

/// List retained managed documents and legacy .trash/ files.
///
/// The route retains its existing Admin gate. Both sources are further scoped
/// to the actor's current space write permission.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<PrivateJson<Vec<TrashedPost>>, ApiError> {
    let trash_dir = state.project_dir.join(".trash");
    let retained = sakka_db::post_documents::list_retained_documents(
        &state.pool,
        &sakka_db::post_documents::DocumentReader::new(auth_user.id),
    )
    .await
    .map_err(|_| ApiError::service_unavailable("Retained Trash is unavailable"))?;
    let mut entries: Vec<TrashedPost> = retained
        .into_iter()
        .map(|entry| TrashedPost {
            slug: entry.location.slug,
            title: entry.metadata.title,
            date: entry.metadata.date,
            tags: entry.metadata.tags,
            summary: Some(entry.metadata.summary),
            draft: entry.metadata.draft,
            space: entry.location.space,
            category: entry.location.category,
            deleted_at: chrono::DateTime::from_timestamp(entry.deleted_at, 0)
                .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                .unwrap_or_default(),
            managed_post_id: Some(entry.post_id),
            revision: Some(entry.revision),
        })
        .collect();

    if !trash_dir.exists() {
        return Ok(PrivateJson(entries));
    }

    let allowed_spaces: std::collections::HashSet<String> =
        sakka_db::permissions::list_for_user(&state.pool, auth_user.id)
            .await?
            .into_iter()
            .filter(|p| sakka_db::permissions::is_write_role(&p.role))
            .map(|p| p.space_slug)
            .collect();

    entries.extend(
        tokio::task::spawn_blocking(move || legacy_trash(&trash_dir, &allowed_spaces)).await??,
    );

    // Sort by deleted_at descending (most recent first)
    entries.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));

    Ok(PrivateJson(entries))
}

/// Legacy filesystem Trash rows in spaces the caller may write.
fn legacy_trash(
    trash_dir: &std::path::Path,
    allowed_spaces: &std::collections::HashSet<String>,
) -> std::io::Result<Vec<TrashedPost>> {
    let mut legacy = Vec::new();
    for sp_entry in std::fs::read_dir(trash_dir)? {
        let sp_entry = sp_entry?;
        let sp_path = sp_entry.path();
        if !sp_path.is_dir() {
            continue;
        }
        let space = sp_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        if !allowed_spaces.contains(&space) {
            continue;
        }

        for cat_entry in std::fs::read_dir(&sp_path)? {
            let cat_entry = cat_entry?;
            let cat_path = cat_entry.path();
            if !cat_path.is_dir() {
                continue;
            }
            let category = cat_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();

            for file_entry in std::fs::read_dir(&cat_path)? {
                let file_entry = file_entry?;
                let file_path = file_entry.path();
                if file_path.extension().and_then(|e| e.to_str()) != Some("typ") {
                    continue;
                }
                let slug = file_path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();

                let raw = match std::fs::read_to_string(&file_path) {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let (fm, _) = match parse_frontmatter(&raw) {
                    Ok(r) => r,
                    Err(_) => continue,
                };

                legacy.push(TrashedPost {
                    slug,
                    title: fm.title,
                    date: fm.date,
                    tags: fm.tags,
                    summary: fm.summary,
                    draft: fm.draft,
                    space: space.clone(),
                    category: category.clone(),
                    deleted_at: fm.deleted_at.unwrap_or_default(),
                    managed_post_id: None,
                    revision: None,
                });
            }
        }
    }

    Ok(legacy)
}

/// Hold current instance administrator authority through a Trash mutation.
async fn begin_admin_trash_write<'a>(
    state: &'a AppState,
    auth_user: &AuthUser,
    headers: &HeaderMap,
) -> Result<sakka_db::Transaction<'a>, ApiError> {
    use sakka_db::content_authority::BeginAdminContentWrite;
    use sakka_db::grant_authority::GrantActor;

    let presenting_hash = super::presented_credential_hash(headers, state.is_https);
    let actor = if auth_user.id == 0 {
        GrantActor::GlobalToken
    } else {
        let hash = presenting_hash
            .as_deref()
            .ok_or_else(|| ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials))?;
        GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: hash,
        }
    };
    match sakka_db::content_authority::begin_admin(&state.pool, actor).await? {
        BeginAdminContentWrite::Granted(tx) => Ok(tx),
        BeginAdminContentWrite::CredentialRevoked => Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Credential revoked".into(),
        )),
        BeginAdminContentWrite::AuthorityRevoked => {
            Err(ApiError::forbidden("Administrator permission required"))
        }
    }
}

/// Restore a trashed post back to content/.
pub async fn restore(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<Json<TrashedPost>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        let mut tx = begin_admin_trash_write(&state, &auth_user, &headers).await?;

        let trash_path = state
            .project_dir
            .join(".trash")
            .join(&space)
            .join(&category)
            .join(format!("{}.typ", slug));

        if !trash_path.exists() {
            return Err(ApiError::not_found(format!(
                "Trashed post not found: {}/{}/{}",
                space, category, slug
            )));
        }

        // Check target category directory exists
        let target_cat_dir = state
            .project_dir
            .join("content")
            .join(&space)
            .join(&category);
        if !target_cat_dir.exists() {
            return Err(ApiError::conflict(format!(
                "Target category no longer exists: {}/{}",
                space, category
            )));
        }

        let target_path = target_cat_dir.join(format!("{}.typ", slug));
        if target_path.exists() {
            return Err(ApiError::conflict(format!(
                "A post already exists at {}/{}/{}",
                space, category, slug
            )));
        }

        // Read, strip deleted_at, write to content/
        let raw = tokio::fs::read_to_string(&trash_path).await?;
        let (mut fm, body) = parse_frontmatter(&raw)?;
        fm.deleted_at = None;

        let content = fm
            .serialize_with_body(&body)
            .map_err(|e| anyhow::anyhow!(e))?;
        sakka_db::posts::restore_in(
            &mut tx,
            &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &trash_path, None),
        )
        .await?;
        // The restored source and the Trash removal stay one step, so a dropped
        // request cannot leave the post in both places.
        tokio::task::spawn_blocking({
            let (trash_path, target_path) = (trash_path.clone(), target_path.clone());
            move || {
                crate::api::posts::write_new_source(&target_path, content.as_bytes())?;
                if let Err(error) = std::fs::remove_file(&trash_path) {
                    std::fs::remove_file(&target_path).map_err(|undo| {
                        ApiError::internal_logged("Could not restore the post. The changes may be incomplete. Check the server log for details.", format!("Restore failed: {error}; cleanup failed: {undo}"))
                    })?;
                    return Err(error.into());
                }
                Ok::<_, ApiError>(())
            }
        })
        .await??;
        if let Err(error) = tx.commit().await {
            let failure = error.to_string();
            tokio::task::spawn_blocking(move || {
                crate::api::posts::write_new_source(&trash_path, raw.as_bytes()).map_err(|undo| {
                    ApiError::internal_logged("Could not restore the post. The changes may be incomplete. Check the server log for details.", format!(
                        "Restore commit failed: {failure}; trash restoration failed: {undo:?}"
                    ))
                })?;
                std::fs::remove_file(&target_path).map_err(|undo| {
                    ApiError::internal_logged("Could not restore the post. The changes may be incomplete. Check the server log for details.", format!(
                        "Restore commit failed: {failure}; cleanup failed: {undo}"
                    ))
                })
            })
            .await??;
            return Err(error.into());
        }
        let trash_root = state.project_dir.join(".trash");
        tokio::task::spawn_blocking(move || clean_empty_parents(&trash_root, &trash_path)).await?;

        let rel = format!("content/{}/{}/{}.typ", space, category, slug);
        super::commit_for_space(
            &state,
            &space,
            vec![rel],
            format!("Restore {}/{}/{}", space, category, slug),
        )
        .await;

        state.build_queue.build_background();

        Ok(Json(TrashedPost {
            slug,
            title: fm.title,
            date: fm.date,
            tags: fm.tags,
            summary: fm.summary,
            draft: fm.draft,
            space,
            category,
            deleted_at: String::new(),
            managed_post_id: None,
            revision: None,
        }))
    })
    .await
}

/// Permanently delete a trashed post.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DestroyQuery {
    managed_post_id: Option<String>,
    revision: Option<String>,
}

/// Dispatch an existing Trash row by its durable identity when available.
pub async fn destroy_route(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    Query(query): Query<DestroyQuery>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    let (post, revision) = match (query.managed_post_id, query.revision) {
        (Some(post), Some(revision)) => (post, revision),
        (None, None) => {
            return destroy(
                State(state),
                Extension(auth_user),
                Path((space, category, slug)),
                headers,
            )
            .await;
        }
        _ => {
            return Err(ApiError::bad_request(
                "Managed Trash identity and revision are both required",
            ));
        }
    };
    let current = sakka_db::users::find_by_id(&state.pool, auth_user.id)
        .await?
        .ok_or_else(|| ApiError::forbidden("Admin access required"))?;
    if current.role != "admin" {
        return Err(ApiError::forbidden("Admin access required"));
    }
    let presented = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials))?;
    let reader = sakka_db::post_documents::DocumentReader::new(auth_user.id);
    let current = sakka_db::post_documents::get_retained_document(&state.pool, &reader, &post)
        .await
        .map_err(managed_trash_error)?;
    if current.location.space != space
        || current.location.category != category
        || current.location.slug != slug
    {
        return Err(ApiError::conflict(
            "Trash row no longer matches this document",
        ));
    }
    let locations =
        sakka_db::post_documents::retained_source_locations(&state.pool, &reader, &post)
            .await
            .map_err(managed_trash_error)?;
    for location in &locations {
        validate_slug(&location.space)?;
        validate_slug(&location.category)?;
        validate_slug(&location.slug)?;
    }
    let project_dir = state.project_dir.clone();
    tokio::task::spawn_blocking(move || {
        for location in locations {
            for root in ["content", ".trash"] {
                let path = project_dir
                    .join(root)
                    .join(&location.space)
                    .join(&location.category)
                    .join(format!("{}.typ", location.slug));
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => {
                        return Err(ApiError::conflict(format!(
                            "External source still exists at {}/{}/{}",
                            location.space, location.category, location.slug
                        )));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => {
                        return Err(ApiError::service_unavailable(
                            "Cannot verify source absence",
                        ));
                    }
                }
            }
        }
        Ok(())
    })
    .await??;
    sakka_db::post_documents::purge_retained_document(
        &state.pool,
        sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: &presented,
        },
        &post,
        &revision,
    )
    .await
    .map_err(managed_trash_error)?;
    Ok(Json(DeletedName { deleted: slug }))
}

fn managed_trash_error(error: sakka_db::post_documents::DocumentError) -> ApiError {
    use sakka_db::post_documents::DocumentError;
    match error {
        DocumentError::CredentialRevoked => {
            ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials)
        }
        DocumentError::Denied => ApiError::forbidden("Document access denied"),
        DocumentError::Missing => ApiError::not_found("Retained document not found"),
        DocumentError::Invalid(reason) => ApiError::conflict(reason),
        DocumentError::Conflict => ApiError::conflict("Retained document changed"),
        other => ApiError::service_unavailable(other),
    }
}

/// Permanently delete a legacy filesystem trash row.
pub async fn destroy(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        let mut tx = begin_admin_trash_write(&state, &auth_user, &headers).await?;

        let trash_path = state
            .project_dir
            .join(".trash")
            .join(&space)
            .join(&category)
            .join(format!("{}.typ", slug));

        if !trash_path.exists() {
            return Err(ApiError::not_found(format!(
                "Trashed post not found: {}/{}/{}",
                space, category, slug
            )));
        }

        let raw = tokio::fs::read(&trash_path).await?;
        sakka_db::posts::forget_trashed_in(&mut tx, &space, &category, &slug).await?;
        tokio::fs::remove_file(&trash_path).await?;
        if let Err(error) = tx.commit().await {
            let failure = error.to_string();
            tokio::task::spawn_blocking(move || {
                crate::api::posts::write_new_source(&trash_path, &raw).map_err(|undo| {
                    ApiError::internal_logged("Could not delete the post permanently. The changes may be incomplete. Check the server log for details.", format!(
                        "Purge commit failed: {failure}; trash restoration failed: {undo:?}"
                    ))
                })
            })
            .await??;
            return Err(error.into());
        }
        let trash_root = state.project_dir.join(".trash");
        tokio::task::spawn_blocking(move || clean_empty_parents(&trash_root, &trash_path)).await?;

        let rel = format!("content/{}/{}/{}.typ", space, category, slug);
        super::commit_for_space(
            &state,
            &space,
            vec![rel],
            format!("Permanently delete {}/{}/{}", space, category, slug),
        )
        .await;

        Ok(Json(DeletedName { deleted: slug }))
    })
    .await
}

/// Remove empty parent directories up to (but not including) the root.
fn clean_empty_parents(root: &std::path::Path, file: &std::path::Path) {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d == root {
            break;
        }
        if std::fs::read_dir(d)
            .map(|mut r| r.next().is_none())
            .unwrap_or(true)
        {
            let _ = std::fs::remove_dir(d);
        } else {
            break;
        }
        dir = d.parent();
    }
}

#[cfg(test)]
mod tests;
