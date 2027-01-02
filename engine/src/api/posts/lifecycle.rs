//! Move, trash and restore-safe source mutations with retained content identities.
use crate::api::{
    post_documents::errors::{PUBLISHING, request_awaited_build},
    posts::*,
};
use sakka_db::post_documents::{DocumentError, PostLocation};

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
    let from = PostLocation {
        space,
        category,
        slug: slug.clone(),
    };
    let to = PostLocation {
        space: payload.target_space,
        category: payload.target_category,
        slug,
    };
    let target = to.clone();
    crate::api::mutation::run(state.clone(), move |operation| async move {
        move_post_core(&state, &operation, &auth_user, &headers, &from, &target).await
    })
    .await?
    .map(Json)
    .map_err(|error| match error {
        DocumentError::AddressInUse => ApiError::conflict(format!(
            "Post '{}' already exists in {}/{}",
            to.slug, to.space, to.category,
        )),
        DocumentError::PublishingInProgress => ApiError::conflict(PUBLISHING),
        other => ApiError::conflict(other.to_string()),
    })
}

/// The refusal to move a withdrawn post whose file holds text of somebody else.
fn changed_on_the_server(slug: &str) -> ApiError {
    ApiError::conflict(format!(
        "“{slug}.typ” was changed on the server. Remove it before moving this post."
    ))
}

