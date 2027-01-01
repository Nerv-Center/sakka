use std::collections::HashSet;
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};

use crate::api::access::{RefusedPosts, require_space_read};
use crate::api::auth::AuthUser;
use crate::serve::AppState;
use axum::http::HeaderMap;
use sakka_db::categories::CategoryRow;

use super::{ApiError, validate_media_filename, validate_new_slug, validate_slug};

#[derive(Serialize, schemars::JsonSchema)]
pub struct CategoryInfo {
    slug: String,
    name: String,
    description: Option<String>,
    icon: Option<String>,
    color: Option<String>,
    post_count: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(default)]
    deleting: bool,
}

/// Response for `DELETE /spaces/:space/categories/:slug` — how many of the
/// category's posts were relocated to the caller's chosen target category
/// versus the "general" fallback.
#[derive(Serialize, schemars::JsonSchema)]
pub struct CategoryDeleteResponse {
    pub deleted: String,
    pub moved_to_target: usize,
    pub moved_to_general: usize,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct CategoryDeletionStarted {
    pub deletion: sakka_db::category_deletions::CategoryDeletion,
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

/// Count reader-listed posts without loading their potentially large bodies.
fn listed_frontmatter(
    path: &std::path::Path,
) -> Option<sakka_content::content::frontmatter::Frontmatter> {
    use std::io::{BufRead, Read};

    const MAX_FRONTMATTER_BYTES: u64 = 64 * 1024;
    let file = std::fs::File::open(path).ok()?;
    let mut header = String::new();
    let mut opened = false;
    for line in std::io::BufReader::new(file.take(MAX_FRONTMATTER_BYTES)).lines() {
        let line = line.ok()?;
        let delimiter = line.trim() == "---";
        header.push_str(&line);
        header.push('\n');
        if delimiter {
            if opened {
                return sakka_content::content::frontmatter::parse_frontmatter(&header)
                    .ok()
                    .map(|(frontmatter, _)| frontmatter);
            }
            opened = true;
        }
    }
    None
}

/// How many posts in `dir`, the directory of `category`, the reader lists.
fn count_posts(dir: &std::path::Path, category: &str, refused: &RefusedPosts) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    let path = e.path();
                    if path.extension().and_then(|ext| ext.to_str()) != Some("typ") {
                        return false;
                    }
                    let slug = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                    listed_frontmatter(&path).is_some_and(|fm| {
                        super::posts::is_publicly_listed(&fm, refused, category, slug)
                    })
                })
                .count()
        })
        .unwrap_or(0)
}

/// Validate a category `color` at the write boundary. It is interpolated raw
/// into an inline `style="--cat-color: {{ color }}"` on the public wiki index,
/// where Tera's autoescape does not neutralise `; : ( )` — so an unvalidated
/// value is a stored CSS-injection vector settable by any SpaceWrite principal.
/// Mirrors the `bg_color` rule: a hex color or a bare CSS color name only
/// (empty is a clear, mapped to NULL by the caller).
fn validate_category_color(color: &str) -> Result<(), ApiError> {
    let ok = color.is_empty()
        || (color.starts_with('#')
            && color.len() >= 4
            && color.len() <= 9
            && color[1..].chars().all(|c| c.is_ascii_hexdigit()))
        || color.chars().all(|c| c.is_ascii_alphabetic());
    if ok {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "color must be a hex color like #21bc6b or a CSS color name",
        ))
    }
}

