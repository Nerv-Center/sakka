use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::Json;
use serde::{Deserialize, Serialize};

use axum::http::HeaderMap;
use crate::api::access::require_space_read;
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use sakka_db::categories::CategoryRow;

use super::{require_editor_or_admin, require_space_write, validate_media_filename, validate_slug, ApiError};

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
    #[serde(default)]
    selected_posts: Vec<String>,
    target_space: Option<String>,
    target_category: Option<String>,
}

/// Count .typ files in a directory.
fn count_posts(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.path().extension().and_then(|ext| ext.to_str()) == Some("typ")
                })
                .count()
        })
        .unwrap_or(0)
}

fn info_from_row(row: &CategoryRow, post_count: usize) -> CategoryInfo {
    CategoryInfo {
        slug: row.slug.clone(),
        name: row.name.clone(),
        description: row.description.clone(),
        icon: row.icon.clone(),
        color: row.color.clone(),
        post_count,
    }
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Vec<CategoryInfo>>, ApiError> {
    validate_slug(&space)?;

    // Space visibility gate: private spaces return 404 to anonymous/unprivileged callers.
    // This also verifies the space exists (returns 404 for missing spaces too).
    let auth_user = crate::api::posts::try_extract_auth(&state, &headers).await;
    require_space_read(&state, auth_user.as_ref(), &space).await?;

    let rows = sakka_db::categories::list(&state.pool, &space).await?;
    let space_dir = state.project_dir.join("content").join(&space);

    let categories = rows
        .iter()
        .map(|row| {
            let post_count = count_posts(&space_dir.join(&row.slug));
            info_from_row(row, post_count)
        })
        .collect();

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
    require_space_write(&state.pool, &auth_user, &space).await?;

    let slug = slug::slugify(&payload.name);
    if slug.is_empty() {
        return Err(ApiError::bad_request("Name resolves to empty slug after sanitization"));
    }
    validate_slug(&slug)?;

    if !sakka_db::spaces::exists(&state.pool, &space).await? {
        return Err(ApiError::not_found(format!("Space '{}' not found", space)));
    }
    if sakka_db::categories::exists(&state.pool, &space, &slug).await? {
        return Err(ApiError::conflict(format!("Category '{}' already exists", slug)));
    }

    if let Some(ref icon) = payload.icon {
        if !icon.is_empty() { validate_media_filename(icon)?; }
    }

    let row = CategoryRow {
        space: space.clone(),
        slug: slug.clone(),
        name: payload.name.clone(),
        description: payload.description.clone(),
        icon: payload.icon.clone(),
        color: payload.color.clone(),
        sort_order: 0,
    };
    sakka_db::categories::insert(&state.pool, &row).await?;

    // Create content directory (posts are filesystem-based)
    let cat_dir = state.project_dir.join("content").join(&space).join(&slug);
    std::fs::create_dir_all(&cat_dir)?;

    super::commit_for_space(&state, &space, vec![], format!("Create category {}/{}", space, slug)).await;

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let resource = format!("{}/{}", space, slug);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::CATEGORY_CREATE,
            Some("category"), Some(&resource), None, None,
        ).await;
    });

    Ok(Json(info_from_row(&row, 0)))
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
    require_space_write(&state.pool, &auth_user, &space).await?;

    let mut row = sakka_db::categories::get(&state.pool, &space, &slug)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("Category '{}/{}' not found", space, slug)))?;

    // Apply updates
    if let Some(ref name) = payload.name { row.name = name.clone(); }
    if let Some(ref desc) = payload.description {
        row.description = if desc.is_empty() { None } else { Some(desc.clone()) };
    }
    if let Some(ref icon) = payload.icon {
        if !icon.is_empty() { validate_media_filename(icon)?; }
        row.icon = if icon.is_empty() { None } else { Some(icon.clone()) };
    }
    if let Some(ref color) = payload.color {
        row.color = if color.is_empty() { None } else { Some(color.clone()) };
    }

    // Handle slug rename (except "general" which is protected)
    let new_slug = slug::slugify(&row.name);
    if new_slug.is_empty() {
        return Err(ApiError::bad_request("Name resolves to empty slug after sanitization"));
    }
    validate_slug(&new_slug)?;

    let final_slug = if slug == "general" {
        "general".to_string()
    } else if new_slug != slug {
        // Check target doesn't exist
        if sakka_db::categories::exists(&state.pool, &space, &new_slug).await? {
            return Err(ApiError::conflict(format!("Category '{}' already exists", new_slug)));
        }

        // Rename filesystem directory
        let space_dir = state.project_dir.join("content").join(&space);
        let old_dir = space_dir.join(&slug);
        let new_dir = space_dir.join(&new_slug);
        if old_dir.exists() {
            std::fs::rename(&old_dir, &new_dir)?;
        }

        // Rename in DB
        sakka_db::categories::rename(&state.pool, &space, &slug, &new_slug).await?;

        // Update posts index
        if let Err(e) = sakka_db::posts::rename_category(&state.pool, &space, &slug, &new_slug).await {
            eprintln!("DB rename_category failed: {}", e);
        }

        // Phase-2 wiki: retarget any cross-category wiki children whose
        // parent_category points at the old slug.  NOT in the same
        // transaction as the rename itself — a crash between the two
        // would leave children with a dangling parent_category until
        // sync_from_dir reconciles.  Acceptable narrow window; matches
        // the cascade_slug_rename pattern in posts.rs.
        if let Err(e) = sakka_db::posts::cascade_category_rename(
            &state.pool, &space, &slug, &new_slug,
        ).await {
            eprintln!("cascade_category_rename failed: {}", e);
        }

        new_slug
    } else {
        slug.clone()
    };

    // Update row in DB (with final slug)
    row.slug = final_slug.clone();
    sakka_db::categories::update(&state.pool, &space, &final_slug, &row).await?;

    super::commit_for_space(&state, &space, vec![], if final_slug != slug {
            format!("Rename category {}/{} to {}/{}", space, slug, space, final_slug)
        } else {
            format!("Update category {}/{}", space, slug)
        },
    ).await;

    let cat_dir = state.project_dir.join("content").join(&space).join(&final_slug);
    let post_count = count_posts(&cat_dir);

    let pool = state.pool.clone();
    let uid = auth_user.id;
    let resource = format!("{}/{}", space, final_slug);
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool, Some(uid), sakka_db::audit::actions::CATEGORY_UPDATE,
            Some("category"), Some(&resource), None, None,
        ).await;
    });

    Ok(Json(info_from_row(&row, post_count)))
}