pub(crate) async fn move_post_core(
    state: &AppState,
    operation: &crate::mutation_store::operation::Operation,
    user: &AuthUser,
    headers: &HeaderMap,
    from: &PostLocation,
    to: &PostLocation,
) -> Result<Result<PostEntry, DocumentError>, ApiError> {
    for part in [
        &from.space,
        &from.category,
        &from.slug,
        &to.space,
        &to.category,
        &to.slug,
    ] {
        validate_slug(part)?;
    }
    if to.slug != from.slug {
        validate_new_slug(&to.slug)?;
    }
    // The post gets a new address; one in a space or category the build
    // leaves out would leave the post out too.
    crate::api::validate_new_address_part("Space", &to.space)?;
    crate::api::validate_new_address_part("Category", &to.category)?;
    to.route_key()
        .map_err(|_| ApiError::bad_request("Invalid document location"))?;
    managed::require_record_address(state, user, &from.space, &from.category, &from.slug).await?;
    let author_id =
        sakka_db::posts::find_author_id(&state.pool, &from.space, &from.category, &from.slug)
            .await?;
    require_owner_or_admin(user, author_id)?;
    require_space_write(&state.pool, user, &from.space).await?;
    require_space_write(&state.pool, user, &to.space).await?;
    let mut tx = crate::api::begin_content_write_for_spaces(
        &state.pool,
        headers,
        state.is_https,
        user,
        &from.space,
        Some(&to.space),
        Some((&from.category, &from.slug)),
    )
    .await?;
    let author_id =
        sakka_db::posts::find_author_id_in(&mut tx, &from.space, &from.category, &from.slug)
            .await?;
    let target_space = sakka_db::spaces::get_in(&mut tx, &to.space).await?;
    let moves_to_private_space = target_space
        .as_ref()
        .is_some_and(|row| !row.visibility.is_readable_without_role());
    let target_codename = target_space.and_then(|row| row.git_remote);
    let content_dir = state.project_dir.join("content");
    let src_path = content_dir
        .join(&from.space)
        .join(&from.category)
        .join(format!("{}.typ", from.slug));
    let has_file = src_path.exists();
    // A post with no file moves as a row when the exports hold no file for
    // it: never published, its file removed outside the editor, or taken
    // down by the Trash and restored.
    if !has_file && sakka_db::posts::read_move_expects_file_in(&mut tx, from).await? != Some(false)
    {
        return Err(ApiError::not_found(format!(
            "Post not found: {}/{}/{}",
            from.space, from.category, from.slug
        )));
    }
    let target_dir = content_dir.join(&to.space).join(&to.category);
    if has_file && !target_dir.exists() {
        return Err(ApiError::not_found(format!(
            "Target category '{}/{}' not found",
            to.space, to.category
        )));
    }
    let dest_path = target_dir.join(format!("{}.typ", to.slug));
    if dest_path.exists() {
        return Ok(Err(DocumentError::AddressInUse));
    }
    // A post that was taken off the site keeps the public text in its file until
    // a build has replaced it. No build looks for that text at a new address, so
    // the file goes, and the post moves without it.
    let mut dropped = None;
    let mut file = None;
    if has_file {
        let raw = tokio::fs::read_to_string(&src_path).await?;
        let withdrawn = sakka_db::posts::read_withdrawn_file_in(&mut tx, from, &raw)
            .await
            .map_err(managed::record_write_error)?;
        // The build of the withdrawal or of a new publication replaces the file.
        if withdrawn.is_some()
            && let Some(post) =
                sakka_db::posts::managed_at_in(&mut tx, &from.space, &from.category, &from.slug)
                    .await?
            && sakka_db::post_documents::publishing_in(&mut tx, &post)
                .await
                .map_err(managed::record_write_error)?
        {
            let refusal = DocumentError::PublishingInProgress;
            request_awaited_build(&state.build_queue, &refusal);
            return Ok(Err(refusal));
        }
        match withdrawn {
            None => file = Some(raw),
            Some(true) => dropped = Some(raw),
            Some(false) => return Err(changed_on_the_server(&from.slug)),
        }
    }
    let drops_file = dropped.is_some();
    #[cfg(test)]
    crate::api::auth::credential_race_tests::pause("post-move", &user.username).await;
    let (fm, row) = if let Some(raw) = &file {
        let (fm, _) = parse_frontmatter(raw)?;
        let row = sakka_db::posts::row_from_fm(
            &to.space,
            &to.category,
            &to.slug,
            &fm,
            &src_path,
            author_id,
        );
        (fm, row)
    } else {
        let mut row = sakka_db::posts::read_move_row_in(&mut tx, from).await?;
        row.space = to.space.clone();
        row.category = to.category.clone();
        row.slug = to.slug.clone();
        let raw = sakka_db::posts::read_move_draft_source_in(&mut tx, from).await?;
        let mut fm = parse_frontmatter(&raw)?.0;
        // The working draft says what a publication would make of the post.
        fm.draft = row.draft;
        fm.publish_at.clone_from(&row.publish_at);
        fm.visibility = row.visibility;
        (fm, row)
    };
    let loses_public_readability = moves_to_private_space
        && sakka_db::publications::posts::released_in(&mut tx, from, &fm)
            .await
            .map_err(managed::record_write_error)?;
    if let Err(error) =
        sakka_db::posts::relocate_in(&mut tx, &from.space, &from.category, &from.slug, &row).await
    {
        match error.downcast::<DocumentError>() {
            Ok(
                refusal @ (DocumentError::AddressInUse
                | DocumentError::CrossSpaceMove
                | DocumentError::PublishingInProgress
                | DocumentError::Conflict),
            ) => {
                request_awaited_build(&state.build_queue, &refusal);
                return Ok(Err(refusal));
            }
            Ok(error) => return Err(ApiError::from(anyhow::Error::new(error))),
            Err(error) => return Err(ApiError::from(error)),
        }
    }
    let schedule_blocked = sakka_db::post_schedules::refused_schedule_at(&mut **tx, to)
        .await?
        .refuses(to, fm.publish_at.as_deref());
    if loses_public_readability {
        sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
    }
    let moved_from = format!("Moved from {}/{}/{}", from.space, from.category, from.slug);
    sakka_db::audit::PostEntry {
        action: sakka_db::audit::actions::POST_UPDATE,
        detail: Some(&moved_from),
    }
    .log_in(
        &mut tx,
        user.account_id(),
        &to.space,
        &to.category,
        &to.slug,
    )
    .await?;
    operation
        .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
        .await?;
    if let Some(checked) = dropped {
        if !operation
            .remove_if_holds(&src_path, checked.into_bytes())
            .await?
        {
            return Err(changed_on_the_server(&from.slug));
        }
    } else if has_file {
        operation.move_path(&src_path, &dest_path).await?;
    }
    let guard = operation.finish_and_hold(tx.commit().await).await?;
    let old_rel = format!("content/{}/{}/{}.typ", from.space, from.category, from.slug);
    let msg = format!(
        "Move {}/{}/{} to {}/{}/{}",
        from.space, from.category, from.slug, to.space, to.category, to.slug
    );
    if drops_file {
        crate::api::commit_for_space(state, &from.space, vec![old_rel], msg).await;
    } else if has_file {
        let target_head_before =
            crate::api::posts::mirror_head::before(&state.project_dir, target_codename.as_deref())
                .await;
        let new_rel = format!("content/{}/{}/{}.typ", to.space, to.category, to.slug);
        crate::api::commit_for_space(state, &from.space, vec![old_rel], msg.clone()).await;
        // The destination revision establishes the writer's readable history.
        // Record it under this guard before a later writer can change the file.
        if let Some(codename) = target_codename.clone() {
            let project = state.project_dir.clone();
            crate::blocking::run(move || {
                if let Err(error) =
                    sakka_git::commit_to_codename(&project, &codename, &[&new_rel], &msg)
                {
                    tracing::warn!(%error, %codename, "moved post mirror commit failed");
                }
            })
            .await;
        }
        if let Some(codename) = target_codename.as_deref()
            && let Some(author_id) = author_id
        {
            let repo_rel = format!("{}/{}/{}.typ", to.space, to.category, to.slug);
            if let Some(head_after) = crate::api::posts::mirror_head::after(
                &state.project_dir,
                codename,
                &repo_rel,
                target_head_before.as_ref(),
            )
            .await
            {
                sakka_db::posts::record_history_start(
                    &state.pool,
                    &to.space,
                    &to.category,
                    &to.slug,
                    &head_after,
                    author_id,
                )
                .await?;
            }
        }
    }
    drop(guard);
    state.build_queue.build_background();
    Ok(Ok(PostEntry {
        status: Some(sakka_db::post_documents::file_status(
            fm.draft,
            fm.publish_at.as_deref(),
            schedule_blocked,
            sakka_content::dates::now_seconds(),
        )),
        info: post_info(to.slug.clone(), &fm),
        space: to.space.clone(),
        category: to.category.clone(),
        limited_editing: false,
    }))
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Result<Json<DeletedName>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;
    if let Some(document) =
        managed::authorized_record(&state, &auth_user, &space, &category, &slug).await?
    {
        if (
            document.location.space.as_str(),
            document.location.category.as_str(),
            document.location.slug.as_str(),
        ) != (space.as_str(), category.as_str(), slug.as_str())
        {
            return Err(ApiError::conflict(
                "Managed post requires the document editor",
            ));
        }
        let credential = crate::api::post_documents::writer(&state, &auth_user, &headers)
            .map_err(|_| ApiError::from_auth(sakka_auth::AuthError::InvalidCredentials))?;
        // The removal runs in a task the request does not own, so a dropped
        // request cannot come between its commit and the build request.
        let (pool, queue) = (state.pool.clone(), state.build_queue.clone());
        let before = crate::builder::change_counters(&state.pool).await;
        crate::api::mutation::run_owned(async move {
            let removal = sakka_db::publications::posts::enqueue_post_removal_audited(
                &pool,
                credential.actor(),
                &document.post_id,
                &document.draft_revision,
                &uuid::Uuid::new_v4().to_string(),
                Some(sakka_db::audit::PostEntry {
                    action: sakka_db::audit::actions::POST_DELETE,
                    detail: Some("Moved to trash"),
                }),
            )
            .await;
            let operation = match removal {
                Ok(operation) => operation,
                Err(error) => {
                    if !request_awaited_build(&queue, &error) {
                        crate::builder::build_if_changed_since(&queue, &pool, before).await;
                    }
                    return Err(managed::record_write_error(error));
                }
            };
            if matches!(operation.status.as_str(), "queued" | "building") {
                queue.build_background();
            }
            Ok::<_, ApiError>(())
        })
        .await?;
        return Ok(Json(DeletedName { deleted: slug }));
    }
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&space)?;
        validate_slug(&category)?;
        validate_slug(&slug)?;
        match managed::require_legacy_write(&state, &auth_user, &space, &category, &slug).await? {
            managed::LegacyTarget::File => {}
            managed::LegacyTarget::Record { .. } => {
                return Err(ApiError::conflict(
                    "Managed post requires the document editor",
                ));
            }
        }

        let author_id =
            sakka_db::posts::find_author_id(&state.pool, &space, &category, &slug).await?;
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
        let location = PostLocation {
            space: space.clone(),
            category: category.clone(),
            slug: slug.clone(),
        };
        let was_publicly_readable =
            sakka_db::publications::posts::released_in(&mut tx, &location, &fm)
                .await
                .map_err(managed::record_write_error)?;
        fm.deleted_at = Some(sakka_content::dates::utc_rfc3339(
            sakka_content::dates::now(),
        ));

        let trash_dir = state
            .project_dir
            .join(".trash")
            .join(&space)
            .join(&category);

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
        sakka_db::audit::PostEntry {
            action: sakka_db::audit::actions::POST_DELETE,
            detail: Some("Moved to trash"),
        }
        .log_in(&mut tx, auth_user.account_id(), &space, &category, &slug)
        .await?;
        let trashed = serialize_post(&fm, &body)?;
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        operation.move_path(&path, &trash_path).await?;
        operation.write(&trash_path, trashed.as_bytes()).await?;
        operation.finish(tx.commit().await).await?;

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