fn info_from_row(row: &CategoryRow, post_count: usize) -> CategoryInfo {
    CategoryInfo {
        slug: row.slug.clone(),
        name: row.name.clone(),
        description: row.description.clone(),
        icon: row.icon.clone(),
        color: row.color.clone(),
        post_count,
        deleting: false,
    }
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Path(space): Path<String>,
    headers: HeaderMap,
    origin: crate::api::RequestOrigin,
) -> Result<Json<Vec<CategoryInfo>>, ApiError> {
    validate_slug(&space)?;

    // Space visibility gate: private spaces return 404 to anonymous/unprivileged callers.
    // This also verifies the space exists (returns 404 for missing spaces too).
    let auth_user = crate::api::posts::try_extract_auth(&state, origin.0, &headers).await;
    require_space_read(&state, auth_user.as_ref(), &space).await?;
    let deleting = match &auth_user {
        Some(user)
            if crate::api::require_space_write(&state.pool, user, &space)
                .await
                .is_ok() =>
        {
            sakka_db::category_deletions::deleting_categories(&state.pool, &space).await?
        }
        _ => HashSet::new(),
    };

    let rows = sakka_db::categories::list(&state.pool, &space).await?;
    let space_dir = state.project_dir.join("content").join(&space);

    let slugs: Vec<_> = rows.iter().map(|row| row.slug.clone()).collect();
    let refused = RefusedPosts::in_space(&state.pool, &space).await?;
    let counts = tokio::task::spawn_blocking(move || {
        slugs
            .iter()
            .map(|slug| count_posts(&space_dir.join(slug), slug, &refused))
            .collect::<Vec<_>>()
    })
    .await?;
    let categories = rows
        .iter()
        .zip(counts)
        .map(|(row, post_count)| {
            let mut info = info_from_row(row, post_count);
            info.deleting = deleting.contains(&row.slug);
            info
        })
        .collect();

    Ok(Json(categories))
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path(space): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<CreateCategory>,
) -> Result<Json<CategoryInfo>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&space)?;

        let slug = sakka_content::identifier::slug_from_name(&payload.name);
        if slug.is_empty() {
            return Err(ApiError::bad_request(
                "Name resolves to empty slug after sanitization",
            ));
        }
        validate_new_slug(&slug)?;

        if !sakka_db::spaces::exists(&state.pool, &space).await? {
            return Err(ApiError::not_found(format!("Space '{}' not found", space)));
        }
        if sakka_db::categories::exists(&state.pool, &space, &slug).await? {
            return Err(ApiError::conflict(format!(
                "Category '{}' already exists",
                slug
            )));
        }

        if let Some(ref icon) = payload.icon
            && !icon.is_empty()
        {
            validate_media_filename(icon)?;
        }
        if let Some(ref color) = payload.color {
            validate_category_color(color)?;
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
        let mut tx = super::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            None,
        )
        .await?;
        sakka_db::categories::insert_in(&mut tx, &row).await?;
        sakka_db::audit::log_in(
            &mut tx,
            auth_user.account_id(),
            sakka_db::audit::actions::CATEGORY_CREATE,
            Some("category"),
            Some(&format!("{space}/{slug}")),
            None,
            None,
        )
        .await?;

        let cat_dir = state.project_dir.join("content").join(&space).join(&slug);
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        operation.mkdir(&cat_dir).await?;
        operation.finish(tx.commit().await).await?;

        super::commit_for_space(
            &state,
            &space,
            vec![],
            format!("Create category {}/{}", space, slug),
        )
        .await;

        Ok(Json(info_from_row(&row, 0)))
    })
    .await
}

