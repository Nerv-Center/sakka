use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::api::auth::AuthUser;
use crate::serve::AppState;

use super::{require_editor_or_admin, validate_slug, ApiError};

#[derive(Serialize)]
pub struct CategoryInfo {
    slug: String,
    name: String,
    description: Option<String>,
    icon: Option<String>,
    color: Option<String>,
    post_count: usize,
}

#[derive(Deserialize)]
pub struct CreateCategory {
    name: String,
    description: Option<String>,
    icon: Option<String>,
    color: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateCategory {
    name: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    color: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct DeleteCategoryPayload {
    /// Post slugs to move to the specified target (rest go to "general").
    #[serde(default)]
    selected_posts: Vec<String>,
    /// Target space (defaults to same space).
    target_space: Option<String>,
    /// Target category for the selected posts.
    target_category: Option<String>,
}

/// Count .typ files in a directory.
fn count_posts(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.path()
                        .extension()
                        .and_then(|ext| ext.to_str())
                        == Some("typ")
                })
                .count()
        })
        .unwrap_or(0)
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
) -> Result<Json<Vec<CategoryInfo>>, ApiError> {
    validate_slug(&space)?;

    let space_dir = state.project_dir.join("content").join(&space);
    if !space_dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let mut categories = Vec::new();
    for entry in std::fs::read_dir(&space_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        let slug = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if slug.starts_with('.') || slug.starts_with('_') {
            continue;
        }

        let config_path = path.join("_category.toml");
        let config = if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            toml::from_str::<sakka_content::content::category::CategoryConfig>(&content)?
        } else {
            sakka_content::content::category::CategoryConfig {
                name: slug.clone(),
                description: None,
                icon: None,
                color: None,
            }
        };

        let post_count = count_posts(&path);

        categories.push(CategoryInfo {
            slug,
            name: config.name,
            description: config.description,
            icon: config.icon,
            color: config.color,
            post_count,
        });
    }

    Ok(Json(categories))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    Json(payload): Json<CreateCategory>,
) -> Result<Json<CategoryInfo>, ApiError> {
    require_editor_or_admin(&auth_user)?;
    validate_slug(&space)?;

    let slug = slug::slugify(&payload.name);
    if slug.is_empty() {
        return Err(ApiError::bad_request("Name resolves to empty slug after sanitization"));
    }
    validate_slug(&slug)?;
    let space_dir = state.project_dir.join("content").join(&space);
    if !space_dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let cat_dir = space_dir.join(&slug);
    if cat_dir.exists() {
        return Err(ApiError::conflict(format!(
            "Category '{}' already exists",
            slug
        )));
    }

    std::fs::create_dir_all(&cat_dir)?;

    // Use proper TOML serialization (prevents injection)
    let config = sakka_content::content::category::CategoryConfig {
        name: payload.name.clone(),
        description: payload.description.clone(),
        icon: payload.icon.clone(),
        color: payload.color.clone(),
    };
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(cat_dir.join("_category.toml"), toml_str)?;

    sakka_git::try_commit_async(state.project_dir.clone(), format!("Create category {}/{}", space, slug)).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let resource = format!("{}/{}", space, slug);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::CATEGORY_CREATE,
            Some("category"), Some(&resource), None, None,
        ).await;
    });

    Ok(Json(CategoryInfo {
        slug,
        name: payload.name,
        description: payload.description,
        icon: payload.icon,
        color: payload.color,
        post_count: 0,
    }))
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    Json(payload): Json<UpdateCategory>,
) -> Result<Json<CategoryInfo>, ApiError> {
    require_editor_or_admin(&auth_user)?;
    validate_slug(&space)?;
    validate_slug(&slug)?;

    let space_dir = state.project_dir.join("content").join(&space);
    if !space_dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let cat_dir = space_dir.join(&slug);
    if !cat_dir.exists() {
        return Err(ApiError::not_found(format!(
            "Category '{}/{}' not found",
            space, slug
        )));
    }

    // Load existing config (or defaults)
    let config_path = cat_dir.join("_category.toml");
    let mut existing = if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        toml::from_str::<sakka_content::content::category::CategoryConfig>(&content)?
    } else {
        sakka_content::content::category::CategoryConfig {
            name: slug.clone(),
            description: None,
            icon: None,
            color: None,
        }
    };

    if let Some(ref new_name) = payload.name {
        existing.name = new_name.clone();
    }
    if let Some(ref new_desc) = payload.description {
        existing.description = if new_desc.is_empty() {
            None
        } else {
            Some(new_desc.clone())
        };
    }
    if let Some(ref new_icon) = payload.icon {
        existing.icon = if new_icon.is_empty() { None } else { Some(new_icon.clone()) };
    }
    if let Some(ref new_color) = payload.color {
        existing.color = if new_color.is_empty() { None } else { Some(new_color.clone()) };
    }
    let name = existing.name.clone();
    let description = existing.description.clone();

    // "general" is a protected system category — allow name/description
    // changes but never rename the directory.
    let new_slug = slug::slugify(&name);
    if new_slug.is_empty() {
        return Err(ApiError::bad_request("Name resolves to empty slug after sanitization"));
    }
    validate_slug(&new_slug)?;
    let final_dir = if slug == "general" {
        cat_dir
    } else if new_slug != slug {
        let target = space_dir.join(&new_slug);
        if target.exists() {
            return Err(ApiError::conflict(format!(
                "Category '{}' already exists",
                new_slug
            )));
        }
        std::fs::rename(&cat_dir, &target)?;
        target
    } else {
        cat_dir
    };
    let final_slug = if slug == "general" {
        "general".to_string()
    } else {
        new_slug.clone()
    };

    // Write updated config
    let config = sakka_content::content::category::CategoryConfig {
        name: name.clone(),
        description: description.clone(),
        icon: existing.icon.clone(),
        color: existing.color.clone(),
    };
    let toml_str = toml::to_string_pretty(&config)?;
    std::fs::write(final_dir.join("_category.toml"), toml_str)?;

    let post_count = count_posts(&final_dir);

    if final_slug != slug {
        // Update DB index so post rows reflect the new category slug
        if let Err(e) = sakka_db::posts::rename_category(&state.pool, &space, &slug, &final_slug).await {
            eprintln!("DB rename_category failed: {}", e);
        }
        sakka_git::try_commit_async(
            state.project_dir.clone(),
            format!("Rename category {}/{} to {}/{}", space, slug, space, final_slug),
        ).await;
    } else {
        sakka_git::try_commit_async(
            state.project_dir.clone(),
            format!("Update category {}/{}", space, slug),
        ).await;
    }

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let resource = format!("{}/{}", space, final_slug);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::CATEGORY_UPDATE,
            Some("category"), Some(&resource), None, None,
        ).await;
    });

    Ok(Json(CategoryInfo {
        slug: final_slug,
        name,
        description,
        icon: existing.icon,
        color: existing.color,
        post_count,
    }))
}

