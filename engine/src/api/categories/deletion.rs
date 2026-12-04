//! Relocate category posts and generated directories under one recovery owner.
use crate::api::categories::*;
use sakka_db::post_documents::{DocumentError, PostLocation};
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
    crate::api::mutation::run(state.clone(), move |operation| async move {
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
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        let general = ensure_general_in(&mut tx, &state.project_dir, &space, &operation).await?;
        let source = state.project_dir.join("content").join(&space).join(&slug);
        let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut moved_to_target = 0;
        let mut moved_to_general = 0;
        let mut loses_public_readability = false;
        let config = source.join("_category.toml");
        // Preflight paths before changing rows, then read each source on the blocking pool.
        let scan = tokio::task::spawn_blocking({
            let (source, config, general) = (source.clone(), config.clone(), general.clone());
            let selected: HashSet<String> = selected.iter().map(|slug| slug.to_string()).collect();
            let target = state
                .project_dir
                .join("content")
                .join(target_space)
                .join(target_category);
            move || scan_category(&source, &config, &selected, &target, &general)
        })
        .await??;
        let config_bytes = scan.config_bytes;
        let scanned: HashSet<String> = scan.posts.iter().map(|post| post.slug.clone()).collect();
        let mut posts = observe_posts(scan.posts);
        loop {
            let (post, remaining) =
                tokio::task::spawn_blocking(move || (posts.next(), posts)).await?;
            posts = remaining;
            let Some(post) = post else { break };
            let (post, fm) = post?;
            let (destination_space, destination_category) = if post.chosen {
                (target_space, target_category)
            } else {
                (space.as_str(), "general")
            };
            loses_public_readability |= post.chosen
                && moves_to_private_space
                && !fm.draft
                && fm.visibility.is_readable_without_grant()
                && !sakka_content::content::publish_at::hidden_by_publish_at(fm.publish_at.as_deref());
            let old =
                sakka_db::posts::row_from_fm(&space, &slug, &post.slug, &fm, &post.path, None);
            if sakka_db::posts::managed_at_in(&mut tx, &space, &slug, &post.slug).await?.is_some() {
                let from = PostLocation { space: space.clone(), category: slug.clone(), slug: post.slug.clone() };
                if sakka_db::posts::read_move_file_state_in(&mut tx, &from).await?.is_none() {
                    return Err(ApiError::conflict(format!("Move or remove '{}.typ' before deleting this category", post.slug)));
                }
                if destination_space != space {
                    return Err(ApiError::conflict(format!("Post '{}' cannot move to another space", post.slug)));
                }
            } else {
                sakka_db::posts::upsert_in(&mut tx, &old).await?;
            }
            let new = sakka_db::posts::PostRow {
                space: destination_space.into(),
                category: destination_category.into(),
                ..old
            };
            sakka_db::posts::relocate_in(&mut tx, &space, &slug, &post.slug, &new).await
                .map_err(|error| relocate_error(error, &post.slug))?;
            moves.push((post.path, post.destination));
            if post.chosen {
                moved_to_target += 1;
            } else {
                moved_to_general += 1;
            }
        }
        let active = sakka_db::posts::active_heads_in_category_in(&mut tx, &space, &slug).await?;
        for post in active.into_iter().filter(|post| !scanned.contains(post)) {
            let chosen = selected.contains(post.as_str());
            let (destination_space, destination_category) = if chosen {
                (target_space, target_category)
            } else {
                (space.as_str(), "general")
            };
            if destination_space != space {
                return Err(ApiError::conflict(format!("Post '{post}' cannot move to another space")));
            }
            let from = PostLocation { space: space.clone(), category: slug.clone(), slug: post.clone() };
            let mut row = sakka_db::posts::read_move_row_in(&mut tx, &from).await?;
            row.space = destination_space.into();
            row.category = destination_category.into();
            if state.project_dir.join("content").join(destination_space).join(destination_category)
                .join(format!("{post}.typ")).exists() {
                return Err(ApiError::conflict(format!("Post '{post}' already exists in target category")));
            }
            sakka_db::posts::relocate_in(&mut tx, &space, &slug, &post, &row).await
                .map_err(|error| relocate_error(error, &post))?;
            if chosen { moved_to_target += 1; } else { moved_to_general += 1; }
        }
        sakka_db::posts::carry_category_records_in(&mut tx, &space, &slug, "general").await
            .map_err(|error| match error {
                DocumentError::PublishingInProgress => ApiError::conflict("A post in this category is being published. Try again in a moment."),
                DocumentError::AddressInUse => ApiError::conflict("A post in Trash has the same address as a post in general. Delete it permanently from Trash first."),
                error => ApiError::from(anyhow::Error::new(error)),
            })?;
        sakka_db::categories::delete_in(&mut tx, &space, &slug).await?;
        sakka_db::audit::log_in(
            &mut tx,
            auth_user.account_id(),
            sakka_db::audit::actions::CATEGORY_DELETE,
            Some("category"),
            Some(&format!("{space}/{slug}")),
            None,
            None,
        )
        .await?;
        if loses_public_readability {
            sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
        }
        for (old, new) in &moves {
            operation.move_path(old, new).await?;
        }
        if config_bytes.is_some() {
            operation.remove(&config).await?;
        }
        if source.exists() {
            operation.remove_empty_dir(&source).await?;
        }
        operation.finish(tx.commit().await).await?;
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
        Ok(Json(CategoryDeleteResponse {
            deleted: slug,
            moved_to_target,
            moved_to_general,
        }))
    })
    .await
}

