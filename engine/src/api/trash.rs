use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::Serialize;

use crate::api::auth::AuthUser;
use sakka_content::content::frontmatter::parse_frontmatter;
use crate::serve::AppState;

use super::{require_admin, validate_slug, ApiError};

#[derive(Serialize)]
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
}

/// List trashed posts by walking .trash/ directory.
///
/// Per the locked RBAC model, an editor restricted to specific spaces must not
/// see trashed posts from spaces they have no access to.  System admins see all
/// spaces; non-admins see only spaces where they hold a per-space role.
pub async fn list(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
) -> Result<Json<Vec<TrashedPost>>, ApiError> {
    require_admin(&auth_user)?;
    let trash_dir = state.project_dir.join(".trash");
    let mut entries = Vec::new();

    if !trash_dir.exists() {
        return Ok(Json(entries));
    }

    // Build the set of spaces this user may see trashed posts from.
    // Admin-only today (gated above); the per-space scoping below is retained
    // for a future per-space-trash widening but is currently unreached.
    let is_admin = auth_user.role == "admin";
    let allowed_spaces: std::collections::HashSet<String> = if is_admin {
        // Admin: no filter needed, use an empty set as sentinel.
        std::collections::HashSet::new()
    } else {
        let perms = sakka_db::permissions::list_for_user(&state.pool, auth_user.id)
            .await
            .unwrap_or_default();
        perms.into_iter().map(|p| p.space_slug).collect()
    };

    for sp_entry in std::fs::read_dir(&trash_dir)? {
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

        // Non-admin: skip spaces not in the allowed set.
        if !is_admin && !allowed_spaces.contains(&space) {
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

                entries.push(TrashedPost {
                    slug,
                    title: fm.title,
                    date: fm.date,
                    tags: fm.tags,
                    summary: fm.summary,
                    draft: fm.draft,
                    space: space.clone(),
                    category: category.clone(),
                    deleted_at: fm.deleted_at.unwrap_or_default(),
                });
            }
        }
    }

    // Sort by deleted_at descending (most recent first)
    entries.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));

    Ok(Json(entries))
}

/// Restore a trashed post back to content/.
pub async fn restore(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<TrashedPost>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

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
    let raw = std::fs::read_to_string(&trash_path)?;
    let (mut fm, body) = parse_frontmatter(&raw)?;
    fm.deleted_at = None;

    let fm_toml = toml::to_string_pretty(&fm)
        .map_err(|e| anyhow::anyhow!("Failed to serialize frontmatter: {}", e))?;
    std::fs::write(&target_path, format!("---\n{}---\n\n{}", fm_toml, body))?;

    // Remove from trash and clean empty parent dirs
    std::fs::remove_file(&trash_path)?;
    clean_empty_parents(&state.project_dir.join(".trash"), &trash_path);

    // Sync the restored post back into the DB index.
    // author_id is not recovered on restore (was cleared when trashed).
    if let Err(e) = sakka_db::posts::upsert(
        &state.pool,
        &sakka_db::posts::row_from_fm(&space, &category, &slug, &fm, &target_path, None),
    ).await {
        eprintln!("DB upsert after restore failed: {}", e);
    }

    let rel = format!("content/{}/{}/{}.typ", space, category, slug);
    super::commit_for_space(&state, &space, vec![rel], format!("Restore {}/{}/{}", space, category, slug)).await;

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
    }))
}

/// Permanently delete a trashed post.
pub async fn destroy(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, category, slug)): Path<(String, String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(&auth_user)?;
    validate_slug(&space)?;
    validate_slug(&category)?;
    validate_slug(&slug)?;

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

    std::fs::remove_file(&trash_path)?;
    clean_empty_parents(&state.project_dir.join(".trash"), &trash_path);

    // Phase-2 wiki: orphan any direct children that pointed at this post as
    // parent. The DB row was removed at soft-delete time, but children's
    // parent_slug column still holds the dangling reference — clear it now
    // that the parent is gone for good, so children render as top-level.
    // Soft-delete (trashing) deliberately does NOT call this, so restore
    // can re-attach the subtree.
    //
    // Log-and-swallow (not `?`) to match the sibling pattern in
    // `cascade_slug_rename` and `posts::delete` — by this point the file has
    // already been purged from `.trash/`, so failing the response would leave
    // the filesystem changed but the git commit unrun and the client unable
    // to retry (404 on the next attempt). A `sync_from_dir` will reconcile
    // dangling children later if the SQL fails.
    if let Err(e) = sakka_db::posts::orphan_children(
        &state.pool,
        &space,
        &category,
        &slug,
    ).await {
        eprintln!("orphan_children after destroy failed: {}", e);
    }

    let rel = format!("content/{}/{}/{}.typ", space, category, slug);
    super::commit_for_space(&state, &space, vec![rel], format!("Permanently delete {}/{}/{}", space, category, slug)).await;

    Ok(Json(serde_json::json!({ "deleted": slug })))
}

/// Remove empty parent directories up to (but not including) the root.
fn clean_empty_parents(root: &std::path::Path, file: &std::path::Path) {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d == root {
            break;
        }
        if std::fs::read_dir(d).map(|mut r| r.next().is_none()).unwrap_or(true) {
            let _ = std::fs::remove_dir(d);
        } else {
            break;
        }
        dir = d.parent();
    }
}
