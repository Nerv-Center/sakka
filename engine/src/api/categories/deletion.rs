//! Relocate category posts and generated directories under one recovery owner.
use crate::api::categories::*;
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use std::collections::HashSet;

mod scan;
use scan::*;

mod control;
pub use control::{keep_deletion, list_deletions, resume_deletion, stop_deletion};

mod count;
#[cfg(test)]
pub(crate) use count::CategoryDeletionCount;
pub use count::count_deletion;

pub(crate) mod step;
use step::StepError;

mod runner;
pub(crate) use runner::drive;
#[cfg(test)]
pub(crate) use runner::{run_deletions_to_end, run_once};
#[cfg(test)]
pub(crate) use scan::FOLDER_ENTRIES_READ;
#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod count_tests;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod runner_tests;

async fn check_posts(
    state: &AppState,
    auth_user: &AuthUser,
    space: &str,
    slug: &str,
    payload: &DeleteCategoryPayload,
) -> Result<i64, ApiError> {
    validate_slug(space)?;
    validate_slug(slug)?;
    if slug == "general" {
        return Err(ApiError::bad_request(
            "The 'general' category cannot be deleted",
        ));
    }
    crate::api::require_space_write(&state.pool, auth_user, space).await?;
    if !sakka_db::categories::exists(&state.pool, space, slug).await? {
        return Err(ApiError::not_found("Category not found"));
    }
    let target_space = payload.target_space.as_deref().unwrap_or(space);
    let target_category = payload.target_category.as_deref().unwrap_or("general");
    validate_slug(target_space)?;
    validate_slug(target_category)?;
    if target_space == space && target_category == slug {
        return Err(ApiError::bad_request("Choose another target category"));
    }
    let selected: HashSet<String> = payload.selected_posts.iter().cloned().collect();
    for value in &selected {
        validate_slug(value)?;
    }
    if !selected.is_empty() {
        // The site build leaves out a space or category with a reserved name.
        crate::api::validate_new_address_part("Space", target_space)?;
        crate::api::validate_new_address_part("Category", target_category)?;
        crate::api::require_space_write(&state.pool, auth_user, target_space).await?;
        if !sakka_db::categories::exists(&state.pool, target_space, target_category).await? {
            return Err(ApiError::not_found("Target category not found"));
        }
    }
    if sakka_db::category_deletions::unended(&state.pool, space, slug)
        .await?
        .is_some()
    {
        return Err(ApiError::conflict("This category is being deleted"));
    }
    if sakka_db::category_deletions::unended_into(&state.pool, space, slug).await? {
        return Err(ApiError::conflict(
            "This category is the destination of a delete in progress",
        ));
    }
    if !selected.is_empty()
        && sakka_db::category_deletions::unended(&state.pool, target_space, target_category)
            .await?
            .is_some()
    {
        return Err(ApiError::conflict("The target category is being deleted"));
    }

    let source = state.project_dir.join("content").join(space).join(slug);
    let config = source.join("_category.toml");
    let slugs = tokio::task::spawn_blocking({
        let (source, config) = (source.clone(), config.clone());
        move || scan_category(&source, &config)
    })
    .await
    .map_err(ApiError::from)?
    .map_err(|error| match error {
        StepError::Stop(reason) => reason.request_error(),
        StepError::Fault(error) => error,
    })?;
    let general_dir = state
        .project_dir
        .join("content")
        .join(space)
        .join("general");
    let target_dir = state
        .project_dir
        .join("content")
        .join(target_space)
        .join(target_category);
    check_destinations(&slugs, &selected, &target_dir, &general_dir)
        .await
        .map_err(|reason| reason.request_error())?;

    let mut conn = state.pool.acquire().await?;
    let scanned: HashSet<String> = slugs.iter().cloned().collect();
    let fileless = sakka_db::posts::active_heads_in_category_in(&mut conn, space, slug)
        .await?
        .into_iter()
        .filter(|post| !scanned.contains(post))
        .collect::<Vec<_>>();
    let managed = sakka_db::posts::managed_slugs_in_category_in(&mut conn, space, slug).await?;
    drop(conn);
    check_destinations(&fileless, &selected, &target_dir, &general_dir)
        .await
        .map_err(|reason| reason.request_error())?;
    let cross_space = !selected.is_empty() && target_space != space;
    if let Some(reason) = step::find_conflict(
        &slugs,
        &fileless,
        &selected,
        cross_space,
        |post| managed.holds(post),
        |post| managed.active_here(post),
    ) {
        return Err(reason.request_error());
    }
    Ok((slugs.len() + fileless.len()) as i64)
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<DeleteCategoryPayload>,
) -> Result<Response, ApiError> {
    let target_space = payload.target_space.as_deref().unwrap_or(&space).to_owned();
    let target_category = payload
        .target_category
        .as_deref()
        .unwrap_or("general")
        .to_owned();
    let selected: HashSet<String> = payload.selected_posts.iter().cloned().collect();
    let post_count = check_posts(&state, &auth_user, &space, &slug, &payload).await?;
    let selected_vec = {
        let mut selected = selected.into_iter().collect::<Vec<_>>();
        selected.sort_unstable();
        selected
    };
    crate::api::mutation::run(state.clone(), move |operation| async move {
        // The delete holds the project write gate from here on, in a task of
        // its own: dropping the request does not stop it.
        #[cfg(test)]
        crate::api::write_after_revocation::check_point(
            "categories::deletion::delete",
            &auth_user.username,
        )
        .await;
        if sakka_db::category_deletions::unended(&state.pool, &space, &slug)
            .await?
            .is_some()
        {
            return Err(ApiError::conflict("This category is being deleted"));
        }
        if sakka_db::category_deletions::unended_into(&state.pool, &space, &slug).await? {
            return Err(ApiError::conflict(
                "This category is the destination of a delete in progress",
            ));
        }
        if !selected_vec.is_empty()
            && sakka_db::category_deletions::unended(&state.pool, &target_space, &target_category)
                .await?
                .is_some()
        {
            return Err(ApiError::conflict("The target category is being deleted"));
        }
        let mut tx = crate::api::begin_content_write_for_spaces(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            (!selected_vec.is_empty()).then_some(target_space.as_str()),
            None,
        )
        .await?;
        if sakka_db::categories::get_in(&mut tx, &space, &slug)
            .await?
            .is_none()
        {
            return Err(ApiError::not_found("Category not found"));
        }
        if !selected_vec.is_empty()
            && sakka_db::categories::get_in(&mut tx, &target_space, &target_category)
                .await?
                .is_none()
        {
            return Err(ApiError::not_found("Target category not found"));
        }
        let now = sakka_content::dates::now_seconds();
        let job = sakka_db::category_deletions::insert_in(
            &mut tx,
            &sakka_db::category_deletions::NewDeletion {
                space: &space,
                category: &slug,
                target: (!selected_vec.is_empty())
                    .then_some((target_space.as_str(), target_category.as_str())),
                user_id: auth_user.id,
                username: &auth_user.username,
                selected: &selected_vec,
                remaining: post_count,
                now,
            },
        )
        .await?;
        let done = match step::run(
            &state,
            &operation,
            &mut tx,
            &job,
            step::limits(&state.project_dir),
            now,
        )
        .await
        {
            Ok(done) => done,
            Err(StepError::Stop(reason)) => {
                if matches!(reason, step::StopReason::Publishing) {
                    // A queued publication can be left without a build.
                    state.build_queue.build_background();
                }
                return Err(reason.request_error());
            }
            Err(StepError::Fault(error)) => return Err(error),
        };
        operation.finish(tx.commit().await).await?;
        match done {
            step::StepDone::Finished {
                moved_to_general,
                moved_to_target,
            } => {
                after_end(&state, &job, moved_to_general, moved_to_target, false).await;
                Ok(Json(CategoryDeleteResponse {
                    deleted: slug,
                    moved_to_target: moved_to_target as usize,
                    moved_to_general: moved_to_general as usize,
                })
                .into_response())
            }
            step::StepDone::Continue => {
                let deletion = sakka_db::category_deletions::view(&state.pool, job.id)
                    .await?
                    .ok_or_else(|| {
                        ApiError::internal_fault(anyhow::anyhow!("category delete row missing"))
                    })?;
                Ok((
                    StatusCode::ACCEPTED,
                    Json(CategoryDeletionStarted { deletion }),
                )
                    .into_response())
            }
        }
    })
    .await
}

