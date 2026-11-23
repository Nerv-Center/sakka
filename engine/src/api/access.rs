//! RBAC access helpers for read endpoints.
//!
//! These helpers encode the locked RBAC model:
//! - System tier: `admin` vs everything else (treated as `user`).
//! - Per-space roles: `reader | author | editor | space-admin` (hierarchical).
//! - Space visibility: `public` / `unlisted` → open; `private` → per-space role required.
//! - Post visibility: `public` / `unlisted` → readable if space is accessible;
//!   `private` (draft) → author-only or explicitly shared via `post_shares`.
//!   [`PostVisibility::is_readable_without_grant`] is the one rule; a stored
//!   value other than the three reads as private.
//!
//! All read endpoints that gate access to space or post data should call these
//! helpers rather than implementing ad-hoc role checks.
//!
//! Note on 404 vs 403: per the model, inaccessible private spaces return 404
//! (not 403) to avoid leaking that the space exists to unprivileged callers.

use std::sync::Arc;

use sakka_content::content::post_visibility::PostVisibility;
use serde::Serialize;

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;

// ---------------------------------------------------------------------------
// SpaceRole — per-space role enum with ordering
// ---------------------------------------------------------------------------

/// Per-space roles as defined by the locked RBAC model.
/// Hierarchical: `SpaceAdmin` > `Editor` > `Author` > `Reader`.
///
/// `Serialize`/`JsonSchema` model the wire vocabulary as a closed set —
/// `from_str` below is the single normalization point that keeps a
/// pre-4-tier `"admin"` row from ever reaching a response typed with this
/// enum, so the closed contract holds even against un-migrated data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SpaceRole {
    Reader = 0,
    Author = 1,
    Editor = 2,
    SpaceAdmin = 3,
}

impl SpaceRole {
    /// Parse a role string from `space_permissions.role`.
    /// Returns `None` for unrecognised values.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "reader" => Some(Self::Reader),
            "author" => Some(Self::Author),
            "editor" => Some(Self::Editor),
            "space-admin" => Some(Self::SpaceAdmin),
            // Legacy values: map to the closest equivalent so existing rows
            // continue to work while the migration to 4-tier is incomplete.
            "admin" => Some(Self::SpaceAdmin),
            _ => None,
        }
    }

    /// Returns true when this role is at least as privileged as `required`.
    ///
    /// Awaiting consumers from the broader RBAC audit pass — the hierarchy
    /// encoded by `SpaceRole`'s ordering is the canonical "do I have enough
    /// privilege?" check that role-blind sites should converge on.
    pub fn at_least(self, required: SpaceRole) -> bool {
        self >= required
    }
}

// ---------------------------------------------------------------------------
// System-tier helpers
// ---------------------------------------------------------------------------

/// Returns true only when the user holds the system `admin` role.
///
/// Treats legacy 5-tier roles conservatively: only `"admin"` returns true.
/// The system admin role grants user/settings management capabilities but
/// does NOT auto-grant per-space access or draft visibility.
///
/// Awaiting consumers from the broader RBAC audit pass — call sites that
/// currently inline `auth_user.role == "admin"` should converge on this
/// helper so the system-admin definition lives in one place.
pub fn is_system_admin(auth_user: &AuthUser) -> bool {
    auth_user.role == "admin"
}

/// Record that `user` passed the authority decision named by `label`.
#[cfg(test)]
async fn passed(label: &'static str, user: Option<&AuthUser>) {
    if let Some(user) = user {
        crate::api::write_after_revocation::check_point(label, &user.username).await;
    }
}

// ---------------------------------------------------------------------------
// Per-space helpers
// ---------------------------------------------------------------------------

/// The user's role in a specific space, or `None` if they have no explicit
/// row in `space_permissions`.
pub async fn user_space_role(
    state: &AppState,
    auth_user: &AuthUser,
    space_slug: &str,
) -> Result<Option<SpaceRole>, ApiError> {
    let perm = sakka_db::permissions::get(&state.pool, auth_user.id, space_slug)
        .await
        .map_err(|e| ApiError::internal_fault(format!("space_permissions lookup failed: {e}")))?;

    let role = perm.and_then(|p| SpaceRole::from_str(&p.role));
    #[cfg(test)]
    if role.is_some() {
        passed("access::user_space_role", Some(auth_user)).await;
    }
    Ok(role)
}

