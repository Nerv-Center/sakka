//! The caller's read of one post, resolved once per request.
//!
//! [`VisiblePost::resolve_for`] is the only constructor. It resolves the space
//! first ([`SpaceScope`]), then loads the post source the reader serves and
//! decides access from it. Every hidden outcome (no source, a draft or a
//! scheduled post the caller did not write, a post whose author, or who
//! scheduled it, lost access before its time, a private post without a grant, a revoked share link)
//! answers the one [`post_hidden`] error, so no route can tell a hidden post
//! from one that never existed. A share token's signature, expiry and post path are
//! checked before any lookup, so a bad token answers the same for every post.
//!
//! A system admin gets no access from the system role, with one exception: the
//! editor opens and saves a public or unlisted post for them while its schedule is
//! blocked and they may write in its space ([`Purpose::Edit`]).

use std::sync::Arc;

use axum::extract::{FromRequestParts, Query, RawPathParams};
use axum::http::request::Parts;
use sakka_content::content::frontmatter::{Frontmatter, parse_frontmatter};
use sakka_content::content::post_visibility::PostVisibility;
use sakka_db::post_documents::PostLocation;

use crate::api::access::SpaceScope;
use crate::api::auth::AuthUser;
use crate::api::posts::{PostAccessQuery, PostSource};
use crate::api::{ApiError, validate_slug};
use crate::serve::AppState;

/// Why the caller may read the post.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PostAccess {
    /// Published, public or unlisted, and due.
    Open,
    /// The caller wrote it.
    Author,
    /// A draft the author shared with the caller by name.
    DraftShare,
    /// A private post the caller holds a per-post grant for.
    Grant,
    /// A private post opened by a current share link.
    ShareToken,
    /// A public or unlisted post whose schedule is blocked, for a site
    /// administrator who may write in its space.
    Blocked,
}

/// What the caller wants of a post.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Load the post into the editor or save it from there.
    Edit,
    /// Everything else, such as its history, its shares, moving or deleting it.
    Read,
}

/// The one answer for a post the caller may not learn about.
pub(crate) fn post_hidden() -> ApiError {
    ApiError::not_found("Post not found")
}

/// What decides who may read a post, from its source or its index row.
pub(crate) struct PostFacts<'a> {
    pub space: &'a str,
    pub category: &'a str,
    pub slug: &'a str,
    pub author_id: Option<i64>,
    pub visibility: PostVisibility,
    pub draft: bool,
    /// Not a draft, but its publication time does not publish it: the time
    /// lies in the future, or the author or who set it lost access before it.
    pub scheduled: bool,
}

/// A share token whose signature, expiry and post path passed. Its nonce is
/// compared with the post's current one, and its link looked up, only after
/// the post is found.
pub(crate) struct ShareClaim {
    nonce: String,
    /// `None` for a token made before links were stored.
    link_id: Option<String>,
}

impl ShareClaim {
    /// Check `token` for the post at `space/category/slug` without a lookup.
    pub(crate) fn verify(
        state: &AppState,
        token: &str,
        space: &str,
        category: &str,
        slug: &str,
    ) -> Result<ShareClaim, ApiError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| ApiError::internal_logged("System clock is set before 1970", error))?
            .as_secs();
        let payload = sakka_auth::share_token::validate_share_token(
            state.share_secret.as_bytes(),
            token,
            now,
        )
        .map_err(|_| ApiError::forbidden("Invalid or expired share token"))?;
        if payload.post_path != format!("{space}/{category}/{slug}") {
            return Err(ApiError::forbidden("Share token is for a different post"));
        }
        Ok(ShareClaim {
            nonce: payload.nonce,
            link_id: payload.link_id,
        })
    }

    /// Whether the token still opens the post `facts` describes: the post's
    /// links were not revoked, and neither was this link.
    async fn is_current(&self, state: &AppState, facts: &PostFacts<'_>) -> Result<bool, ApiError> {
        let nonce = sakka_db::post_access::get_share_nonce(
            &state.pool,
            facts.space,
            facts.category,
            facts.slug,
        )
        .await?;
        if nonce.as_ref() != Some(&self.nonce) {
            return Ok(false);
        }
        match &self.link_id {
            Some(id) => Ok(sakka_db::post_share_links::is_active(&state.pool, id).await?),
            None => Ok(true),
        }
    }
}