/// Ensure the "general" category exists in a space directory, creating it
/// if missing.  Used as a fallback destination when deleting categories.
fn ensure_general(space_dir: &std::path::Path) -> Result<std::path::PathBuf, ApiError> {
    let general_dir = space_dir.join("general");
    if !general_dir.exists() {
        std::fs::create_dir_all(&general_dir)?;
        let config = sakka_content::content::category::CategoryConfig {
            name: "General".to_string(),
            description: None,
            icon: None,
            color: None,
        };
        std::fs::write(
            general_dir.join("_category.toml"),
            toml::to_string_pretty(&config)
                .map_err(|e| anyhow::anyhow!("Failed to serialize category config: {}", e))?,
        )?;
    }
    Ok(general_dir)
}

/// Move `.typ` files from `src_dir` matching the given slugs to `dest_dir`.
/// Returns the number of files moved.
fn move_posts_by_slug(
    src_dir: &std::path::Path,
    dest_dir: &std::path::Path,
    slugs: &[String],
) -> Result<usize, ApiError> {
    let mut moved = 0;
    for slug in slugs {
        let filename = format!("{}.typ", slug);
        let src = src_dir.join(&filename);
        if !src.exists() {
            continue; // skip missing posts silently
        }
        let dest = dest_dir.join(&filename);
        if dest.exists() {
            return Err(ApiError::conflict(format!(
                "Post '{}' already exists in target category",
                slug
            )));
        }
        std::fs::rename(&src, &dest)?;
        moved += 1;
    }
    Ok(moved)
}