/// Whether the caller may change a space's presentation settings.
///
/// Private spaces require explicit space administration. Instance admins
/// retain customization of readable public spaces.
pub async fn can_customize_space(
    state: &AppState,
    auth_user: &AuthUser,
    space_slug: &str,
    role: Option<SpaceRole>,
) -> bool {
    let allowed = (is_system_admin(auth_user)
        && sakka_db::spaces::get(&state.pool, space_slug)
            .await
            .ok()
            .flatten()
            .is_some_and(|space| space.visibility.is_readable_without_role()))
        || (role == Some(SpaceRole::SpaceAdmin)
            && sakka_db::settings::space_admin_customization_allowed(&state.pool, space_slug)
                .await);
    #[cfg(test)]
    if allowed {
        passed("access::can_customize_space", Some(auth_user)).await;
    }
    allowed
}

/// Returns `true` when the caller can READ a space, without erroring on denial.
///
/// Rules (per the locked RBAC model):
/// - `public`   → true
/// - `unlisted` → true (URL-only; readability is implicit)
/// - `private`  → true only when the authenticated user has any per-space role
///
/// A missing space or insufficient access returns `Ok(false)`; a stored
/// visibility that is not one of the three counts as private. Only a DB
/// failure is `Err`. This lets aggregate/list endpoints that touch many spaces
/// silently SKIP a space's posts instead of 404-ing the whole response (e.g. a
/// profile listing contributions across spaces). `auth_user = None` is an
/// unauthenticated caller.
pub async fn can_read_space(
    state: &Arc<AppState>,
    auth_user: Option<&AuthUser>,
    space_slug: &str,
) -> Result<bool, ApiError> {
    let Some(space) = sakka_db::spaces::get(&state.pool, space_slug)
        .await
        .map_err(|e| ApiError::internal_fault(format!("space lookup failed: {e}")))?
    else {
        return Ok(false);
    };

    if space.visibility.is_readable_without_role() {
        #[cfg(test)]
        passed("access::can_read_space", auth_user).await;
        return Ok(true);
    }
    // Private space, which includes a stored value that is not one of the
    // three: require an explicit per-space role.
    let Some(user) = auth_user else {
        return Ok(false);
    };
    let has_role = sakka_db::permissions::get(&state.pool, user.id, space_slug)
        .await
        .map_err(|e| ApiError::internal_fault(format!("permissions lookup failed: {e}")))?
        .and_then(|p| SpaceRole::from_str(&p.role))
        .is_some();
    #[cfg(test)]
    if has_role {
        passed("access::can_read_space", Some(user)).await;
    }
    Ok(has_role)
}

/// Gates read access to a space. Returns `Ok(())` when the caller can read,
/// or `Err(ApiError::NotFound)` when they cannot.
///
/// Thin wrapper over [`can_read_space`]. 404 is deliberately returned (not 403)
/// to avoid revealing the space exists to callers who have no access.
pub async fn require_space_read(
    state: &Arc<AppState>,
    auth_user: Option<&AuthUser>,
    space_slug: &str,
) -> Result<(), ApiError> {
    if can_read_space(state, auth_user, space_slug).await? {
        #[cfg(test)]
        passed("access::require_space_read", auth_user).await;
        Ok(())
    } else {
        // 404 — do not reveal the space exists.
        Err(ApiError::not_found(format!(
            "Space '{space_slug}' not found"
        )))
    }
}

/// Check whether a caller can read a private media file. A system admin has no
/// implicit access to private space files or another user's unscoped upload.
pub(crate) async fn can_view_private_media(
    state: &AppState,
    auth_user: Option<&AuthUser>,
    filename: &str,
    row: &sakka_db::media::MediaRow,
) -> bool {
    let Some(space_slug) = sakka_media::scoped_prefix(filename) else {
        return matches!(
            (auth_user, row.uploaded_by),
            (Some(u), Some(uid)) if u.id == uid,
        );
    };
    let Some(space) = sakka_db::spaces::get(&state.pool, space_slug)
        .await
        .ok()
        .flatten()
    else {
        return false;
    };
    let Some(user) = auth_user else {
        return false;
    };
    let allowed = if !space.visibility.is_readable_without_role() {
        sakka_db::permissions::has_any_role_in_space(&state.pool, user.id, space_slug)
            .await
            .unwrap_or(false)
    } else {
        sakka_db::permissions::has_write_role_in_space(&state.pool, user.id, space_slug)
            .await
            .unwrap_or(false)
    };
    #[cfg(test)]
    if allowed {
        passed("access::can_view_private_media", Some(user)).await;
    }
    allowed
}

