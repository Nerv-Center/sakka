use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::api::post_documents::errors::request_awaited_build;
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;
use sakka_content::content::frontmatter::parse_frontmatter;
use sakka_content::identifier::{repaired_slug, valid_address_part};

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
            deleted_at: sakka_content::dates::utc_seconds_z(entry.deleted_at).unwrap_or_default(),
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

                let Ok(raw) = std::fs::read_to_string(&file_path) else {
                    continue;
                };
                let Ok((fm, _)) = parse_frontmatter(&raw) else {
                    continue;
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

/// The commit message for a restore, naming the address the post was
/// trashed from and, when restore repaired its slug, the one it is restored
/// to.
fn restore_commit_message(space: &str, category: &str, slug: &str, restored: &str) -> String {
    if slug == restored {
        format!("Restore {space}/{category}/{slug}")
    } else {
        format!("Restore {space}/{category}/{slug} as {space}/{category}/{restored}")
    }
}

/// Restore a trashed post back to content/.
pub async fn restore(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<TrashedPost>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        let mut write = authority.begin_content(&state).await?;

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

        // A slug that alone keeps the post out of the build is repaired, so the
        // post comes back with a page.
        let restored_slug = if valid_address_part(&space) && valid_address_part(&category) {
            repaired_slug(&slug).filter(|_| !valid_address_part(&slug))
        } else {
            None
        }
        .unwrap_or_else(|| slug.clone());
        let occupied = || {
            ApiError::conflict(format!(
                "A post already exists at {}/{}/{}",
                space, category, restored_slug
            ))
        };
        let target_path = target_cat_dir.join(format!("{}.typ", restored_slug));
        if target_path.exists() {
            return Err(occupied());
        }

        // Read, strip deleted_at, write to content/
        let raw = tokio::fs::read_to_string(&trash_path).await?;
        let (mut fm, body) = parse_frontmatter(&raw)?;
        fm.deleted_at = None;
        let was_draft = fm.draft;
        // A post the site build still leaves out comes back as a draft, so it
        // is not listed as published while it has no page.
        if sakka_content::identifier::check_address(&space, &category, &restored_slug).is_err() {
            fm.draft = true;
        }

        let content = fm
            .serialize_with_body(&body)
            .map_err(|e| anyhow::anyhow!(e))?;
        sakka_db::posts::restore_authorized(
            &mut write,
            &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &trash_path, None),
            was_draft,
        )
        .await?;
        if restored_slug != slug {
            let row = sakka_db::posts::row_from_fm(
                &space,
                &category,
                &restored_slug,
                &fm,
                &target_path,
                None,
            );
            if let Err(error) =
                sakka_db::posts::relocate_authorized(&mut write, &space, &category, &slug, &row)
                    .await
            {
                return Err(
                    match error.downcast::<sakka_db::post_documents::DocumentError>() {
                        Ok(sakka_db::post_documents::DocumentError::AddressInUse) => occupied(),
                        Ok(error) => ApiError::from(anyhow::Error::new(error)),
                        Err(error) => ApiError::from(error),
                    },
                );
            }
            write
                .audit(
                    sakka_db::audit::actions::POST_UPDATE,
                    Some("post"),
                    Some(&format!("{space}/{category}/{restored_slug}")),
                    Some(&format!("Restored from {space}/{category}/{slug}")),
                )
                .await?;
        }
        operation
            .enlist(write.record_filesystem_mutation(operation.id()).await?)
            .await?;
        operation.move_path(&trash_path, &target_path).await?;
        operation.write(&target_path, content.as_bytes()).await?;
        sakka_db::posts::update_file_mtime_authorized(
            &mut write,
            &space,
            &category,
            &restored_slug,
            sakka_db::posts::file_mtime_ms(&target_path)?,
        )
        .await?;
        let trash_root = state.project_dir.join(".trash");
        clean_empty_parents(&operation, &trash_root, &trash_path).await?;
        operation.finish(write.commit().await).await?;

        let rel = format!("content/{}/{}/{}.typ", space, category, restored_slug);
        super::commit_for_space(
            &state,
            &space,
            vec![rel],
            restore_commit_message(&space, &category, &slug, &restored_slug),
        )
        .await;

        state.build_queue.build_background();

        Ok(Json(TrashedPost {
            slug: restored_slug,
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
    authority: WriteAuthority,
    Path((space, category, slug)): Path<(String, String, String)>,
    Query(query): Query<DestroyQuery>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    let (post, revision) = match (query.managed_post_id, query.revision) {
        (Some(post), Some(revision)) => (post, revision),
        (None, None) => {
            return destroy(State(state), authority, Path((space, category, slug))).await;
        }
        _ => {
            return Err(ApiError::bad_request(
                "Managed Trash identity and revision are both required",
            ));
        }
    };
    let auth_user = authority.user();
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
    let purged = sakka_db::post_documents::purge_retained_document(
        &state.pool,
        sakka_db::grant_authority::GrantActor::Personal {
            user_id: auth_user.id,
            presenting_hash: &presented,
        },
        &post,
        &revision,
    )
    .await
    .map_err(|error| {
        request_awaited_build(&state.build_queue, &error);
        managed_trash_error(error)
    })?;
    let project_dir = state.project_dir.clone();
    tokio::task::spawn_blocking(move || {
        for location in locations {
            let space = location.space.as_str();
            let category = location.category.as_str();
            let slug = location.slug.as_str();
            let path = match crate::builder::publications::post_exports::checked_path(
                &project_dir, &location, false,
            ) {
                Ok(path) => path,
                Err(error) => {
                    tracing::warn!(space, category, slug, %error, "Permanent delete could not check the source path");
                    continue;
                }
            };
            let raw = match std::fs::read_to_string(&path) {
                Ok(raw) => raw,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    tracing::warn!(space, category, slug, %error, "Permanent delete could not read the source file");
                    continue;
                }
            };
            if purged.known_hashes.contains(&sakka_db::post_documents::source_hash(&raw)) {
                if let Err(error) = std::fs::remove_file(&path) {
                    tracing::warn!(space, category, slug, %error, "Permanent delete could not remove the source file");
                }
            } else {
                tracing::warn!(space, category, slug, "Permanent delete kept a file with text this post never had");
            }
        }
    })
    .await?;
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
        DocumentError::PublishingInProgress => {
            ApiError::conflict("Publication work must finish before purge")
        }
        other => ApiError::service_unavailable(other),
    }
}

/// Permanently delete a legacy filesystem trash row.
pub async fn destroy(
    State(state): State<Arc<AppState>>,
    authority: WriteAuthority,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<DeletedName>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        let mut write = authority.begin_content(&state).await?;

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

        sakka_db::posts::forget_trashed_authorized(&mut write, &space, &category, &slug).await?;
        operation
            .enlist(write.record_filesystem_mutation(operation.id()).await?)
            .await?;
        operation.remove(&trash_path).await?;
        let trash_root = state.project_dir.join(".trash");
        clean_empty_parents(&operation, &trash_root, &trash_path).await?;
        operation.finish(write.commit().await).await?;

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
async fn clean_empty_parents(
    operation: &crate::api::mutation::Operation,
    root: &std::path::Path,
    file: &std::path::Path,
) -> Result<(), ApiError> {
    let mut dir = file.parent();
    while let Some(path) = dir {
        if path == root {
            break;
        }
        let mut entries = tokio::fs::read_dir(path).await?;
        if entries.next_entry().await?.is_some() {
            break;
        }
        operation.remove_empty_dir(path).await?;
        dir = path.parent();
    }
    Ok(())
}

#[cfg(test)]
mod tests;
