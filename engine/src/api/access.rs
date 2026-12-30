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
use sakka_content::content::space_visibility::SpaceVisibility;
use serde::Serialize;

use crate::api::ApiError;
use crate::api::auth::AuthUser;
use crate::serve::AppState;

mod refused_posts;
mod space_scope;
mod visible_post;
pub(crate) mod visible_spaces;

pub(crate) use refused_posts::RefusedPosts;
pub(crate) use space_scope::{Need, SpaceScope};
pub(crate) use visible_post::{
    EditorPost, PostAccess, PostFacts, Purpose, VisiblePost, access_to, post_hidden,
    require_post_in_view, require_post_visible, tells_of_block,
};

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
    let readable = SpaceScope::lookup(&state.pool, auth_user, space_slug)
        .await?
        .is_some();
    #[cfg(test)]
    if readable {
        passed("access::can_read_space", auth_user).await;
    }
    Ok(readable)
}

/// Gates read access to a space: `Ok(())` when the caller can read it, and
/// [`space_hidden`] for a missing space and a private one alike.
pub async fn require_space_read(
    state: &Arc<AppState>,
    auth_user: Option<&AuthUser>,
    space_slug: &str,
) -> Result<(), ApiError> {
    SpaceScope::resolve(&state.pool, auth_user, space_slug).await?;
    #[cfg(test)]
    passed("access::require_space_read", auth_user).await;
    Ok(())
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
        return may_read_private_row(auth_user, row, None);
    };
    if auth_user.is_none() {
        return false;
    }
    let allowed = match SpaceScope::lookup(&state.pool, auth_user, space_slug).await {
        Ok(Some(scope)) => may_read_private_row(auth_user, row, Some(&scope)),
        Ok(None) | Err(_) => false,
    };
    #[cfg(test)]
    if allowed {
        passed("access::can_view_private_media", auth_user).await;
    }
    allowed
}

/// The private-file rule. In a space: any role in a private space, a write
/// role in a readable one. Outside every space (`scope` is `None`): the
/// uploader only.
fn may_read_private_row(
    auth_user: Option<&AuthUser>,
    row: &sakka_db::media::MediaRow,
    scope: Option<&SpaceScope>,
) -> bool {
    match scope {
        Some(scope) => scope.may_read_private_media(),
        None => matches!(
            (auth_user, row.uploaded_by),
            (Some(user), Some(owner_id)) if user.id == owner_id
        ),
    }
}

/// Which rule keeps a media file from a reader.
enum MediaRefusal {
    Space,
    PrivateFile,
}

/// The media read rule. `scope` is the reader's standing in the file's space:
/// `None` for a file outside every space, `Some(None)` for a hidden space.
fn media_refusal(
    auth_user: &AuthUser,
    row: Option<&sakka_db::media::MediaRow>,
    scope: Option<Option<&SpaceScope>>,
) -> Option<MediaRefusal> {
    if matches!(scope, Some(None)) {
        return Some(MediaRefusal::Space);
    }
    let row = row.filter(|row| row.is_private)?;
    (!may_read_private_row(Some(auth_user), row, scope.flatten()))
        .then_some(MediaRefusal::PrivateFile)
}

/// Apply the same space and private-row gates as `/media` before issuing a
/// worker capability or serving an encoded derivative of a source file.
pub(crate) async fn require_media_source_read(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    row: &sakka_db::media::MediaRow,
) -> Result<(), ApiError> {
    require_media_read(state, auth_user, &row.filename, Some(row)).await?;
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
    } else {
        require_media_read(state, auth_user, filename, None).await?;
    }
    #[cfg(test)]
    passed("access::require_media_filename_read", Some(auth_user)).await;
    Ok(())
}

async fn require_media_read(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    filename: &str,
    row: Option<&sakka_db::media::MediaRow>,
) -> Result<(), ApiError> {
    let scope = match sakka_media::scoped_prefix(filename) {
        Some(space) => Some(SpaceScope::lookup(&state.pool, Some(auth_user), space).await?),
        None => None,
    };
    #[cfg(test)]
    if matches!(scope, Some(Some(_))) {
        passed("access::require_space_read", Some(auth_user)).await;
    }
    match media_refusal(auth_user, row, scope.as_ref().map(Option::as_ref)) {
        None => Ok(()),
        Some(MediaRefusal::Space) => Err(space_scope::space_hidden()),
        Some(MediaRefusal::PrivateFile) => Err(ApiError::not_found("Media file not found")),
    }
}