/// Apply the same space and private-row gates as `/media` before issuing a
/// worker capability or serving an encoded derivative of a source file.
pub(crate) async fn require_media_source_read(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    row: &sakka_db::media::MediaRow,
) -> Result<(), ApiError> {
    if let Some(space) = sakka_media::scoped_prefix(&row.filename) {
        require_space_read(state, Some(auth_user), space).await?;
    }
    if row.is_private && !can_view_private_media(state, Some(auth_user), &row.filename, row).await {
        return Err(ApiError::not_found("Media file not found"));
    }
    #[cfg(test)]
    passed("access::require_media_source_read", Some(auth_user)).await;
    Ok(())
}

/// Apply the direct-media read gate to indexed and legacy storage names.
pub(crate) async fn require_media_filename_read(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    filename: &str,
    row: Option<&sakka_db::media::MediaRow>,
) -> Result<(), ApiError> {
    if let Some(row) = row {
        require_media_source_read(state, auth_user, row).await?;
    } else if let Some(space) = sakka_media::scoped_prefix(filename) {
        require_space_read(state, Some(auth_user), space).await?;
    }
    #[cfg(test)]
    passed("access::require_media_filename_read", Some(auth_user)).await;
    Ok(())
}

// ---------------------------------------------------------------------------
// Post-level helpers
// ---------------------------------------------------------------------------

/// Slim post metadata needed for access decisions.
/// The caller fills this from frontmatter or the DB `posts` row.
pub struct PostMeta<'a> {
    pub space_slug: &'a str,
    pub category_slug: &'a str,
    pub slug: &'a str,
    pub author_id: Option<i64>,
    pub visibility: PostVisibility,
    /// True when the post is still in draft state.
    pub draft: bool,
}

/// Returns `true` when the caller can read a specific post.
///
/// Rules (per the locked RBAC model):
/// - `visibility = "public"` or `"unlisted"`, `draft = false`
///   → readable by anyone who can access the space (no extra check here;
///   `require_space_read` has already been called by the handler).
/// - `draft = true` → readable by the author or a named draft-share recipient.
/// - published private → readable by the author; published-post grants are
///   checked by the route that serves the post body.
///
/// System admin role does NOT bypass this rule.
///
/// Returns `Ok(false)` for access denied (caller should skip/exclude the
/// post). The handler never returns 403/404 from this function — the model
/// wants post lists to silently omit inaccessible items.
pub async fn can_read_post(
    state: &AppState,
    auth_user: Option<&AuthUser>,
    post: &PostMeta<'_>,
) -> Result<bool, ApiError> {
    let is_restricted = post.draft || !post.visibility.is_readable_without_grant();

    if !is_restricted {
        // Public/unlisted non-draft: readable by anyone who has space access.
        #[cfg(test)]
        passed("access::can_read_post", auth_user).await;
        return Ok(true);
    }

    // Draft or private post: author-only unless explicitly shared.
    let Some(user) = auth_user else {
        return Ok(false);
    };

    // Author check.
    if let Some(author_id) = post.author_id
        && author_id == user.id
    {
        #[cfg(test)]
        passed("access::can_read_post", Some(user)).await;
        return Ok(true);
    }

    // Old share rows cannot authorize published private posts.
    if !post.draft {
        return Ok(false);
    }

    // post_shares check.
    let shared = sakka_db::post_shares::is_shared_with(
        &state.pool,
        post.space_slug,
        post.category_slug,
        post.slug,
        user.id,
    )
    .await
    .map_err(|e| ApiError::internal_fault(format!("post_shares lookup failed: {e}")))?;

    #[cfg(test)]
    if shared {
        passed("access::can_read_post", Some(user)).await;
    }
    Ok(shared)
}

