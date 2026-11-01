//! Move category posts with their identities and roll back failed source moves.
use crate::api::categories::*;
use std::{
    collections::HashSet,
    path::{Path as FsPath, PathBuf},
};

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<DeleteCategoryPayload>,
) -> Result<Json<CategoryDeleteResponse>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&slug)?;
    if slug == "general" {
        return Err(ApiError::bad_request(
            "The 'general' category cannot be deleted",
        ));
    }
    crate::api::require_space_write(&state.pool, &auth_user, &space).await?;
    if !sakka_db::categories::exists(&state.pool, &space, &slug).await? {
        return Err(ApiError::not_found("Category not found"));
    }
    let target_space = payload.target_space.as_deref().unwrap_or(&space);
    let target_category = payload.target_category.as_deref().unwrap_or("general");
    validate_slug(target_space)?;
    validate_slug(target_category)?;
    if target_space == space && target_category == slug {
        return Err(ApiError::bad_request("Choose another target category"));
    }
    let selected: HashSet<_> = payload.selected_posts.iter().map(String::as_str).collect();
    for value in &selected {
        validate_slug(value)?;
    }
    if !selected.is_empty() {
        crate::api::require_space_write(&state.pool, &auth_user, target_space).await?;
        if !sakka_db::categories::exists(&state.pool, target_space, target_category).await? {
            return Err(ApiError::not_found("Target category not found"));
        }
    }
    let mut tx = crate::api::begin_content_write_for_spaces(
        &state.pool,
        &headers,
        state.is_https,
        &auth_user,
        &space,
        (!selected.is_empty()).then_some(target_space),
        None,
    )
    .await?;
    if sakka_db::categories::get_in(&mut tx, &space, &slug)
        .await?
        .is_none()
    {
        return Err(ApiError::not_found("Category not found"));
    }
    let moves_to_private_space = if selected.is_empty() || target_space == space {
        false
    } else {
        sakka_db::spaces::get_in(&mut tx, target_space)
            .await?
            .is_some_and(|row| !row.visibility.is_readable_without_role())
    };
    if !selected.is_empty()
        && sakka_db::categories::get_in(&mut tx, target_space, target_category)
            .await?
            .is_none()
    {
        return Err(ApiError::not_found("Target category not found"));
    }
    let (general, mut created_general) =
        ensure_general_in(&mut tx, &state.project_dir, &space).await?;
    let source = state.project_dir.join("content").join(&space).join(&slug);
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut moved_to_target = 0;
    let mut moved_to_general = 0;
    let mut loses_public_readability = false;
    let config = source.join("_category.toml");
    let config_bytes = if config.is_file() {
        Some(std::fs::read(&config)?)
    } else {
        None
    };
    if source.exists() {
        for entry in std::fs::read_dir(&source)? {
            let entry = entry?;
            let path = entry.path();
            if path == config {
                continue;
            }
            if !entry.file_type()?.is_file()
                || path.extension().and_then(|e| e.to_str()) != Some("typ")
            {
                return Err(ApiError::conflict(
                    "Move non-post files out of the category before deleting it",
                ));
            }
            let post_slug = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| ApiError::bad_request("Invalid post filename"))?;
            validate_slug(post_slug)?;
            let chosen = selected.contains(post_slug);
            let (destination_space, destination_category, directory) = if chosen {
                (
                    target_space,
                    target_category,
                    state
                        .project_dir
                        .join("content")
                        .join(target_space)
                        .join(target_category),
                )
            } else {
                (space.as_str(), "general", general.clone())
            };
            let destination = directory.join(format!("{post_slug}.typ"));
            if destination.exists() {
                return Err(ApiError::conflict(format!(
                    "Post '{post_slug}' already exists in target category"
                )));
            }
            let raw = std::fs::read_to_string(&path)?;
            let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
            loses_public_readability |= chosen
                && moves_to_private_space
                && !fm.draft
                && fm.visibility.is_readable_without_grant()
                && !sakka_content::content::graph::is_future_publish_at(&fm);
            let old = sakka_db::posts::row_from_fm(&space, &slug, post_slug, &fm, &path, None);
            sakka_db::posts::upsert_in(&mut tx, &old).await?;
            let new = sakka_db::posts::PostRow {
                space: destination_space.into(),
                category: destination_category.into(),
                ..old
            };
            sakka_db::posts::relocate_in(&mut tx, &space, &slug, post_slug, &new).await?;
            moves.push((path, destination));
            if chosen {
                moved_to_target += 1;
            } else {
                moved_to_general += 1;
            }
        }
    }
    sakka_db::categories::delete_in(&mut tx, &space, &slug).await?;
    if loses_public_readability {
        sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
    }
    let mut applied = 0;
    let file_result = (|| -> std::io::Result<()> {
        for (old, new) in &moves {
            std::fs::rename(old, new)?;
            applied += 1;
        }
        if config_bytes.is_some() {
            std::fs::remove_file(&config)?;
        }
        if source.exists() {
            std::fs::remove_dir(&source)?;
        }
        Ok(())
    })();
    if let Err(error) = file_result {
        rollback(&source, &config, config_bytes.as_deref(), &moves[..applied]).map_err(|undo| {
            ApiError::internal_logged(
                "Could not delete the category. The changes may be incomplete. Check the server log for details.", format!(
                "Category deletion failed: {error}; restoration failed: {undo}"
            ))
        })?;
        return Err(error.into());
    }
    if let Err(error) = tx.commit().await {
        rollback(&source, &config, config_bytes.as_deref(), &moves).map_err(|undo| {
            ApiError::internal_logged(
                "Could not delete the category. The changes may be incomplete. Check the server log for details.", format!(
                "Category commit failed: {error}; restoration failed: {undo}"
            ))
        })?;
        return Err(error.into());
    }
    created_general.disarm();
    crate::api::commit_for_space(
        &state,
        &space,
        vec![],
        format!("Delete category {space}/{slug}"),
    )
    .await;
    if target_space != space && moved_to_target > 0 {
        crate::api::commit_for_space(
            &state,
            target_space,
            vec![],
            format!("Move posts from {space}/{slug}"),
        )
        .await;
    }
    state.build_queue.build_background();
    let _ = sakka_db::audit::log(
        &state.pool,
        Some(auth_user.id),
        sakka_db::audit::actions::CATEGORY_DELETE,
        Some("category"),
        Some(&format!("{space}/{slug}")),
        None,
        None,
    )
    .await;
    Ok(Json(CategoryDeleteResponse {
        deleted: slug,
        moved_to_target,
        moved_to_general,
    }))
}