pub async fn update(
    State(state): State<Arc<AppState>>,
    Extension(auth_user): Extension<AuthUser>,
    Path((space, slug)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<UpdateCategory>,
) -> Result<Json<CategoryInfo>, ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        validate_slug(&space)?;
        validate_slug(&slug)?;

        let mut tx = super::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &space,
            None,
        )
        .await?;
        let mut row = sakka_db::categories::get_in(&mut tx, &space, &slug)
            .await?
            .ok_or_else(|| {
                ApiError::not_found(format!("Category '{}/{}' not found", space, slug))
            })?;

        // Only a new name renames the category. Other edits keep the stored
        // slug, including one made before slugs were cut to fit.
        let name_changed = payload.name.as_ref().is_some_and(|name| *name != row.name);
        if sakka_db::category_deletions::unended_in(&mut tx, &space, &slug)
            .await?
            .is_some()
        {
            return Err(ApiError::conflict("This category is being deleted"));
        }
        if name_changed
            && sakka_db::category_deletions::unended_into_in(&mut tx, &space, &slug).await?
        {
            return Err(ApiError::conflict(
                "This category is the destination of a delete in progress",
            ));
        }
        // Apply updates
        if let Some(ref name) = payload.name {
            row.name = name.clone();
        }
        if let Some(ref desc) = payload.description {
            row.description = if desc.is_empty() {
                None
            } else {
                Some(desc.clone())
            };
        }
        if let Some(ref icon) = payload.icon {
            if !icon.is_empty() {
                validate_media_filename(icon)?;
            }
            row.icon = if icon.is_empty() {
                None
            } else {
                Some(icon.clone())
            };
        }
        if let Some(ref color) = payload.color {
            validate_category_color(color)?;
            row.color = if color.is_empty() {
                None
            } else {
                Some(color.clone())
            };
        }

        let new_slug = if slug == "general" || !name_changed {
            slug.clone()
        } else {
            sakka_content::identifier::slug_from_name(&row.name)
        };
        if new_slug.is_empty() {
            return Err(ApiError::bad_request(
                "Name resolves to empty slug after sanitization",
            ));
        }
        if new_slug == slug {
            validate_slug(&new_slug)?;
        } else {
            validate_new_slug(&new_slug)?;
        }
        let space_dir = state.project_dir.join("content").join(&space);
        let old_dir = space_dir.join(&slug);
        let new_dir = space_dir.join(&new_slug);
        let renamed = new_slug != slug;
        if renamed {
            if new_dir.exists() {
                return Err(ApiError::conflict("A category already occupies that URL"));
            }
            sakka_db::categories::rename_in(&mut tx, &space, &slug, &new_slug)
                .await
                .map_err(|error| {
                    if sakka_db::categories::rename_waits_for_publication(&error) {
                        state.build_queue.build_background();
                    }
                    match sakka_db::categories::rename_conflict_message(&error) {
                        Some(message) => ApiError::conflict(message),
                        None => ApiError::from(error),
                    }
                })?;
        }
        row.slug = new_slug.clone();
        sakka_db::categories::update_in(&mut tx, &space, &new_slug, &row).await?;
        sakka_db::audit::log_in(
            &mut tx,
            auth_user.account_id(),
            sakka_db::audit::actions::CATEGORY_UPDATE,
            Some("category"),
            Some(&format!("{space}/{new_slug}")),
            None,
            None,
        )
        .await?;
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        if renamed && old_dir.exists() {
            operation.move_path(&old_dir, &new_dir).await?;
        }
        let guard = operation.finish_and_hold(tx.commit().await).await?;
        let codename = sakka_db::spaces::get(&state.pool, &space)
            .await
            .ok()
            .flatten()
            .and_then(|row| row.git_remote);
        let post_count = async {
            let refused = RefusedPosts::in_space(&state.pool, &space).await?;
            tokio::task::spawn_blocking(move || count_posts(&new_dir, &new_slug, &refused))
                .await
                .map_err(ApiError::from)
        }
        .await;
        drop(guard);

        // The committed update needs its mirror request even if the response count failed.
        if let Some(codename) = codename {
            let message = if renamed {
                format!("Rename category {space}/{slug} to {space}/{}", row.slug)
            } else {
                format!("Update category {space}/{slug}")
            };
            state
                .commit_queue
                .commit_to_codename_fire_and_forget(codename, vec![], message);
        }

        Ok(Json(info_from_row(&row, post_count?)))
    })
    .await
}

