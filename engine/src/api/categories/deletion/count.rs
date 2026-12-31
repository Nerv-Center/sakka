//! Count what a delete of a category moves: its posts and its drafts, decided
//! the way the delete decides them. Writers of the space read it only: the
//! count includes drafts the caller cannot read, by count and never by name.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Extension;
use axum::extract::{Json, Path, State};
use serde::Serialize;

use super::scan::scan_category;
use super::step::StepError;
use crate::api::auth::AuthUser;
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;

/// Response for `GET /spaces/:space/categories/:slug/deletion/count`: how many
/// posts a delete of the category moves, split into drafts, which readers have
/// no version of, and the other posts.
#[derive(Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct CategoryDeletionCount {
    pub posts: usize,
    pub drafts: usize,
}

pub async fn count_deletion(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
) -> Result<Json<CategoryDeletionCount>, ApiError> {
    validate_slug(&space)?;
    validate_slug(&slug)?;
    crate::api::require_space_write(&state.pool, &auth_user, &space).await?;
    if !sakka_db::categories::exists(&state.pool, &space, &slug).await? {
        return Err(ApiError::not_found("Category not found"));
    }
    let mut conn = state.pool.acquire().await?;
    let heads = sakka_db::posts::active_heads_in_category_in(&mut conn, &space, &slug).await?;
    let managed = sakka_db::posts::managed_slugs_in_category_in(&mut conn, &space, &slug).await?;
    let draft_rows = sakka_db::posts::draft_slugs_in_category_in(&mut conn, &space, &slug).await?;
    drop(conn);

    let source = state.project_dir.join("content").join(&space).join(&slug);
    let config = source.join("_category.toml");
    tokio::task::spawn_blocking(move || -> Result<Json<CategoryDeletionCount>, ApiError> {
        let files = scan_category(&source, &config).map_err(|error| match error {
            StepError::Stop(reason) => reason.request_error(),
            StepError::Fault(error) => error,
        })?;
        let mut drafts = 0;
        for file in &files {
            // An editor-managed post keeps its index row when it moves; any
            // other file's row is rewritten from its frontmatter.
            let draft = if managed.holds(file) {
                draft_rows.contains(file)
            } else {
                crate::api::categories::listed_frontmatter(&source.join(format!("{file}.typ")))
                    .is_some_and(|frontmatter| frontmatter.draft)
            };
            drafts += usize::from(draft);
        }
        let scanned: HashSet<&String> = files.iter().collect();
        let fileless: Vec<&String> = heads
            .iter()
            .filter(|post| !scanned.contains(post))
            .collect();
        drafts += fileless
            .iter()
            .filter(|post| draft_rows.contains(post.as_str()))
            .count();
        Ok(Json(CategoryDeletionCount {
            posts: files.len() + fileless.len() - drafts,
            drafts,
        }))
    })
    .await
    .map_err(ApiError::from)?
}