/// Decide whether `user` may read the post `facts` describes. `None` means
/// hidden. The caller has resolved the space.
pub(crate) async fn access_to(
    state: &AppState,
    user: Option<&AuthUser>,
    facts: &PostFacts<'_>,
    claim: Option<&ShareClaim>,
) -> Result<Option<PostAccess>, ApiError> {
    let author = user.is_some_and(|user| facts.author_id == Some(user.id));
    let access = if facts.draft || facts.scheduled {
        if author {
            Some(PostAccess::Author)
        } else if let Some(user) = user.filter(|_| facts.draft)
            && sakka_db::post_shares::is_shared_with(
                &state.pool,
                facts.space,
                facts.category,
                facts.slug,
                user.id,
            )
            .await
            .map_err(|e| ApiError::internal_fault(format!("post_shares lookup failed: {e}")))?
        {
            Some(PostAccess::DraftShare)
        } else {
            None
        }
    } else if !facts.visibility.is_readable_without_grant() {
        if author {
            Some(PostAccess::Author)
        } else if let Some(claim) = claim
            && claim.is_current(state, facts).await?
        {
            Some(PostAccess::ShareToken)
        } else if let Some(user) = user
            && let Some(bit) = sakka_db::post_access::get_bit_index(
                &state.pool,
                facts.space,
                facts.category,
                facts.slug,
            )
            .await?
            && sakka_db::post_access::has_access(&state.pool, user.id, bit).await?
        {
            Some(PostAccess::Grant)
        } else {
            None
        }
    } else {
        Some(PostAccess::Open)
    };
    #[cfg(test)]
    if access.is_some()
        && let Some(user) = user
    {
        crate::api::write_after_revocation::check_point("access::access_to", &user.username).await;
    }
    Ok(access)
}

/// A post the caller may see, with its source parsed if it parses.
struct Located {
    parsed: Result<(Frontmatter, String), ApiError>,
    access: PostAccess,
    /// The publication time of the post does not publish it, and the caller is
    /// told so: its author, or a site administrator who may write in the space.
    schedule_blocked: bool,
    author_id: Option<i64>,
    source: PostSource,
}

/// Resolve the space, find the post's source and decide access. A source
/// that no longer parses leaves the decision to the post's index row, so a
/// broken file neither hides the post from its author nor reveals it to
/// anyone else.
async fn locate(
    state: &Arc<AppState>,
    user: Option<&AuthUser>,
    space: &str,
    category: &str,
    slug: &str,
    share_token: Option<&str>,
    purpose: Purpose,
) -> Result<Located, ApiError> {
    validate_slug(space)?;
    validate_slug(category)?;
    validate_slug(slug)?;
    let claim = share_token
        .map(|token| ShareClaim::verify(state, token, space, category, slug))
        .transpose()?;
    SpaceScope::resolve(&state.pool, user, space).await?;
    let (raw, source) = crate::api::posts::read_public_source(state, space, category, slug)
        .await?
        .ok_or_else(post_hidden)?;
    let author_id = sakka_db::posts::find_author_id(&state.pool, space, category, slug)
        .await
        .map_err(|e| ApiError::internal_fault(format!("post author lookup failed: {e}")))?;
    let parsed = parse_frontmatter(&raw).map_err(ApiError::from);
    let (visibility, draft, scheduled) = match &parsed {
        Ok((frontmatter, _)) => (
            frontmatter.visibility,
            frontmatter.draft,
            !frontmatter.draft
                && held_back(
                    state,
                    &post_location(space, category, slug),
                    frontmatter.publish_at.as_deref(),
                )
                .await?,
        ),
        Err(_) => {
            let row = sakka_db::posts::find_post_metadata(&state.pool, space, category, slug)
                .await
                .map_err(|e| ApiError::internal_fault(format!("post lookup failed: {e}")))?
                .ok_or_else(post_hidden)?;
            (row.visibility, row.draft, row.is_scheduled())
        }
    };
    let facts = PostFacts {
        space,
        category,
        slug,
        author_id,
        visibility,
        draft,
        scheduled,
    };
    let access = if let Some(access) = access_to(state, user, &facts, claim.as_ref()).await? {
        access
    } else if purpose == Purpose::Edit
        && let (Ok((frontmatter, _)), Some(user)) = (&parsed, user)
        && visibility.is_readable_without_grant()
        && blocked_for_administrator(
            state,
            user,
            &post_location(space, category, slug),
            frontmatter.publish_at.as_deref(),
        )
        .await?
    {
        PostAccess::Blocked
    } else {
        return Err(post_hidden());
    };
    let schedule_blocked = match (&parsed, user) {
        (Ok((frontmatter, _)), Some(user)) if frontmatter.publish_at.is_some() => {
            tells_of_block(
                &mut *state.pool.acquire().await?,
                user.id,
                access,
                &post_location(space, category, slug),
                frontmatter.publish_at.as_deref(),
            )
            .await?
        }
        _ => false,
    };
    Ok(Located {
        parsed,
        access,
        schedule_blocked,
        author_id,
        source,
    })
}