/// Gate read access to a *specific* post for handlers that serve post-derived
/// data outside the main `get_one` path (git history / versions / diffs). The
/// SPACE-read gate must already have passed.
///
/// Mirrors `get_one`'s post-level policy using the post's CURRENT metadata — so
/// a now-private post's history is gated by its current visibility, not by the
/// historical snapshot being viewed:
/// - public / unlisted, non-draft → `Ok` (space access already checked)
/// - draft → author or `post_shares` only; else 404 (don't reveal it exists)
/// - published-private → author only on this history route; else 403
/// - no current DB row (deleted / unindexed) → admin only (a recovery surface;
///   don't expose a vanished draft/private post's content to space readers)
///
/// System admin does NOT bypass the draft/private author rule (except the
/// deleted-post recovery case), per the model.
pub async fn require_post_read(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<(), ApiError> {
    let key = (space.to_string(), category.to_string(), slug.to_string());
    let metas = sakka_db::posts::find_post_metadata_many(&state.pool, std::slice::from_ref(&key))
        .await
        .map_err(|e| ApiError::internal_fault(format!("post metadata lookup failed: {e}")))?;

    let Some(meta) = metas.get(&key) else {
        // No current post row — its history is an admin-only recovery surface.
        return if auth_user.role == "admin" {
            #[cfg(test)]
            passed("access::require_post_read", Some(auth_user)).await;
            Ok(())
        } else {
            Err(ApiError::not_found("Post not found"))
        };
    };

    if !meta.draft
        && super::posts::is_future_publish_at(meta.publish_at.as_deref())
        && meta.author_id != Some(auth_user.id)
    {
        return Err(ApiError::not_found("Post not found"));
    }

    let post = PostMeta {
        space_slug: space,
        category_slug: category,
        slug,
        author_id: meta.author_id,
        visibility: meta.visibility,
        draft: meta.draft || super::posts::is_future_publish_at(meta.publish_at.as_deref()),
    };
    if can_read_post(state, Some(auth_user), &post).await? {
        #[cfg(test)]
        passed("access::require_post_read", Some(auth_user)).await;
        Ok(())
    } else if meta.draft || super::posts::is_future_publish_at(meta.publish_at.as_deref()) {
        // Draft: 404 — don't reveal the draft exists (mirror get_one Gate 1).
        Err(ApiError::not_found("Post not found"))
    } else {
        // Published-private: 403 — exists, caller lacks access (mirror get_one Gate 2).
        Err(ApiError::forbidden("You do not have access to this post"))
    }
}

/// Discoverable posts for an aggregate list in one space. Public posts are
/// visible to everyone who can read the space. Unlisted posts are discoverable
/// by space members, their author and explicit share recipients; knowing an
/// unlisted URL still permits a direct read through [`can_read_post`]. Drafts,
/// private posts and scheduled posts (passed in the `draft` flag by callers)
/// require authorship or a share even for space members. Author and share
/// checks are batched to avoid per-post queries.
///
/// `posts` carries one entry per candidate as `(category, slug, visibility,
/// unpublished)`. Returns the keys the caller may discover. The space-read
/// gate must already have passed.
pub async fn discoverable_post_keys_in_space(
    state: &AppState,
    auth_user: Option<&AuthUser>,
    space: &str,
    posts: &[(String, String, PostVisibility, bool)],
) -> Result<std::collections::HashSet<(String, String)>, ApiError> {
    use std::collections::HashSet;
    let mut readable: HashSet<(String, String)> = HashSet::new();

    // Only query membership when an unlisted candidate needs a discovery
    // decision. A per-space role exposes URL-only posts to collaborators,
    // without making them discoverable to every logged-in account.
    let member = if posts
        .iter()
        .any(|(_, _, visibility, draft)| !draft && *visibility == PostVisibility::Unlisted)
    {
        match auth_user {
            Some(user) => user_space_role(state, user, space).await?.is_some(),
            None => false,
        }
    } else {
        false
    };

    // Partition into discoverable entries and entries requiring author/share.
    let mut restricted: Vec<(&String, &String)> = Vec::new();
    for (category, slug, visibility, draft) in posts {
        if *draft
            || !(visibility.is_listed() || (*visibility == PostVisibility::Unlisted && member))
        {
            restricted.push((category, slug));
        } else {
            readable.insert((category.clone(), slug.clone()));
        }
    }

    if restricted.is_empty() {
        #[cfg(test)]
        passed("access::discoverable_post_keys_in_space", auth_user).await;
        return Ok(readable);
    }

    // Anonymous callers can never read restricted posts (mirrors can_read_post).
    let Some(user) = auth_user else {
        return Ok(readable);
    };

    // Two batched lookups replace the per-post author + share queries.
    let author_keys: Vec<(String, String, String)> = restricted
        .iter()
        .map(|(c, s)| (space.to_string(), (*c).clone(), (*s).clone()))
        .collect();
    let authors = sakka_db::posts::find_author_ids(&state.pool, &author_keys)
        .await
        .map_err(|e| ApiError::internal_fault(format!("author batch lookup failed: {e}")))?;
    let shares = sakka_db::post_shares::shared_keys_for_user(&state.pool, space, user.id)
        .await
        .map_err(|e| ApiError::internal_fault(format!("post_shares batch lookup failed: {e}")))?;

    for (category, slug) in restricted {
        let is_author = authors
            .get(&(space.to_string(), category.clone(), slug.clone()))
            .is_some_and(|id| *id == user.id);
        let is_shared = shares.contains(&(category.clone(), slug.clone()));
        if is_author || is_shared {
            readable.insert((category.clone(), slug.clone()));
        }
    }

    #[cfg(test)]
    passed("access::discoverable_post_keys_in_space", Some(user)).await;
    Ok(readable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::posts::tests::{create_post_in_db, create_public_space_in_db, make_state};
    use tempfile::TempDir;

    fn user(id: i64, role: &str) -> AuthUser {
        AuthUser {
            id,
            username: format!("u{id}"),
            role: role.into(),
        }
    }

    async fn seed(
        pool: &sakka_db::Pool,
        slug: &str,
        author_id: i64,
        draft: bool,
        visibility: PostVisibility,
    ) {
        sakka_db::posts::upsert(
            pool,
            &sakka_db::posts::PostRow {
                space: "docs".into(),
                category: "general".into(),
                slug: slug.into(),
                title: slug.into(),
                date: "2026-01-01".into(),
                summary: None,
                draft,
                sticky: false,
                visibility,
                publish_at: None,
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 0,
                author_id: Some(author_id),
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
    }

    /// A draft's history is author-only — even system admin gets 404 (the model
    /// forbids an existence oracle for drafts). Regression for the git_handler
    /// content leak (H2/H3/H7).
    #[tokio::test]
    async fn require_post_read_draft_is_author_only_404_for_others() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        seed(&state.pool, "secret", author, true, PostVisibility::Private).await;

        assert!(
            require_post_read(&state, &user(author, "user"), "docs", "general", "secret")
                .await
                .is_ok()
        );
        let other = require_post_read(&state, &user(999, "user"), "docs", "general", "secret")
            .await
            .unwrap_err();
        assert_eq!(other.0, axum::http::StatusCode::NOT_FOUND);
        let admin = require_post_read(&state, &user(998, "admin"), "docs", "general", "secret")
            .await
            .unwrap_err();
        assert_eq!(
            admin.0,
            axum::http::StatusCode::NOT_FOUND,
            "admin must NOT bypass draft author-only"
        );
    }

    /// A published-private post exists → 403 (not 404) for a non-author.
    #[tokio::test]
    async fn require_post_read_published_private_is_403_for_non_author() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        seed(
            &state.pool,
            "members",
            author,
            false,
            PostVisibility::Private,
        )
        .await;

        assert!(
            require_post_read(&state, &user(author, "user"), "docs", "general", "members")
                .await
                .is_ok()
        );
        let err = require_post_read(&state, &user(999, "user"), "docs", "general", "members")
            .await
            .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn scheduled_post_history_rejects_stale_draft_share() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = sakka_db::users::create(
            &state.pool,
            "scheduled-author",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let reader = sakka_db::users::create(
            &state.pool,
            "scheduled-reader",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        seed(
            &state.pool,
            "scheduled",
            author,
            false,
            PostVisibility::Public,
        )
        .await;
        sqlx::query(
            "UPDATE posts SET publish_at = '2099-01-01T00:00:00Z' WHERE slug = 'scheduled'",
        )
        .execute(&state.pool)
        .await
        .unwrap();
        sakka_db::post_shares::add(&state.pool, "docs", "general", "scheduled", reader)
            .await
            .unwrap();

        let denied = require_post_read(
            &state,
            &user(reader, "user"),
            "docs",
            "general",
            "scheduled",
        )
        .await
        .unwrap_err();
        assert_eq!(denied.0, axum::http::StatusCode::NOT_FOUND);
        assert!(
            require_post_read(
                &state,
                &user(author, "user"),
                "docs",
                "general",
                "scheduled",
            )
            .await
            .is_ok()
        );
    }

    /// A public post's history is readable by anyone who can read the space.
    #[tokio::test]
    async fn require_post_read_public_ok_for_anyone() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        create_post_in_db(&state.pool, "docs", "general", "hello", author).await;

        assert!(
            require_post_read(&state, &user(999, "user"), "docs", "general", "hello")
                .await
                .is_ok()
        );
    }

    /// No current post row (deleted / unindexed): admin-only recovery surface.
    #[tokio::test]
    async fn require_post_read_missing_post_is_admin_only() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        let err = require_post_read(&state, &user(999, "user"), "docs", "general", "ghost")
            .await
            .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
        assert!(
            require_post_read(&state, &user(998, "admin"), "docs", "general", "ghost")
                .await
                .is_ok(),
            "admin may view history of a deleted/unindexed post",
        );
    }
}