/// Git commits and the site build after a delete ends.
pub(crate) async fn after_end(
    state: &AppState,
    job: &sakka_db::category_deletions::Deletion,
    moved_to_general: i64,
    moved_to_target: i64,
    kept: bool,
) {
    let target = job
        .target_space
        .as_deref()
        .zip(job.target_category.as_deref())
        .filter(|_| moved_to_target > 0);
    let mut source_paths = vec![format!("content/{}/{}", job.space, job.category)];
    if moved_to_general > 0 {
        source_paths.push(format!("content/{}/general", job.space));
    }
    if let Some((space, category)) = target
        && space == job.space
        && (category != "general" || moved_to_general == 0)
    {
        source_paths.push(format!("content/{space}/{category}"));
    }

    crate::api::commit_for_space(
        state,
        &job.space,
        source_paths,
        if kept {
            format!("Move posts out of category {}/{}", job.space, job.category)
        } else {
            format!("Delete category {}/{}", job.space, job.category)
        },
    )
    .await;
    if let Some((space, category)) = target
        && space != job.space
    {
        crate::api::commit_for_space(
            state,
            space,
            vec![format!("content/{space}/{category}")],
            format!("Move posts from {}/{}", job.space, job.category),
        )
        .await;
    }
    state.build_queue.build_background();
}

#[cfg(test)]
mod start_tests;
#[cfg(test)]
mod step_tests;
#[cfg(test)]
mod tests;