/// Move all remaining `.typ` files from `src_dir` to `dest_dir`.
/// Returns the number of files moved.
fn move_all_remaining_posts(
    src_dir: &std::path::Path,
    dest_dir: &std::path::Path,
) -> Result<usize, ApiError> {
    let mut moved = 0;
    for entry in std::fs::read_dir(src_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("typ") {
            let filename = path.file_name().unwrap();
            let dest = dest_dir.join(filename);
            if dest.exists() {
                return Err(ApiError::conflict(format!(
                    "Post '{}' already exists in target category",
                    filename.to_string_lossy()
                )));
            }
            std::fs::rename(&path, &dest)?;
            moved += 1;
        }
    }
    Ok(moved)
}

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    Json(payload): Json<DeleteCategoryPayload>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_editor_or_admin(&auth_user)?;
    validate_slug(&space)?;
    validate_slug(&slug)?;

    if slug == "general" {
        return Err(ApiError::bad_request(
            "The 'general' category cannot be deleted",
        ));
    }

    let space_dir = state.project_dir.join("content").join(&space);
    if !space_dir.exists() {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }

    let cat_dir = space_dir.join(&slug);
    if !cat_dir.exists() {
        return Err(ApiError::not_found(format!(
            "Category '{}/{}' not found",
            space, slug
        )));
    }

    let mut moved_to_target = 0usize;

    // 1. Move selected posts to the chosen target (if any)
    if !payload.selected_posts.is_empty() {
        for slug in &payload.selected_posts {
            validate_slug(slug)?;
        }
        if let Some(ref target_cat) = payload.target_category {
            let target_space_slug = payload.target_space.as_deref().unwrap_or(&space);
            validate_slug(target_space_slug)?;
            validate_slug(target_cat)?;

            let target_dir = state
                .project_dir
                .join("content")
                .join(target_space_slug)
                .join(target_cat);
            if !target_dir.exists() {
                return Err(ApiError::not_found(format!(
                    "Target category '{}/{}' not found",
                    target_space_slug, target_cat
                )));
            }

            moved_to_target =
                move_posts_by_slug(&cat_dir, &target_dir, &payload.selected_posts)?;

            // Update DB index for the moved posts
            if let Err(e) = sakka_db::posts::move_category_posts(
                &state.pool, &space, &slug, target_space_slug, target_cat,
            ).await {
                eprintln!("DB move_category_posts (to target) failed: {}", e);
            }
        }
    }

    // 2. Move all remaining posts to "general" in the same space
    let general_dir = ensure_general(&space_dir)?;
    let moved_to_general = move_all_remaining_posts(&cat_dir, &general_dir)?;

    // Update DB index for posts moved to general (same space)
    if moved_to_general > 0 {
        if let Err(e) = sakka_db::posts::move_category_posts(
            &state.pool, &space, &slug, &space, "general",
        ).await {
            eprintln!("DB move_category_posts (to general) failed: {}", e);
        }
    }

    // 3. Remove the now-empty category directory
    std::fs::remove_dir_all(&cat_dir)?;

    sakka_git::try_commit_async(
        state.project_dir.clone(),
        format!(
            "Delete category {}/{} ({} to target, {} to general)",
            space, slug, moved_to_target, moved_to_general
        ),
    ).await;

    crate::builder::build_async(state.project_dir.clone(), state.output_dir.clone(), false, state.pool.clone())
        .await
        .map_err(|e| anyhow::anyhow!("Category deleted but rebuild failed: {}", e))?;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let resource = format!("{}/{}", space, slug);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::CATEGORY_DELETE,
            Some("category"), Some(&resource), None, None,
        ).await;
    });

    Ok(Json(serde_json::json!({
        "deleted": slug,
        "moved_to_target": moved_to_target,
        "moved_to_general": moved_to_general
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_post(dir: &std::path::Path, slug: &str) {
        std::fs::write(
            dir.join(format!("{}.typ", slug)),
            format!("---\ntitle = \"{}\"\ndate = \"2024-01-01\"\n---\n= {}\n", slug, slug),
        )
        .unwrap();
    }

    #[test]
    fn count_posts_empty_dir() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(count_posts(tmp.path()), 0);
    }

    #[test]
    fn count_posts_ignores_non_typ() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("readme.md"), "hi").unwrap();
        std::fs::write(tmp.path().join("_category.toml"), "name = \"X\"").unwrap();
        make_post(tmp.path(), "real-post");
        assert_eq!(count_posts(tmp.path()), 1);
    }

    #[test]
    fn count_posts_counts_all_typ() {
        let tmp = TempDir::new().unwrap();
        make_post(tmp.path(), "a");
        make_post(tmp.path(), "b");
        make_post(tmp.path(), "c");
        assert_eq!(count_posts(tmp.path()), 3);
    }

    #[test]
    fn count_posts_nonexistent_dir() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(count_posts(&tmp.path().join("nope")), 0);
    }

    #[test]
    fn ensure_general_creates_dir_and_config() {
        let tmp = TempDir::new().unwrap();
        let result = ensure_general(tmp.path()).unwrap();
        assert_eq!(result, tmp.path().join("general"));
        assert!(result.exists());
        let config = std::fs::read_to_string(result.join("_category.toml")).unwrap();
        assert!(config.contains("General"));
    }

    #[test]
    fn ensure_general_idempotent() {
        let tmp = TempDir::new().unwrap();
        ensure_general(tmp.path()).unwrap();
        // Write a custom config to prove it doesn't overwrite
        std::fs::write(
            tmp.path().join("general").join("_category.toml"),
            "name = \"Custom\"\n",
        )
        .unwrap();
        ensure_general(tmp.path()).unwrap();
        let config =
            std::fs::read_to_string(tmp.path().join("general").join("_category.toml")).unwrap();
        assert!(config.contains("Custom"));
    }

    #[test]
    fn move_posts_by_slug_moves_selected() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "alpha");
        make_post(&src, "beta");
        make_post(&src, "gamma");

        let moved = move_posts_by_slug(
            &src,
            &dest,
            &["alpha".into(), "gamma".into()],
        )
        .unwrap();

        assert_eq!(moved, 2);
        assert!(dest.join("alpha.typ").exists());
        assert!(dest.join("gamma.typ").exists());
        assert!(!src.join("alpha.typ").exists());
        assert!(src.join("beta.typ").exists()); // not moved
    }

    #[test]
    fn move_posts_by_slug_skips_missing() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "exists");

        let moved =
            move_posts_by_slug(&src, &dest, &["exists".into(), "nope".into()]).unwrap();
        assert_eq!(moved, 1);
    }

    #[test]
    fn move_posts_by_slug_conflict() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "dup");
        make_post(&dest, "dup");

        let result = move_posts_by_slug(&src, &dest, &["dup".into()]);
        assert!(result.is_err());
    }

    #[test]
    fn move_all_remaining_posts_moves_typ_only() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "a");
        make_post(&src, "b");
        std::fs::write(src.join("_category.toml"), "name = \"X\"").unwrap();

        let moved = move_all_remaining_posts(&src, &dest).unwrap();
        assert_eq!(moved, 2);
        assert!(dest.join("a.typ").exists());
        assert!(dest.join("b.typ").exists());
        // Non-typ file stays
        assert!(src.join("_category.toml").exists());
    }

    #[test]
    fn move_all_remaining_conflict() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "conflict");
        make_post(&dest, "conflict");

        let result = move_all_remaining_posts(&src, &dest);
        assert!(result.is_err());
    }
}