/// Apply the media read gate using the log request's database connection.
pub(crate) async fn media_filename_visible_in(
    reader: &mut sakka_db::logs::LogReader,
    auth_user: &AuthUser,
    filename: &str,
    row: Option<&sakka_db::media::MediaRow>,
) -> anyhow::Result<bool> {
    let filename = row.map_or(filename, |row| row.filename.as_str());
    let scope = match sakka_media::scoped_prefix(filename) {
        Some(slug) => {
            let (space, permission) = reader.space_access(auth_user.id, slug).await?;
            Some(SpaceScope::from_facts(
                Some(auth_user),
                slug,
                space,
                permission,
            ))
        }
        None => None,
    };
    Ok(media_refusal(auth_user, row, scope.as_ref().map(Option::as_ref)).is_none())
}

/// A cover must resolve to a file the writer can read, in the page's space,
/// a space anyone can read, or unscoped media. The file is under `media/` or
/// is a media row on a remote backend; a remote row decides even when
/// `media/` also keeps a copy of it. A publicly readable page
/// cannot select a private media row. Missing and unreadable files give the
/// same 404; `None` and an empty value (which clears the cover) pass.
pub(crate) async fn require_cover_allowed(
    state: &Arc<AppState>,
    auth_user: &AuthUser,
    page_space: &str,
    page_visibility: Option<SpaceVisibility>,
    cover: Option<&str>,
) -> Result<(), ApiError> {
    use crate::media_read::{MediaFacts, MediaRead, ResolveError};
    use sakka_content::media_scope::{CoverSource, cover_source};

    let Some(cover) = cover.filter(|cover| !cover.is_empty()) else {
        return Ok(());
    };
    crate::api::validate_media_filename(cover)?;
    let missing = || ApiError::not_found("Media file not found");
    let refused = || cover_source_refused(cover, page_space);
    let lookup_error = |error| match error {
        ResolveError::InvalidName => refused(),
        ResolveError::NotFound => missing(),
        ResolveError::Io(error) => {
            ApiError::internal_fault(format!("media cover lookup failed: {error}"))
        }
    };
    crate::media_read::validate_name(cover).map_err(lookup_error)?;
    match cover_source(cover, page_space) {
        CoverSource::Unusable => return Err(refused()),
        // Another space must be one anyone can read. One the writer cannot
        // read answers like a missing file, so the answer does not tell
        // whether that space or a file in it exists.
        CoverSource::OtherSpace(space) => {
            let scope = SpaceScope::lookup(&state.pool, Some(auth_user), space)
                .await?
                .ok_or_else(missing)?;
            if !scope.readable_without_role() {
                return Err(refused());
            }
        }
        _ => {}
    }

    // A name with no file under `media/` may still be a row on a remote
    // backend; it passes the same gates under its written name.
    let resolved =
        crate::media_read::resolve_async(state.project_dir.join("media"), cover.to_owned()).await;
    let (name, local) = match resolved {
        Ok(resolved) => (resolved.name, true),
        Err(ResolveError::NotFound) => (cover.to_owned(), false),
        Err(error) => return Err(lookup_error(error)),
    };
    let mut facts = crate::media_read::NameFacts::new(&state.local_media_backends);
    facts.load_space(&state.pool, &name).await?;
    facts.load_rows(&state.pool, &name).await?;
    // A local file whose deciding row names a remote backend (a migration
    // that kept its source copy) is decided as that remote row. Every other
    // local refusal also refuses there: a missing space, a blocked upload.
    let read = match local.then(|| crate::media_read::media_read(&name, &facts)) {
        Some(read @ MediaRead::Readable { .. }) => read,
        _ => crate::media_read::remote_media_read(&name, &facts),
    };
    let MediaRead::Readable {
        space_role,
        private_row,
    } = read
    else {
        return Err(missing());
    };
    require_media_filename_read(state, auth_user, &name, facts.selected_row())
        .await
        .map_err(|error| {
            if error.status() == axum::http::StatusCode::NOT_FOUND {
                missing()
            } else {
                error
            }
        })?;

    require_cover_scope(cover, page_space, space_role.as_deref())?;
    // A file of the page's space already loaded that space's visibility.
    let page_is_readable = match page_visibility {
        Some(visibility) => visibility.is_readable_without_role(),
        None if sakka_media::scoped_prefix(&name) == Some(page_space) => facts
            .space_visibility(page_space)
            .is_some_and(SpaceVisibility::is_readable_without_role),
        None => sakka_db::spaces::get(&state.pool, page_space)
            .await?
            .is_some_and(|row| row.visibility.is_readable_without_role()),
    };
    if page_is_readable && private_row.is_some() {
        return Err(ApiError::bad_request(format!(
            "cover '{cover}' is a private file and space '{page_space}' is readable by anyone"
        )));
    }
    Ok(())
}

