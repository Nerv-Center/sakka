//! RBAC access helpers for read endpoints.
//!
//! These helpers encode the locked RBAC model:
//! - System tier: `admin` vs everything else (treated as `user`).
//! - Per-space roles: `reader | author | editor | space-admin` (hierarchical).
//! - Space visibility: `public` / `unlisted` → open; `private` → per-space role required.
//! - Post visibility: `public` / `unlisted` → readable if space is accessible;
//!   `private` (draft) → author-only or explicitly shared via `post_shares`.
//!
//! All read endpoints that gate access to space or post data should call these
//! helpers rather than implementing ad-hoc role checks.
//!
//! Note on 404 vs 403: per the model, inaccessible private spaces return 404
//! (not 403) to avoid leaking that the space exists to unprivileged callers.

use std::sync::Arc;

use crate::api::auth::AuthUser;
use crate::api::ApiError;
use crate::serve::AppState;

// ---------------------------------------------------------------------------
// SpaceRole — per-space role enum with ordering
// ---------------------------------------------------------------------------

/// Per-space roles as defined by the locked RBAC model.
/// Hierarchical: `SpaceAdmin` > `Editor` > `Author` > `Reader`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpaceRole {
    Reader    = 0,
    Author    = 1,
    Editor    = 2,
    SpaceAdmin = 3,
}

impl SpaceRole {
    /// Parse a role string from `space_permissions.role`.
    /// Returns `None` for unrecognised values.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "reader"      => Some(Self::Reader),
            "author"      => Some(Self::Author),
            "editor"      => Some(Self::Editor),
            "space-admin" => Some(Self::SpaceAdmin),
            // Legacy values: map to the closest equivalent so existing rows
            // continue to work while the migration to 4-tier is incomplete.
            "admin"       => Some(Self::SpaceAdmin),
            _             => None,
        }
    }

    /// Returns true when this role is at least as privileged as `required`.
    ///
    /// Awaiting consumers from the broader RBAC audit pass — the hierarchy
    /// encoded by `SpaceRole`'s ordering is the canonical "do I have enough
    /// privilege?" check that role-blind sites should converge on.
    #[allow(dead_code)]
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
#[allow(dead_code)]
pub fn is_system_admin(auth_user: &AuthUser) -> bool {
    auth_user.role == "admin"
}

// ---------------------------------------------------------------------------
// Per-space helpers
// ---------------------------------------------------------------------------

/// The user's role in a specific space, or `None` if they have no explicit
/// row in `space_permissions`.
pub async fn user_space_role(
    state:      &AppState,
    auth_user:  &AuthUser,
    space_slug: &str,
) -> Result<Option<SpaceRole>, ApiError> {
    let perm = sakka_db::permissions::get(&state.pool, auth_user.id, space_slug).await
        .map_err(|e| ApiError::internal(format!("space_permissions lookup failed: {e}")))?;

    Ok(perm.and_then(|p| SpaceRole::from_str(&p.role)))
}

/// Gates read access to a space. Returns `Ok(())` when the caller can read,
/// or `Err(ApiError::NotFound)` when they cannot.
///
/// Rules (per the locked RBAC model):
/// - `public`   → always Ok
/// - `unlisted` → Ok (URL-only; readability is implicit)
/// - `private`  → Ok only when the authenticated user has any per-space role
///
/// 404 is deliberately returned (not 403) to avoid revealing the space exists
/// to callers who have no access.
///
/// `auth_user = None` means an unauthenticated caller; a `None` auth user can
/// only read `public` or `unlisted` spaces.
pub async fn require_space_read(
    state:      &Arc<AppState>,
    auth_user:  Option<&AuthUser>,
    space_slug: &str,
) -> Result<(), ApiError> {
    let space = sakka_db::spaces::get(&state.pool, space_slug)
        .await
        .map_err(|e| ApiError::internal(format!("space lookup failed: {e}")))?
        .ok_or_else(|| ApiError::not_found(format!("Space '{space_slug}' not found")))?;

    match space.visibility.as_str() {
        "public" | "unlisted" => Ok(()),
        "private" => {
            // Private space: require an explicit per-space role.
            let user = auth_user.ok_or_else(|| {
                ApiError::not_found(format!("Space '{space_slug}' not found"))
            })?;

            let has_role = sakka_db::permissions::get(&state.pool, user.id, space_slug)
                .await
                .map_err(|e| ApiError::internal(format!("permissions lookup failed: {e}")))?
                .and_then(|p| SpaceRole::from_str(&p.role))
                .is_some();

            if has_role {
                Ok(())
            } else {
                // 404 — do not reveal the space exists.
                Err(ApiError::not_found(format!("Space '{space_slug}' not found")))
            }
        }
        // Treat unrecognised visibility values as private (fail-safe).
        _ => Err(ApiError::not_found(format!("Space '{space_slug}' not found"))),
    }
}