struct CreatedGeneralDir {
    paths: Vec<PathBuf>,
}

impl CreatedGeneralDir {
    fn disarm(&mut self) {
        self.paths.clear();
    }
}

impl Drop for CreatedGeneralDir {
    fn drop(&mut self) {
        for path in self.paths.iter().rev() {
            if let Err(error) = std::fs::remove_dir(path) {
                tracing::warn!(path = %path.display(), %error, "could not remove new empty general directory");
            }
        }
    }
}

async fn ensure_general_in(
    tx: &mut sakka_db::Transaction<'_>,
    project_dir: &FsPath,
    space: &str,
) -> Result<(PathBuf, CreatedGeneralDir), ApiError> {
    if sakka_db::categories::get_in(tx, space, "general")
        .await?
        .is_none()
    {
        sakka_db::categories::insert_in(
            &mut **tx,
            &CategoryRow {
                space: space.into(),
                slug: "general".into(),
                name: "General".into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await?;
    }
    let space_dir = project_dir.join("content").join(space);
    let general = space_dir.join("general");
    let mut created = CreatedGeneralDir { paths: Vec::new() };
    if !space_dir.exists() {
        std::fs::create_dir_all(&space_dir)?;
        created.paths.push(space_dir);
    }
    if !general.exists() {
        std::fs::create_dir(&general)?;
        created.paths.push(general.clone());
    }
    Ok((general, created))
}

fn rollback(
    source: &std::path::Path,
    config: &std::path::Path,
    bytes: Option<&[u8]>,
    moves: &[(PathBuf, PathBuf)],
) -> std::io::Result<()> {
    std::fs::create_dir_all(source)?;
    if let Some(bytes) = bytes
        && !config.exists()
    {
        std::fs::write(config, bytes)?;
    }
    for (old, new) in moves.iter().rev() {
        std::fs::rename(new, old)?;
    }
    Ok(())
}