fn cover_source_refused(cover: &str, page_space: &str) -> ApiError {
    ApiError::bad_request(format!(
        "cover '{cover}' must be a file of space '{page_space}' or of a space anyone can read"
    ))
}

/// A resolved cover may require its own space's role, but not another space's.
fn require_cover_scope(
    cover: &str,
    page_space: &str,
    space_role: Option<&str>,
) -> Result<(), ApiError> {
    if space_role.is_some_and(|space| space != page_space) {
        return Err(cover_source_refused(cover, page_space));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn a_resolved_cover_may_require_only_its_page_space_role() {
    assert!(require_cover_scope("cover.png", "journal", None).is_ok());
    assert!(require_cover_scope("cover.png", "journal", Some("journal")).is_ok());
    let error = require_cover_scope("cover.png", "journal", Some("library")).unwrap_err();
    assert_eq!(error.status(), axum::http::StatusCode::BAD_REQUEST);
}

// ---------------------------------------------------------------------------
// Post-level helpers
// ---------------------------------------------------------------------------

/// Discoverable posts for an aggregate list in one space. Public posts are
/// visible to everyone who can read the space. Unlisted posts are discoverable
/// by space members, their author and explicit share recipients; knowing an
/// unlisted URL still permits a direct read through [`VisiblePost`]. Drafts,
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

    // Anonymous callers can never read restricted posts (as `access_to`).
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

    async fn author(state: &AppState, name: &str) -> i64 {
        sakka_db::users::create(
            &state.pool,
            name,
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap()
    }

    /// Write `slug` in `docs/general` as a source file and an index row.
    async fn seed(
        state: &AppState,
        project: &std::path::Path,
        slug: &str,
        author_id: i64,
        frontmatter: &str,
    ) {
        let dir = project.join("content/docs/general");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{slug}.typ")),
            format!("---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\n{frontmatter}---\nbody\n"),
        )
        .unwrap();
        create_post_in_db(&state.pool, "docs", "general", slug, author_id).await;
    }

    async fn read(
        state: &Arc<AppState>,
        caller: &AuthUser,
        slug: &str,
    ) -> Result<VisiblePost, ApiError> {
        VisiblePost::resolve(state, Some(caller), "docs", "general", slug, None).await
    }

    /// A draft is author-only. A system admin gets the same 404 as for a post
    /// that does not exist.
    #[tokio::test]
    async fn draft_is_author_only_and_hidden_from_admins() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = author(&state, "alice").await;
        seed(&state, tmp.path(), "secret", author, "draft = true\n").await;

        assert!(read(&state, &user(author, "user"), "secret").await.is_ok());
        let other = read(&state, &user(999, "user"), "secret")
            .await
            .err()
            .unwrap();
        assert_eq!(other.0, axum::http::StatusCode::NOT_FOUND);
        let admin = read(&state, &user(998, "admin"), "secret")
            .await
            .err()
            .unwrap();
        assert_eq!(
            admin.0,
            axum::http::StatusCode::NOT_FOUND,
            "admin must NOT bypass draft author-only"
        );
    }

    /// A published private post without a grant answers like a missing post.
    #[tokio::test]
    async fn published_private_is_404_for_non_author() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = author(&state, "alice").await;
        seed(
            &state,
            tmp.path(),
            "members",
            author,
            "visibility = \"private\"\n",
        )
        .await;

        assert!(read(&state, &user(author, "user"), "members").await.is_ok());
        let err = read(&state, &user(999, "user"), "members")
            .await
            .err()
            .unwrap();
        let missing = read(&state, &user(999, "user"), "absent")
            .await
            .err()
            .unwrap();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
        assert_eq!((err.0, err.1), (missing.0, missing.1));
    }

    #[tokio::test]
    async fn scheduled_post_rejects_stale_draft_share() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = author(&state, "scheduled-author").await;
        let reader = sakka_db::users::create(
            &state.pool,
            "scheduled-reader",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        seed(
            &state,
            tmp.path(),
            "scheduled",
            author,
            "publish_at = \"2099-01-01T00:00:00Z\"\n",
        )
        .await;
        sakka_db::post_shares::add(&state.pool, "docs", "general", "scheduled", reader)
            .await
            .unwrap();

        let denied = read(&state, &user(reader, "user"), "scheduled")
            .await
            .err()
            .unwrap();
        assert_eq!(denied.0, axum::http::StatusCode::NOT_FOUND);
        assert!(
            read(&state, &user(author, "user"), "scheduled")
                .await
                .is_ok()
        );
    }

    /// Text the content parser refuses as a publication time keeps the post
    /// hidden from everyone but its author until it is fixed, as a time still
    /// ahead does. Each text would name a past time if read loosely.
    #[tokio::test]
    async fn unreadable_publication_time_hides_the_post() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = author(&state, "unreadable-author").await;
        for (slug, publish_at) in [
            ("date-only", "2000-01-01"),
            ("no-offset", "2000-01-01T00:00:00"),
            ("not-a-time", "not a time"),
        ] {
            seed(
                &state,
                tmp.path(),
                slug,
                author,
                &format!("publish_at = \"{publish_at}\"\n"),
            )
            .await;
            let hidden = read(&state, &user(999, "user"), slug)
                .await
                .err()
                .unwrap_or_else(|| panic!("{publish_at}: shown to a reader"));
            assert_eq!(hidden.0, axum::http::StatusCode::NOT_FOUND, "{publish_at}");
            assert!(
                VisiblePost::resolve(&state, None, "docs", "general", slug, None)
                    .await
                    .is_err(),
                "{publish_at}: shown to a visitor"
            );
            assert!(
                read(&state, &user(author, "user"), slug).await.is_ok(),
                "{publish_at}: hidden from its author"
            );
        }
    }

    /// A public post is readable by anyone who can read the space.
    #[tokio::test]
    async fn public_post_is_readable_by_anyone() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = author(&state, "alice").await;
        seed(&state, tmp.path(), "hello", author, "").await;

        assert!(read(&state, &user(999, "user"), "hello").await.is_ok());
        assert!(
            VisiblePost::resolve(&state, None, "docs", "general", "hello", None)
                .await
                .is_ok()
        );
    }

    /// A source that no longer parses leaves the index row to decide: a
    /// draft answers like a missing post to everyone but its author.
    #[tokio::test]
    async fn unparsable_draft_is_hidden_like_a_missing_post() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;
        let author = author(&state, "alice").await;
        seed(&state, tmp.path(), "broken", author, "draft = true\n").await;
        let path = tmp.path().join("content/docs/general/broken.typ");
        let source = std::fs::read_to_string(&path).unwrap();
        let (frontmatter, _) =
            sakka_content::content::frontmatter::parse_frontmatter(&source).unwrap();
        let row = sakka_db::posts::row_from_fm(
            "docs",
            "general",
            "broken",
            &frontmatter,
            &path,
            Some(author),
        );
        sakka_db::posts::upsert(&state.pool, &row).await.unwrap();
        std::fs::write(&path, "Not a post source").unwrap();

        let missing = read(&state, &user(999, "user"), "absent")
            .await
            .err()
            .unwrap();
        let hidden = read(&state, &user(999, "user"), "broken")
            .await
            .err()
            .unwrap();
        assert_eq!((hidden.0, &hidden.1), (missing.0, &missing.1));
        let other = require_post_visible(&state, &user(999, "user"), "docs", "general", "broken")
            .await
            .err()
            .unwrap();
        assert_eq!((other.0, other.1), (missing.0, missing.1));
        assert_eq!(
            require_post_visible(&state, &user(author, "user"), "docs", "general", "broken")
                .await
                .unwrap(),
            Some(author)
        );
    }

    /// A post without a current source is missing for everyone, system
    /// admins included: trash restore, not history, recovers it.
    #[tokio::test]
    async fn missing_post_is_404_for_admins() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        create_public_space_in_db(&state.pool, "docs").await;

        for caller in [user(999, "user"), user(998, "admin")] {
            let err = read(&state, &caller, "ghost").await.err().unwrap();
            assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
        }
    }
}
