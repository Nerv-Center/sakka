//! Move, trash and restore-safe source mutations with retained content identities.
use crate::api::posts::*;

#[derive(Deserialize)]
pub struct MovePost {
    pub(super) target_space: String,
    pub(super) target_category: String,
}

pub async fn move_post(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
    Json(payload): Json<MovePost>,
) -> Result<Json<PostEntry>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        managed::require_legacy_write(&state, &auth_user, &space, &category, &slug).await?;
        validate_slug(&payload.target_space)?;
        validate_slug(&payload.target_category)?;

        let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
        require_owner_or_admin(&auth_user, author_id)?;
        require_space_write(&state.pool, &auth_user, &space).await?;
        require_space_write(&state.pool, &auth_user, &payload.target_space).await?;
        let mut tx = crate::api::begin_content_write_for_spaces(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            Some(&payload.target_space),
            Some((&category, &slug)),
        )
        .await?;
        let author_id = sakka_db::posts::find_author_id_in(&mut tx, &space, &category, &slug).await?;
        let target_space = sakka_db::spaces::get_in(&mut tx, &payload.target_space).await?;
        let moves_to_private_space = target_space
            .as_ref()
            .is_some_and(|row| !row.visibility.is_readable_without_role());
        let target_codename = target_space.and_then(|row| row.git_remote);

        let content_dir = state.project_dir.join("content");
        let src_path = content_dir
            .join(&space)
            .join(&category)
            .join(format!("{}.typ", slug));

        if !src_path.exists() {
            return Err(ApiError::not_found(format!(
                "Post not found: {}/{}/{}",
                space, category, slug
            )));
        }

        let target_dir = content_dir
            .join(&payload.target_space)
            .join(&payload.target_category);
        if !target_dir.exists() {
            return Err(ApiError::not_found(format!(
                "Target category '{}/{}' not found",
                payload.target_space, payload.target_category
            )));
        }

        let dest_path = target_dir.join(format!("{}.typ", slug));
        if dest_path.exists() {
            return Err(ApiError::conflict(format!(
                "Post '{}' already exists in {}/{}",
                slug, payload.target_space, payload.target_category
            )));
        }

        // Read frontmatter before moving (we need it for the response)
        let raw = tokio::fs::read_to_string(&src_path).await?;
        let (fm, _) = parse_frontmatter(&raw)?;
        let loses_public_readability = moves_to_private_space
            && !fm.draft
            && fm.visibility.is_readable_without_grant()
            && !sakka_content::content::graph::is_future_publish_at(&fm);

        sakka_db::posts::relocate_in(
            &mut tx,
            &space,
            &category,
            &slug,
            &sakka_db::posts::row_from_fm(
                &payload.target_space,
                &payload.target_category,
                &slug,
                &fm,
                &src_path,
                author_id,
            ),
        )
        .await?;
        if loses_public_readability {
            sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
        }
        tokio::fs::rename(&src_path, &dest_path).await?;
        if let Err(error) = tx.commit().await {
            tokio::fs::rename(&dest_path, &src_path)
                .await
                .map_err(|undo| {
                    ApiError::internal_logged("Could not move the post. The changes may be incomplete. Check the server log for details.", format!(
                        "Move commit failed: {error}; source restoration failed: {undo}"
                    ))
                })?;
            return Err(error.into());
        }

        let target_head_before =
            crate::api::posts::mirror_head::before(&state.project_dir, target_codename.as_deref())
                .await;

        // Commit removal from source space and addition to target space
        let old_rel = format!("content/{}/{}/{}.typ", space, category, slug);
        let new_rel = format!(
            "content/{}/{}/{}.typ",
            payload.target_space, payload.target_category, slug
        );
        let msg = format!(
            "Move {}/{}/{} to {}/{}/{}",
            space, category, slug, payload.target_space, payload.target_category, slug
        );
        crate::api::commit_for_space(&state, &space, vec![old_rel], msg.clone()).await;
        crate::api::commit_for_space(&state, &payload.target_space, vec![new_rel], msg).await;

        if let Some(codename) = target_codename.as_deref()
            && let Some(author_id) = author_id
        {
            let repo_rel = format!(
                "{}/{}/{}.typ",
                payload.target_space, payload.target_category, slug
            );
            let project_dir = &state.project_dir;
            let before = target_head_before.as_ref();
            if let Some(head_after) =
                crate::api::posts::mirror_head::after(project_dir, codename, &repo_rel, before).await
            {
                sakka_db::posts::record_history_start(
                    &state.pool,
                    &payload.target_space,
                    &payload.target_category,
                    &slug,
                    &head_after,
                    author_id,
                )
                .await?;
            }
        }

        state.build_queue.build_background();

        Ok(Json(PostEntry {
            info: post_info(slug, &fm),
            space: payload.target_space,
            category: payload.target_category,
        }))
    })
    .await
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    crate::api::mutation::run(async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        managed::require_legacy_write(&state, &auth_user, &space, &category, &slug).await?;

        let author_id = sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
        require_owner_or_admin(&auth_user, author_id)?;
        require_space_write(&state.pool, &auth_user, &space).await?;
        let mut tx = crate::api::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            Some((&category, &slug)),
        )
        .await?;

        let path = state
            .project_dir
            .join("content")
            .join(&space)
            .join(&category)
            .join(format!("{}.typ", slug));

        if !path.exists() {
            return Err(ApiError::not_found(format!(
                "Post not found: {}/{}/{}",
                space, category, slug
            )));
        }

        // Soft delete: move to .trash/ with deleted_at timestamp
        let raw = tokio::fs::read_to_string(&path).await?;
        let (mut fm, body) = sakka_content::content::frontmatter::parse_frontmatter(&raw)?;
        let was_publicly_readable = !fm.draft
            && fm.visibility.is_readable_without_grant()
            && !sakka_content::content::graph::is_future_publish_at(&fm);
        fm.deleted_at = Some(chrono::Utc::now().to_rfc3339());

        let trash_dir = state
            .project_dir
            .join(".trash")
            .join(&space)
            .join(&category);
        tokio::fs::create_dir_all(&trash_dir).await?;

        let trash_path = trash_dir.join(format!("{}.typ", slug));
        if trash_path.exists() {
            return Err(ApiError::conflict(
                "A post with this name is already in Trash",
            ));
        }
        sakka_db::posts::remove_in(
            &mut tx,
            &space,
            &category,
            &slug,
            sakka_db::content_references::ReferenceState::Trashed,
        )
        .await?;
        if was_publicly_readable {
            sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
        }
        let trashed = serialize_post(&fm, &body)?;
        // The trash copy and the source removal stay one step, so a dropped
        // request cannot leave the post in both places.
        tokio::task::spawn_blocking({
            let (path, trash_path) = (path.clone(), trash_path.clone());
            move || {
                write_new_source(&trash_path, trashed.as_bytes())?;
                if let Err(error) = std::fs::remove_file(&path) {
                    std::fs::remove_file(&trash_path).map_err(|undo| {
                        ApiError::internal_logged("Could not move the post to trash. The changes may be incomplete. Check the server log for details.", format!("Trash failed: {error}; cleanup failed: {undo}"))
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
                write_new_source(&path, raw.as_bytes()).map_err(|undo| {
                    ApiError::internal_logged("Could not move the post to trash. The changes may be incomplete. Check the server log for details.", format!(
                        "Trash commit failed: {failure}; source restoration failed: {undo:?}"
                    ))
                })?;
                std::fs::remove_file(&trash_path).map_err(|undo| {
                    ApiError::internal_logged("Could not move the post to trash. The changes may be incomplete. Check the server log for details.", format!(
                        "Trash commit failed: {failure}; cleanup failed: {undo}"
                    ))
                })
            })
            .await??;
            return Err(error.into());
        }

        let _ = sakka_db::audit::log(
            &state.pool,
            Some(auth_user.id).filter(|&id| id != 0),
            sakka_db::audit::actions::POST_DELETE,
            Some("post"),
            Some(&format!("{}/{}/{}", space, category, slug)),
            None,
            None,
        )
        .await;

        let rel = format!("content/{}/{}/{}.typ", space, category, slug);
        crate::api::commit_for_space(
            &state,
            &space,
            vec![rel],
            format!("Trash {}/{}/{}", space, category, slug),
        )
        .await;

        state.build_queue.build_background();

        Ok(Json(DeletedName { deleted: slug }))
    })
    .await
}