// ---------------------------------------------------------------------------
// Post-level helpers
// ---------------------------------------------------------------------------

/// Slim post metadata needed for access decisions.
/// The caller fills this from frontmatter or the DB `posts` row.
pub struct PostMeta<'a> {
    pub space_slug:    &'a str,
    pub category_slug: &'a str,
    pub slug:          &'a str,
    pub author_id:     Option<i64>,
    /// The post's `visibility` field: "public" | "unlisted" | "private".
    pub visibility:    &'a str,
    /// True when the post is still in draft state.
    pub draft:         bool,
}

/// Returns `true` when the caller can read a specific post.
///
/// Rules (per the locked RBAC model):
/// - `visibility = "public"` or `"unlisted"`, `draft = false`
///   → readable by anyone who can access the space (no extra check here;
///     `require_space_read` has already been called by the handler).
/// - `draft = true` or `visibility = "private"`
///   → readable only when:
///     1. `auth_user.id == post.author_id`, OR
///     2. A `post_shares` row exists for `(space, category, slug, user_id)`.
///   System admin role does NOT bypass this rule.
///
/// Returns `Ok(false)` for access denied (caller should skip/exclude the
/// post). The handler never returns 403/404 from this function — the model
/// wants post lists to silently omit inaccessible items.
pub async fn can_read_post(
    state:     &AppState,
    auth_user: Option<&AuthUser>,
    post:      &PostMeta<'_>,
) -> Result<bool, ApiError> {
    let is_restricted = post.draft || post.visibility == "private";

    if !is_restricted {
        // Public/unlisted non-draft: readable by anyone who has space access.
        return Ok(true);
    }

    // Draft or private post: author-only unless explicitly shared.
    let user = match auth_user {
        Some(u) => u,
        None    => return Ok(false),
    };

    // Author check.
    if let Some(author_id) = post.author_id {
        if author_id == user.id {
            return Ok(true);
        }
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
    .map_err(|e| ApiError::internal(format!("post_shares lookup failed: {e}")))?;

    Ok(shared)
}

/// Batched sibling of [`can_read_post`] for a set of posts that all live in the
/// same `space`.  Applies the **identical** policy — public/unlisted → readable;
/// draft/private → author-only unless explicitly shared — but resolves the two
/// DB-backed checks (author lookup and `post_shares` membership) with at most
/// two queries **total**, instead of two per restricted post.  This collapses
/// the N+1 in the post-list handlers (`list_lightweight`, `list_backlinks`).
///
/// `posts` carries one entry per candidate as `(category, slug, visibility,
/// draft)`.  Returns the set of `(category, slug)` pairs the caller may read.
/// As with `can_read_post`, the space-read gate must already have been enforced
/// by the handler (non-restricted posts are returned as readable unconditionally).
///
/// Keep this in lockstep with [`can_read_post`]: the two encode one policy, and
/// the RBAC HTTP suite asserts they agree (author/non-author/shared/admin).
pub async fn readable_post_keys_in_space(
    state:     &AppState,
    auth_user: Option<&AuthUser>,
    space:     &str,
    posts:     &[(String, String, String, bool)],
) -> Result<std::collections::HashSet<(String, String)>, ApiError> {
    use std::collections::HashSet;
    let mut readable: HashSet<(String, String)> = HashSet::new();

    // Partition into non-restricted (always readable given space access) and
    // restricted (draft/private — need author or share to read).
    let mut restricted: Vec<(&String, &String)> = Vec::new();
    for (category, slug, visibility, draft) in posts {
        if *draft || visibility == "private" {
            restricted.push((category, slug));
        } else {
            readable.insert((category.clone(), slug.clone()));
        }
    }

    if restricted.is_empty() {
        return Ok(readable);
    }

    // Anonymous callers can never read restricted posts (mirrors can_read_post).
    let user = match auth_user {
        Some(u) => u,
        None    => return Ok(readable),
    };

    // Two batched lookups replace the per-post author + share queries.
    let author_keys: Vec<(String, String, String)> = restricted
        .iter()
        .map(|(c, s)| (space.to_string(), (*c).clone(), (*s).clone()))
        .collect();
    let authors = sakka_db::posts::find_author_ids(&state.pool, &author_keys)
        .await
        .map_err(|e| ApiError::internal(format!("author batch lookup failed: {e}")))?;
    let shares = sakka_db::post_shares::shared_keys_for_user(&state.pool, space, user.id)
        .await
        .map_err(|e| ApiError::internal(format!("post_shares batch lookup failed: {e}")))?;

    for (category, slug) in restricted {
        let is_author = authors
            .get(&(space.to_string(), category.clone(), slug.clone()))
            .is_some_and(|id| *id == user.id);
        let is_shared = shares.contains(&(category.clone(), slug.clone()));
        if is_author || is_shared {
            readable.insert((category.clone(), slug.clone()));
        }
    }

    Ok(readable)
}

