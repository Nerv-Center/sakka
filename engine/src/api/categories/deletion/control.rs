//! Stop, resume and keep a category delete, and list a space's deletes.

use std::sync::Arc;

use axum::Extension;
use axum::extract::{Json, Path, State};
use axum::http::HeaderMap;

use crate::api::auth::AuthUser;
use crate::api::mutation::Operation;
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;
use sakka_db::category_deletions::{self, CategoryDeletion, Deletion, Transition};

/// How long an ended delete stays in a space's list of deletes, in seconds.
const ENDED_LISTED_FOR: i64 = 7 * 24 * 60 * 60;

/// Check both slugs, open the content write for `space` and enlist the
/// operation's filesystem receipt, which `operation.finish` requires.
async fn open(
    state: &AppState,
    headers: &HeaderMap,
    auth_user: &AuthUser,
    space: &str,
    slug: &str,
    operation: &Operation,
) -> Result<sakka_db::WriteTransaction, ApiError> {
    validate_slug(space)?;
    validate_slug(slug)?;
    let mut tx = crate::api::begin_content_write(
        &state.pool,
        headers,
        state.is_https,
        auth_user,
        space,
        None,
    )
    .await?;
    operation
        .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
        .await?;
    Ok(tx)
}

/// The job a control route changed, or the error when it changed none.
fn changed(transition: Transition) -> Result<Deletion, ApiError> {
    match transition {
        Transition::Missing => Err(ApiError::not_found("No delete of this category")),
        Transition::WrongState(job) => {
            Err(ApiError::conflict(format!("This delete is {}", job.state)))
        }
        Transition::Done(job) => Ok(job),
    }
}

async fn view(state: &AppState, id: i64) -> Result<Json<CategoryDeletion>, ApiError> {
    category_deletions::view(&state.pool, id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::internal_fault(anyhow::anyhow!("category delete row missing")))
}

pub async fn stop_deletion(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<CategoryDeletion>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut tx = open(&state, &headers, &auth_user, &space, &slug, &operation).await?;
        let now = sakka_content::dates::now_seconds();
        let job = changed(
            category_deletions::stop_in(&mut tx, &space, &slug, &auth_user.username, now).await?,
        )?;
        operation.finish(tx.commit().await).await?;
        view(&state, job.id).await
    })
    .await
}

pub async fn resume_deletion(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<CategoryDeletion>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut tx = open(&state, &headers, &auth_user, &space, &slug, &operation).await?;
        let now = sakka_content::dates::now_seconds();
        let job = changed(
            category_deletions::resume_in(
                &mut tx,
                &space,
                &slug,
                auth_user.id,
                &auth_user.username,
                now,
            )
            .await?,
        )?;
        operation.finish(tx.commit().await).await?;
        view(&state, job.id).await
    })
    .await
}

pub async fn keep_deletion(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<CategoryDeletion>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut tx = open(&state, &headers, &auth_user, &space, &slug, &operation).await?;
        let now = sakka_content::dates::now_seconds();
        let job = changed(category_deletions::keep_in(&mut tx, &space, &slug, now).await?)?;
        sakka_db::audit::log_in(
            &mut tx,
            Some(auth_user.id),
            sakka_db::audit::actions::CATEGORY_DELETE_KEPT,
            Some("category"),
            Some(&format!("{space}/{slug}")),
            None,
            None,
        )
        .await?;
        operation.finish(tx.commit().await).await?;
        super::after_end(
            &state,
            &job,
            job.moved_to_general,
            job.moved_to_target,
            true,
        )
        .await;
        view(&state, job.id).await
    })
    .await
}

pub async fn list_deletions(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
) -> Result<Json<Vec<CategoryDeletion>>, ApiError> {
    validate_slug(&space)?;
    crate::api::require_space_write(&state.pool, &auth_user, &space).await?;
    let ended_since = sakka_content::dates::now_seconds() - ENDED_LISTED_FOR;
    Ok(Json(
        category_deletions::list_for_space(&state.pool, &space, ended_since).await?,
    ))
}