/// Whether to tell `user`, who may see the post for the reason `access`, that
/// `publish_at`, the publication time in its source, does not publish it.
pub(crate) async fn tells_of_block(
    conn: &mut sakka_db::content_references::Connection,
    user: i64,
    access: PostAccess,
    location: &PostLocation,
    publish_at: Option<&str>,
) -> Result<bool, ApiError> {
    let may_be_told = matches!(
        access,
        PostAccess::Blocked | PostAccess::Author | PostAccess::DraftShare
    );
    if !may_be_told || !refuses_in(&mut *conn, location, publish_at).await? {
        return Ok(false);
    }
    Ok(access == PostAccess::Blocked
        || sakka_db::post_documents::told_when_blocked(&mut *conn, user, location).await?)
}

/// Whether `user` may open the post as an administrator because `publish_at`,
/// the publication time in its source, is blocked.
async fn blocked_for_administrator(
    state: &AppState,
    user: &AuthUser,
    location: &PostLocation,
    publish_at: Option<&str>,
) -> Result<bool, ApiError> {
    Ok(refuses(state, location, publish_at).await?
        && sakka_db::post_documents::blocked_for_administrator(&state.pool, user.id, location)
            .await?)
}

/// Whether the publication time in a post's source keeps it from being public.
/// A time that has passed does not publish the post when its author, or who set
/// the time, lost access before.
async fn held_back(
    state: &AppState,
    location: &PostLocation,
    publish_at: Option<&str>,
) -> Result<bool, ApiError> {
    if sakka_content::content::publish_at::hidden_by_publish_at(publish_at) {
        return Ok(true);
    }
    refuses(state, location, publish_at).await
}

/// Whether the author of the post, or who set its time, lost access before `publish_at`, the
/// publication time in its source, so that the time does not publish it.
async fn refuses(
    state: &AppState,
    location: &PostLocation,
    publish_at: Option<&str>,
) -> Result<bool, ApiError> {
    if publish_at.is_none_or(str::is_empty) {
        return Ok(false);
    }
    refuses_in(&mut *state.pool.acquire().await?, location, publish_at).await
}

/// [`refuses`] on a connection of the caller.
async fn refuses_in(
    conn: &mut sakka_db::content_references::Connection,
    location: &PostLocation,
    publish_at: Option<&str>,
) -> Result<bool, ApiError> {
    if publish_at.is_none_or(str::is_empty) {
        return Ok(false);
    }
    let refused = sakka_db::post_schedules::refused_schedule_at(conn, location).await?;
    Ok(refused.refuses(location, publish_at))
}

fn post_location(space: &str, category: &str, slug: &str) -> PostLocation {
    PostLocation {
        space: space.to_owned(),
        category: category.to_owned(),
        slug: slug.to_owned(),
    }
}

/// Check that `user` may see the post, whether or not its source parses, and
/// return its author.
pub(crate) async fn require_post_visible(
    state: &Arc<AppState>,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
) -> Result<Option<i64>, ApiError> {
    Ok(locate(
        state,
        Some(user),
        space,
        category,
        slug,
        None,
        Purpose::Read,
    )
    .await?
    .author_id)
}