mod deletion;
#[cfg(test)]
mod record_tests;
#[cfg(test)]
pub(crate) use deletion::CategoryDeletionCount;
pub use deletion::delete;
pub(crate) use deletion::drive;
#[cfg(test)]
pub(crate) use deletion::step::{BatchLimits, set_test_limits};
#[cfg(test)]
pub(crate) use deletion::{FOLDER_ENTRIES_READ, run_deletions_to_end, run_once};
pub use deletion::{count_deletion, keep_deletion, list_deletions, resume_deletion, stop_deletion};

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// A space with a `news` category whose `held` post the caller will serve.
    #[cfg(unix)]
    async fn held_category(space: &str) -> (TempDir, Arc<AppState>, std::path::PathBuf) {
        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
        crate::api::rbac_http_test::seed_space(&pool, tmp.path(), space, "public").await;
        for slug in ["general", "news"] {
            sakka_db::categories::insert(
                &pool,
                &sakka_db::categories::CategoryRow {
                    space: space.into(),
                    slug: slug.into(),
                    name: slug.into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: 0,
                },
            )
            .await
            .unwrap();
        }
        let news = tmp.path().join("content").join(space).join("news");
        std::fs::create_dir_all(&news).unwrap();
        (tmp, state, news.join("held.typ"))
    }

    #[cfg(unix)]
    const HELD_POST: &[u8] = b"---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n";

    /// Category reads wait for post sources without holding the runtime thread.
    #[cfg(unix)]
    #[tokio::test]
    async fn category_listing_counts_posts_off_the_runtime_thread() {
        let (_tmp, state, post) = held_category("held-list-cats").await;
        let request = list(
            State(state),
            Path("held-list-cats".into()),
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        );
        let categories = crate::test_fifo::assert_reads_off_runtime(&post, HELD_POST, request)
            .await
            .unwrap();
        let news = categories.iter().find(|c| c.slug == "news").unwrap();
        assert_eq!(news.post_count, 1);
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
            if !src.exists() {
                continue;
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

    fn make_post(dir: &std::path::Path, slug: &str) {
        std::fs::write(
            dir.join(format!("{}.typ", slug)),
            format!(
                "---\ntitle = \"{}\"\ndate = \"2024-01-01\"\n---\n= {}\n",
                slug, slug
            ),
        )
        .unwrap();
    }

    fn count(dir: &std::path::Path) -> usize {
        count_posts(dir, "news", &RefusedPosts::default())
    }

    #[test]
    fn count_posts_empty_dir() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(count(tmp.path()), 0);
    }

    #[test]
    fn count_posts_ignores_non_typ() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("readme.md"), "hi").unwrap();
        make_post(tmp.path(), "real-post");
        assert_eq!(count(tmp.path()), 1);
    }

    #[test]
    fn count_posts_counts_all_typ() {
        let tmp = TempDir::new().unwrap();
        make_post(tmp.path(), "a");
        make_post(tmp.path(), "b");
        make_post(tmp.path(), "c");
        assert_eq!(count(tmp.path()), 3);
    }

    #[test]
    fn count_posts_nonexistent_dir() {
        let tmp = TempDir::new().unwrap();
        assert_eq!(count(&tmp.path().join("nope")), 0);
    }

    #[test]
    fn count_posts_bounds_frontmatter_read() {
        let tmp = TempDir::new().unwrap();
        let title = "a".repeat(128 * 1024);
        std::fs::write(
            tmp.path().join("oversized.typ"),
            format!("---\ntitle = \"{title}\"\ndate = \"2024-01-01\"\n---\n= Body\n"),
        )
        .unwrap();
        assert_eq!(count(tmp.path()), 0);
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

    #[test]
    fn validate_rejects_css_injection_in_color() {
        // The category color is interpolated raw into `style="--cat-color: {{ color }}"`
        // on the public wiki index; autoescape does not cover `; : ( )`, so a value
        // carrying those is a stored CSS-injection and must be rejected at write.
        assert!(validate_category_color("red;background:url(https://attacker.test/x)").is_err());
        assert!(validate_category_color("#1a2b3c;position:fixed").is_err());
        assert!(validate_category_color("rgb(1,2,3)").is_err()); // parens not allowed, like bg_color
        // Valid forms pass.
        assert!(validate_category_color("#21bc6b").is_ok());
        assert!(validate_category_color("#abc").is_ok());
        assert!(validate_category_color("rebeccapurple").is_ok());
        assert!(validate_category_color("").is_ok()); // empty = clear
    }

    // ── Handler-level guards ──────────────────────────────────────────

    /// Prove that deleting the "general" category is rejected at the
    /// handler level with 400 Bad Request.
    #[tokio::test]
    async fn delete_general_category_is_rejected() {
        use crate::api::auth::AuthUser;

        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);

        let user_id = sakka_db::users::create(
            &state.pool,
            "admin1",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();

        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: "blog".into(),
                name: "Blog".into(),
                description: None,
                theme: None,
                space_type: "blog".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: "public".parse().unwrap(),
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();

        sakka_db::categories::insert(
            &state.pool,
            &sakka_db::categories::CategoryRow {
                space: "blog".into(),
                slug: "general".into(),
                name: "General".into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await
        .unwrap();

        // Grant space-admin so the auth_user.id is valid for the audit log path.
        sakka_db::permissions::set(&state.pool, user_id, "blog", "space-admin")
            .await
            .unwrap();

        let user = AuthUser {
            id: user_id,
            username: "admin1".into(),
            role: "admin".into(),
        };

        let result = delete(
            State(state),
            Extension(user),
            Path(("blog".into(), "general".into())),
            HeaderMap::new(),
            Json(DeleteCategoryPayload::default()),
        )
        .await;

        let err = result.expect_err("delete general must be rejected");
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);
    }

    // ── Space permission regression tests ─────────────────────────────

    // category_create_bypasses_space_write_permission was a regression test for
    // the handler-level require_space_write gate. That gate is now enforced by
    // the enforce_policy middleware (SpaceWrite). The per-space denial scenario
    // is covered by the rbac_http_test suite (categories_no_role_private_space_gets_404
    // and related tests). Handler-level unit tests call the handler directly,
    // bypassing the middleware stack, so they cannot test middleware-enforced gates.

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

        let tmp = TempDir::new().unwrap();
        let pool = sakka_db::test_support::pool().await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);

        let user_id = sakka_db::users::create(
            &state.pool,
            "cascade_admin",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::permissions::set(&state.pool, user_id, "test", "space-admin")
            .await
            .unwrap();

        // Seed the space
        sakka_db::spaces::insert(
            &state.pool,
            &sakka_db::spaces::SpaceRow {
                slug: "test".into(),
                name: "Test".into(),
                description: None,
                theme: None,
                space_type: "wiki".into(),
                layout: None,
                sections_json: None,
                cover: None,
                cover_remix_id: None,
                visibility: "public".parse().unwrap(),
                default_visibility: None,
                default_license: None,
                sort_order: 0,
                backend_name: None,
                git_remote: None,
                cover_video: None,
                card_label: None,
                accent_color: None,
                card_source: None,
                card_animation: None,
            },
        )
        .await
        .unwrap();

        // Seed cat-a and cat-b
        for cat_slug in ["cat-a", "cat-b"] {
            sakka_db::categories::insert(
                &state.pool,
                &sakka_db::categories::CategoryRow {
                    space: "test".into(),
                    slug: cat_slug.into(),
                    name: cat_slug.into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: 0,
                },
            )
            .await
            .unwrap();

            std::fs::create_dir_all(tmp.path().join("content").join("test").join(cat_slug))
                .unwrap();
        }

        // Seed `parent` in cat-a (top-level, no parent)
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::PostRow {
                space: "test".into(),
                category: "cat-a".into(),
                slug: "parent".into(),
                title: "Parent".into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: sakka_content::content::post_visibility::PostVisibility::Public,
                publish_at: None,
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 0,
                author_id: None,
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();

        // Seed `child` in cat-b with parent pointing at cat-a/parent
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::PostRow {
                space: "test".into(),
                category: "cat-b".into(),
                slug: "child".into(),
                title: "Child".into(),
                date: "2026-01-01".into(),
                summary: None,
                draft: false,
                sticky: false,
                visibility: sakka_content::content::post_visibility::PostVisibility::Public,
                publish_at: None,
                content_type: "post".into(),
                parent_category: Some("cat-a".into()),
                parent_slug: Some("parent".into()),
                tags: "[]".into(),
                file_mtime: 0,
                author_id: None,
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();

        // PATCH cat-a → rename to "cat-a-v2" (driven by the name change).
        let user = AuthUser {
            id: user_id,
            username: "cascade_admin".into(),
            role: "admin".into(),
        };
        let session = sakka_auth::generate_token();
        sakka_db::sessions::create(&state.pool, &session, user_id, 3600)
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            format!("sakka_session={session}").parse().unwrap(),
        );
        let result = update(
            State(state.clone()),
            Extension(user),
            Path(("test".into(), "cat-a".into())),
            headers,
            Json(UpdateCategory {
                name: Some("cat-a-v2".into()),
                description: None,
                icon: None,
                color: None,
            }),
        )
        .await;
        assert!(
            result.is_ok(),
            "category rename must succeed: {:?}",
            result.err()
        );

        // Verify the child's parent_category was retargeted to "cat-a-v2".
        // children_of looks up by parent_category + parent_slug — if cascade
        // ran, the child must now resolve under (cat-a-v2, parent), NOT
        // (cat-a, parent).
        let children = sakka_db::posts::children_of(&state.pool, "test", "cat-a-v2", "parent")
            .await
            .expect("children_of must succeed");
        assert!(
            children.iter().any(|r| r.slug == "child"),
            "cascade_category_rename must retarget child's parent_category to \
             cat-a-v2; got children: {:?}",
            children.iter().map(|r| &r.slug).collect::<Vec<_>>()
        );

        // And the child must NOT appear under the old name anymore.
        let stale = sakka_db::posts::children_of(&state.pool, "test", "cat-a", "parent")
            .await
            .expect("children_of (old) must succeed");
        assert!(
            stale.is_empty(),
            "no child must remain under the pre-rename parent_category; got: {:?}",
            stale.iter().map(|r| &r.slug).collect::<Vec<_>>()
        );
    }
}