/// Ensure the "general" category exists in a space, creating it in both
/// DB and filesystem if missing.
async fn ensure_general(state: &AppState, space: &str) -> Result<std::path::PathBuf, ApiError> {
    let space_dir = state.project_dir.join("content").join(space);
    let general_dir = space_dir.join("general");

    if !sakka_db::categories::exists(&state.pool, space, "general").await? {
        sakka_db::categories::insert(&state.pool, &CategoryRow {
            space: space.into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        }).await?;
    }

    if !general_dir.exists() {
        std::fs::create_dir_all(&general_dir)?;
    }

    Ok(general_dir)
}

/// Move `.typ` files from `src_dir` matching the given slugs to `dest_dir`.
fn move_posts_by_slug(
    src_dir: &std::path::Path,
    dest_dir: &std::path::Path,
    slugs: &[String],
) -> Result<usize, ApiError> {
    let mut moved = 0;
    for slug in slugs {
        let filename = format!("{}.typ", slug);
        let src = src_dir.join(&filename);
        if !src.exists() { continue; }
        let dest = dest_dir.join(&filename);
        if dest.exists() {
            return Err(ApiError::conflict(format!(
                "Post '{}' already exists in target category", slug
            )));
        }
        std::fs::rename(&src, &dest)?;
        moved += 1;
    }
    Ok(moved)
}