/// The shared gate's check for a route that names a post: the caller may see
/// it for `purpose`, or it is a managed record the document store shows the
/// caller, such as the owner's draft that has no published source yet. Anything
/// else answers like a missing post. Returns why they may see it, or `None` for
/// such a record.
pub(crate) async fn require_post_in_view(
    state: &Arc<AppState>,
    user: &AuthUser,
    space: &str,
    category: &str,
    slug: &str,
    purpose: Purpose,
) -> Result<Option<PostAccess>, ApiError> {
    let hidden = match locate(state, Some(user), space, category, slug, None, purpose).await {
        Ok(located) => return Ok(Some(located.access)),
        Err(error) if error.status() == axum::http::StatusCode::NOT_FOUND => error,
        Err(error) => return Err(error),
    };
    let managed = {
        let mut conn = state.pool.acquire().await?;
        sakka_db::posts::managed_at_in(&mut conn, space, category, slug).await?
    };
    let Some(post) = managed else {
        return Err(hidden);
    };
    use sakka_db::post_documents::{DocumentError, DocumentReader, get_document};
    match get_document(&state.pool, &DocumentReader::new(user.id), &post).await {
        // The owner who lost the write role still knows the record exists;
        // the handler answers what the role allows.
        Ok(_) | Err(DocumentError::Denied) => Ok(None),
        Err(DocumentError::Missing) => Err(hidden),
        Err(error) => Err(crate::api::posts::managed::record_write_error(error)),
    }
}

/// A post the caller may read, with the source the reader serves.
pub(crate) struct VisiblePost {
    frontmatter: Frontmatter,
    body: String,
    access: PostAccess,
    schedule_blocked: bool,
    source: PostSource,
}

impl VisiblePost {
    /// [`Self::resolve_for`] a reader.
    #[cfg(test)]
    pub(crate) async fn resolve(
        state: &Arc<AppState>,
        user: Option<&AuthUser>,
        space: &str,
        category: &str,
        slug: &str,
        share_token: Option<&str>,
    ) -> Result<VisiblePost, ApiError> {
        Self::resolve_for(
            state,
            user,
            space,
            category,
            slug,
            share_token,
            Purpose::Read,
        )
        .await
    }

    /// Resolve the post at `space/category/slug` for `user` (`None` when
    /// anonymous), with an optional share token from the request.
    async fn resolve_for(
        state: &Arc<AppState>,
        user: Option<&AuthUser>,
        space: &str,
        category: &str,
        slug: &str,
        share_token: Option<&str>,
        purpose: Purpose,
    ) -> Result<VisiblePost, ApiError> {
        let located = locate(state, user, space, category, slug, share_token, purpose).await?;
        let (frontmatter, body) = located.parsed?;
        Ok(VisiblePost {
            frontmatter,
            body,
            access: located.access,
            schedule_blocked: located.schedule_blocked,
            source: located.source,
        })
    }

    pub(crate) fn frontmatter(&self) -> &Frontmatter {
        &self.frontmatter
    }

    pub(crate) fn access(&self) -> PostAccess {
        self.access
    }

    /// Whether to tell the caller that the post's publication time does not
    /// publish it.
    pub(crate) fn schedule_blocked(&self) -> bool {
        self.schedule_blocked
    }

    pub(crate) fn source(&self) -> &PostSource {
        &self.source
    }

    pub(crate) fn into_body(self) -> String {
        self.body
    }
}

/// The route's `space`, `category` and `slug` parameters, the signed-in
/// caller if any, and `?token=` for a share link.
impl FromRequestParts<Arc<AppState>> for VisiblePost {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        Self::from_route(parts, state, Purpose::Read).await
    }
}

/// The post of the route for the editor: a [`VisiblePost`], or one a site
/// administrator may open because its schedule is blocked.
pub(crate) struct EditorPost(pub(crate) VisiblePost);

impl FromRequestParts<Arc<AppState>> for EditorPost {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        VisiblePost::from_route(parts, state, Purpose::Edit)
            .await
            .map(Self)
    }
}

impl VisiblePost {
    async fn from_route(
        parts: &mut Parts,
        state: &Arc<AppState>,
        purpose: Purpose,
    ) -> Result<Self, ApiError> {
        let params = RawPathParams::from_request_parts(parts, state)
            .await
            .map_err(|_| post_hidden())?;
        let param = |name: &str| {
            params
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_owned())
                .ok_or_else(post_hidden)
        };
        let (space, category, slug) = (param("space")?, param("category")?, param("slug")?);
        let Query(query) = Query::<PostAccessQuery>::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::bad_request("Invalid query"))?;
        let user = match parts.extensions.get::<AuthUser>() {
            Some(user) => Some(user.clone()),
            None => {
                let origin = crate::api::request_origin(&parts.extensions);
                crate::api::posts::try_extract_auth(state, origin, &parts.headers).await
            }
        };
        Self::resolve_for(
            state,
            user.as_ref(),
            &space,
            &category,
            &slug,
            query.token.as_deref(),
            purpose,
        )
        .await
    }
}