fn relocate_error(error: anyhow::Error, slug: &str) -> ApiError {
    match error.downcast::<DocumentError>() {
        Ok(DocumentError::PublishingInProgress) => {
            ApiError::conflict("A post in this category is being published. Try again in a moment.")
        }
        Ok(DocumentError::AddressInUse) => {
            ApiError::conflict(format!("Post '{slug}' already exists in target category"))
        }
        Ok(error) => ApiError::from(anyhow::Error::new(error)),
        Err(error) => ApiError::from(error),
    }
}

/// The category's legacy paths, checked before any of its rows change.
struct CategoryScan {
    config_bytes: Option<Vec<u8>>,
    posts: Vec<ScannedPost>,
}

struct ScannedPost {
    path: PathBuf,
    slug: String,
    chosen: bool,
    destination: PathBuf,
}

fn observe_posts(
    posts: Vec<ScannedPost>,
) -> impl Iterator<
    Item = Result<
        (
            ScannedPost,
            sakka_content::content::frontmatter::Frontmatter,
        ),
        ApiError,
    >,
> {
    posts.into_iter().map(|post| {
        let raw = std::fs::read_to_string(&post.path)?;
        let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
        Ok((post, fm))
    })
}

/// Read the category config and enumerate source paths, refusing non-post files
/// and occupied destinations. Selected posts go to `target`, the rest to `general`.
fn scan_category(
    source: &FsPath,
    config: &FsPath,
    selected: &HashSet<String>,
    target: &FsPath,
    general: &FsPath,
) -> Result<CategoryScan, ApiError> {
    let config_bytes = if config.is_file() {
        Some(std::fs::read(config)?)
    } else {
        None
    };
    let mut posts = Vec::new();
    if source.exists() {
        for entry in std::fs::read_dir(source)? {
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
                .ok_or_else(|| ApiError::bad_request("Invalid post filename"))?
                .to_owned();
            validate_slug(&post_slug)?;
            let chosen = selected.contains(&post_slug);
            let directory = if chosen { target } else { general };
            let destination = directory.join(format!("{post_slug}.typ"));
            if destination.exists() {
                return Err(ApiError::conflict(format!(
                    "Post '{post_slug}' already exists in target category"
                )));
            }
            posts.push(ScannedPost {
                path,
                slug: post_slug,
                chosen,
                destination,
            });
        }
    }
    Ok(CategoryScan {
        config_bytes,
        posts,
    })
}

async fn ensure_general_in(
    tx: &mut sakka_db::Transaction<'_>,
    project_dir: &FsPath,
    space: &str,
    operation: &crate::api::mutation::Operation,
) -> Result<PathBuf, ApiError> {
    if sakka_db::categories::get_in(tx, space, "general")
        .await?
        .is_none()
    {
        sakka_db::categories::insert_in(
            tx,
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
    operation.mkdir(&general).await?;
    Ok(general)
}

#[cfg(test)]
mod tests;