/// Move all remaining `.typ` files from `src_dir` to `dest_dir`.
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
    require_space_write(&state.pool, &auth_user, &space).await?;

    if slug == "general" {
        return Err(ApiError::bad_request("The 'general' category cannot be deleted"));
    }

    if !sakka_db::categories::exists(&state.pool, &space, &slug).await? {
        return Err(ApiError::not_found(format!("Category '{}/{}' not found", space, slug)));
    }

    let space_dir = state.project_dir.join("content").join(&space);
    let cat_dir = space_dir.join(&slug);

    let mut moved_to_target = 0usize;

    // 1. Move selected posts to chosen target
    if !payload.selected_posts.is_empty() {
        for s in &payload.selected_posts { validate_slug(s)?; }
        if let Some(ref target_cat) = payload.target_category {
            let target_space_slug = payload.target_space.as_deref().unwrap_or(&space);
            validate_slug(target_space_slug)?;
            validate_slug(target_cat)?;

            let target_dir = state.project_dir.join("content").join(target_space_slug).join(target_cat);
            if !target_dir.exists() {
                return Err(ApiError::not_found(format!(
                    "Target category '{}/{}' not found", target_space_slug, target_cat
                )));
            }

            moved_to_target = move_posts_by_slug(&cat_dir, &target_dir, &payload.selected_posts)?;

            if let Err(e) = sakka_db::posts::move_category_posts(
                &state.pool, &space, &slug, target_space_slug, target_cat,
            ).await {
                eprintln!("DB move_category_posts (to target) failed: {}", e);
            }
        }
    }

    // 2. Move remaining posts to "general"
    let general_dir = ensure_general(&state, &space).await?;
    let moved_to_general = if cat_dir.exists() {
        move_all_remaining_posts(&cat_dir, &general_dir)?
    } else {
        0
    };

    if moved_to_general > 0
        && let Err(e) = sakka_db::posts::move_category_posts(
            &state.pool, &space, &slug, &space, "general",
        ).await {
            eprintln!("DB move_category_posts (to general) failed: {}", e);
        }

    // 3. Remove category from DB and filesystem
    sakka_db::categories::delete(&state.pool, &space, &slug).await?;
    if cat_dir.exists() {
        std::fs::remove_dir_all(&cat_dir)?;
    }

    super::commit_for_space(&state, &space, vec![], format!("Delete category {}/{} ({} to target, {} to general)", space, slug, moved_to_target, moved_to_general),
    ).await;

    state.build_queue.build_background();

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
        ).unwrap();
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
    fn move_posts_by_slug_moves_selected() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "alpha");
        make_post(&src, "beta");

        let moved = move_posts_by_slug(&src, &dest, &["alpha".into()]).unwrap();
        assert_eq!(moved, 1);
        assert!(dest.join("alpha.typ").exists());
        assert!(src.join("beta.typ").exists());
    }

    #[test]
    fn move_posts_by_slug_skips_missing() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        let moved = move_posts_by_slug(&src, &dest, &["nope".into()]).unwrap();
        assert_eq!(moved, 0);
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

        assert!(move_posts_by_slug(&src, &dest, &["dup".into()]).is_err());
    }

    #[test]
    fn move_all_remaining_moves_typ_only() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dest = tmp.path().join("dest");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dest).unwrap();

        make_post(&src, "a");
        std::fs::write(src.join("readme.md"), "hi").unwrap();

        let moved = move_all_remaining_posts(&src, &dest).unwrap();
        assert_eq!(moved, 1);
        assert!(src.join("readme.md").exists());
    }

    // ── Handler-level guards ──────────────────────────────────────────

    /// Prove that deleting the "general" category is rejected at the
    /// handler level with 400 Bad Request.
    #[tokio::test]
    async fn delete_general_category_is_rejected() {
        use crate::api::auth::AuthUser;
        use sakka_media as media;
        use sakka_security::rate_limit::RateLimiter;
        use std::time::Duration;

        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::init_in_memory().await.unwrap();
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(), tmp.path(),
        ).unwrap();
        let state = Arc::new(crate::serve::AppState {
            project_dir:       tmp.path().to_path_buf(),
            output_dir:        tmp.path().join("public"),
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend:   "local".into(),
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(1)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap().rp_name("Test").build().unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.path().to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.path().to_path_buf(), tmp.path().to_path_buf(), pool.clone()),
        });

        let user_id = sakka_db::users::create(
            &state.pool, "admin1", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();

        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "blog".into(),
            name: "Blog".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_display: None,
            cover_remix_id: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
        }).await.unwrap();

        sakka_db::categories::insert(&state.pool, &sakka_db::categories::CategoryRow {
            space: "blog".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        }).await.unwrap();

        // Grant the admin space-admin so require_space_write passes.
        // After the write-path RBAC fix, explicit per-space role is required.
        sakka_db::permissions::set(&state.pool, user_id, "blog", "space-admin").await.unwrap();

        let user = AuthUser { id: user_id, username: "admin1".into(), role: "admin".into() };

        let result = delete(
            State(state),
            Extension(user),
            Path(("blog".into(), "general".into())),
            Json(DeleteCategoryPayload::default()),
        ).await;

        let err = result.err().expect("delete general must be rejected");
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    // ── Space permission regression tests ─────────────────────────────

    /// Prove that category `create` does NOT enforce space write permissions.
    ///
    /// An editor restricted to "allowed" calls the create handler on
    /// space "restricted". The handler should return 403 but doesn't —
    /// it only checks the global role (editor), not space-level access.
    #[tokio::test]
    async fn category_create_bypasses_space_write_permission() {
        use crate::api::auth::AuthUser;
        use sakka_media as media;
        use sakka_security::rate_limit::RateLimiter;
        use std::time::Duration;

        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::init_in_memory().await.unwrap();
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(), tmp.path(),
        ).unwrap();
        let state = Arc::new(crate::serve::AppState {
            project_dir:       tmp.path().to_path_buf(),
            output_dir:        tmp.path().join("public"),
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend:   "local".into(),
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(1)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap().rp_name("Test").build().unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.path().to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.path().to_path_buf(), tmp.path().to_path_buf(), pool.clone()),
        });

        let user_id = sakka_db::users::create(
            &state.pool, "editor1", "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        ).await.unwrap();

        // Restrict editor to "allowed" only
        sakka_db::permissions::set(&state.pool, user_id, "allowed", "editor").await.unwrap();

        // The "restricted" space must exist in DB for the create handler
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "restricted".into(),
            name: "Restricted".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_display: None,
            cover_remix_id: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
        }).await.unwrap();

        // Create content dir so the handler can create the category dir
        std::fs::create_dir_all(tmp.path().join("content").join("restricted")).unwrap();

        let user = AuthUser { id: user_id, username: "editor1".into(), role: "editor".into() };

        let result = create(
            State(state),
            Extension(user),
            Path("restricted".into()),
            Json(CreateCategory {
                name: "Exploited".into(),
                description: None,
                icon: None,
                color: None,
            }),
        ).await;

        let err = result.err().expect("should be rejected");
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN,
            "category create must return 403 for restricted space, got {}", err.0);
    }

    // ── cascade_category_rename wiring ────────────────────────────────

    /// Renaming a category must retarget any cross-category wiki children
    /// whose `parent_category` pointed at the old slug.  Without the
    /// `cascade_category_rename` call in `update`, the child's
    /// `parent_category` would dangle at "cat-a" until `sync_from_dir`
    /// reconciles from frontmatter.
    ///
    /// Flow:
    /// 1. Seed cat-a and cat-b in space "test".
    /// 2. Seed `parent` in cat-a (top-level).
    /// 3. Seed `child` in cat-b with parent_category="cat-a", parent_slug="parent".
    /// 4. PATCH cat-a → rename to cat-a-v2.
    /// 5. Verify child's parent_category is now "cat-a-v2".
    #[tokio::test]
    async fn category_rename_cascades_parent_category() {
        use crate::api::auth::AuthUser;
        use sakka_media as media;
        use sakka_security::rate_limit::RateLimiter;
        use std::time::Duration;

        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::init_in_memory().await.unwrap();
        let media_backends = media::create_backends(
            &sakka_content::config::MediaConfig::default(), tmp.path(),
        ).unwrap();
        let state = Arc::new(crate::serve::AppState {
            project_dir:       tmp.path().to_path_buf(),
            output_dir:        tmp.path().join("public"),
            api_token_hash:    None,
            instance_host:     None,
            share_secret:      "test-share-secret".into(),
            is_https:          false,
            media_backends,
            default_backend:   "local".into(),
            rate_limiter:      RateLimiter::new(100, Duration::from_secs(60)),
            auth_rate_limiter:  RateLimiter::new(100, Duration::from_secs(60)),
            write_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
            login_backoff:     Arc::new(sakka_security::login_backoff::LoginBackoff::new(Duration::from_secs(60), Duration::from_secs(1800), 100)),
            package_cache:     Arc::new(crate::api::packages::PackageCache::new()),
            session_cache:     Arc::new(crate::serve::SessionCache::new()),
            pool: pool.clone(),
            lsp_semaphore:     Arc::new(tokio::sync::Semaphore::new(1)),
            conversion_semaphore: Arc::new(tokio::sync::Semaphore::new(4)),
            lsp_tickets:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn: {
                let origin = url::Url::parse("http://localhost:8080").unwrap();
                Arc::new(
                    webauthn_rs::prelude::WebauthnBuilder::new("localhost", &origin)
                        .unwrap().rp_name("Test").build().unwrap(),
                )
            },
            webauthn_reg_states:  Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            webauthn_auth_states: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_providers:      Vec::new(),
            oidc_states:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            oidc_exchange_codes: Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            mfa_pending:         Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            totp_pending:        Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            preview_store:       Arc::new(tokio::sync::Mutex::new(std::collections::HashMap::new())),
            ip_reputation:       None,
            firewall_pool:       sakka_db::firewall::init_in_memory().await.unwrap(),
            crawler_cache:       Arc::new(tokio::sync::RwLock::new(crate::serve::CrawlerCache {
                flags: sakka_security::crawlers::CrawlerFlags::from_policy(sakka_security::crawlers::CrawlerPolicy::Standard),
                honeypot_ips: Default::default(),
            })),
            firewall_cache:      Arc::new(tokio::sync::RwLock::new(sakka_db::firewall::FirewallSnapshot::empty())),
            commit_queue: sakka_git::CommitQueue::spawn(tmp.path().to_path_buf(), std::time::Duration::from_millis(10)),
            build_queue: crate::builder::BuildQueue::new(tmp.path().to_path_buf(), tmp.path().to_path_buf(), pool.clone()),
        });

        let user_id = sakka_db::users::create(
            &state.pool, "cascade_admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        ).await.unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "test", "space-admin").await.unwrap();

        // Seed the space
        sakka_db::spaces::insert(&state.pool, &sakka_db::spaces::SpaceRow {
            slug: "test".into(),
            name: "Test".into(),
            description: None,
            theme: None,
            space_type: "wiki".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_display: None,
            cover_remix_id: None,
            visibility: "public".into(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
        }).await.unwrap();

        // Seed cat-a and cat-b
        for cat_slug in ["cat-a", "cat-b"] {
            sakka_db::categories::insert(&state.pool, &sakka_db::categories::CategoryRow {
                space: "test".into(),
                slug: cat_slug.into(),
                name: cat_slug.into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            }).await.unwrap();

            std::fs::create_dir_all(
                tmp.path().join("content").join("test").join(cat_slug),
            ).unwrap();
        }

        // Seed `parent` in cat-a (top-level, no parent)
        sakka_db::posts::upsert(&state.pool, &sakka_db::posts::PostRow {
            space:           "test".into(),
            category:        "cat-a".into(),
            slug:            "parent".into(),
            title:           "Parent".into(),
            date:            "2026-01-01".into(),
            summary:         None,
            draft:           false,
            sticky:          false,
            visibility:      "public".into(),
            publish_at:      None,
            content_type:    "post".into(),
            parent_category: None,
            parent_slug:     None,
            tags:            "[]".into(),
            file_mtime:      0,
            author_id:       None,
            license:         None,
            cover:           None,
        }).await.unwrap();

        // Seed `child` in cat-b with parent pointing at cat-a/parent
        sakka_db::posts::upsert(&state.pool, &sakka_db::posts::PostRow {
            space:           "test".into(),
            category:        "cat-b".into(),
            slug:            "child".into(),
            title:           "Child".into(),
            date:            "2026-01-01".into(),
            summary:         None,
            draft:           false,
            sticky:          false,
            visibility:      "public".into(),
            publish_at:      None,
            content_type:    "post".into(),
            parent_category: Some("cat-a".into()),
            parent_slug:     Some("parent".into()),
            tags:            "[]".into(),
            file_mtime:      0,
            author_id:       None,
            license:         None,
            cover:           None,
        }).await.unwrap();

        // PATCH cat-a → rename to "cat-a-v2" (driven by the name change).
        let user = AuthUser { id: user_id, username: "cascade_admin".into(), role: "admin".into() };
        let result = update(
            State(state.clone()),
            Extension(user),
            Path(("test".into(), "cat-a".into())),
            Json(UpdateCategory {
                name: Some("cat-a-v2".into()),
                description: None,
                icon: None,
                color: None,
            }),
        ).await;
        assert!(result.is_ok(), "category rename must succeed: {:?}", result.err().map(|e| e.0));

        // Verify the child's parent_category was retargeted to "cat-a-v2".
        // children_of looks up by parent_category + parent_slug — if cascade
        // ran, the child must now resolve under (cat-a-v2, parent), NOT
        // (cat-a, parent).
        let children = sakka_db::posts::children_of(
            &state.pool, "test", "cat-a-v2", "parent",
        ).await.expect("children_of must succeed");
        assert!(
            children.iter().any(|r| r.slug == "child"),
            "cascade_category_rename must retarget child's parent_category to \
             cat-a-v2; got children: {:?}",
            children.iter().map(|r| &r.slug).collect::<Vec<_>>()
        );

        // And the child must NOT appear under the old name anymore.
        let stale = sakka_db::posts::children_of(
            &state.pool, "test", "cat-a", "parent",
        ).await.expect("children_of (old) must succeed");
        assert!(
            stale.is_empty(),
            "no child must remain under the pre-rename parent_category; got: {:?}",
            stale.iter().map(|r| &r.slug).collect::<Vec<_>>()
        );
    }
}
