//! Who may reach a space, post or media file, as SQL text over columns.
//!
//! Each function returns a boolean SQL expression built only from the column
//! and expression names the caller passes. Nothing is bound, so the text drops
//! into any query. `uid` is an SQL expression for the caller's user id, `NULL`
//! for an anonymous caller. The expressions match the request-time rules in
//! the engine's `api::access` module, which a parity test checks.
//!
//! Every role list accepts the legacy `admin` role value. A system admin gets
//! nothing from the system role. Per-post grants are a bitfield SQL cannot
//! test, so a private post reachable only by a grant or a share link is left
//! out: a listing built on these errs on the hidden side.

/// Every per-space role, the legacy `admin` value included.
const ANY_ROLE: &str = "'reader','author','editor','space-admin','admin'";
/// Per-space roles that may write, the legacy `admin` value included.
const WRITE_ROLE: &str = "'author','editor','space-admin','admin'";

/// A publication time that is absent or already past.
#[cfg(feature = "sqlite")]
fn due(publish_at: &str) -> String {
    format!("({publish_at} IS NULL OR julianday({publish_at}) <= julianday('now'))")
}
#[cfg(feature = "postgres")]
fn due(publish_at: &str) -> String {
    format!("({publish_at} IS NULL OR {publish_at}::timestamptz <= NOW())")
}

fn role_in(uid: &str, space: &str, roles: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM space_permissions reach_role \
         WHERE reach_role.space_slug = {space} AND reach_role.user_id = {uid} \
         AND reach_role.role IN ({roles}))"
    )
}

/// `uid` may read the space whose slug is `slug`: it exists, and it is public
/// or unlisted, or `uid` holds a role in it.
pub fn space(uid: &str, slug: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM spaces reach_space WHERE reach_space.slug = {slug} \
         AND (reach_space.visibility IN ('public','unlisted') OR {}))",
        role_in(uid, "reach_space.slug", ANY_ROLE)
    )
}

/// `uid` may read the `posts` row aliased `p`: its space is readable, and it
/// is published, public or unlisted, and due; or `uid` wrote it; or it is a
/// draft shared with `uid`.
pub fn post(uid: &str, p: &str) -> String {
    format!(
        "({space} AND (({p}.draft = FALSE AND {p}.visibility IN ('public','unlisted') AND {due}) \
         OR {p}.author_id = {uid} OR {share}))",
        space = space(uid, &format!("{p}.space")),
        due = due(&format!("{p}.publish_at")),
        share = draft_share(uid, p),
    )
}

/// As [`post`], for a listing that offers posts to discover: an unlisted post
/// also needs a role in its space.
pub fn discover_post(uid: &str, p: &str) -> String {
    format!(
        "({space} AND (({p}.draft = FALSE AND ({p}.visibility = 'public' \
         OR ({p}.visibility = 'unlisted' AND {member})) AND {due}) \
         OR {p}.author_id = {uid} OR {share}))",
        space = space(uid, &format!("{p}.space")),
        member = role_in(uid, &format!("{p}.space"), ANY_ROLE),
        due = due(&format!("{p}.publish_at")),
        share = draft_share(uid, p),
    )
}

fn draft_share(uid: &str, p: &str) -> String {
    format!(
        "({p}.draft = TRUE AND EXISTS (SELECT 1 FROM post_shares reach_share \
         WHERE reach_share.user_id = {uid} AND reach_share.space_slug = {p}.space \
         AND reach_share.category_slug = {p}.category AND reach_share.post_slug = {p}.slug))"
    )
}

/// `uid` may read the `media` row aliased `m`, stored in the space whose slug
/// is `space` (`NULL` for an upload outside any space). A file without the
/// private flag needs its space readable. A private file needs any role in a
/// private space or a write role in a readable one; a private upload outside
/// any space only its uploader.
pub fn media(uid: &str, m: &str, space: &str) -> String {
    let private_ok = format!(
        "EXISTS (SELECT 1 FROM spaces reach_media_space WHERE reach_media_space.slug = {space} \
         AND CASE WHEN reach_media_space.visibility IN ('public','unlisted') THEN {write} \
         ELSE {any} END)",
        write = role_in(uid, "reach_media_space.slug", WRITE_ROLE),
        any = role_in(uid, "reach_media_space.slug", ANY_ROLE),
    );
    format!(
        "(CASE WHEN {space} IS NULL THEN ({m}.is_private = FALSE OR {m}.uploaded_by = {uid}) \
         ELSE ({space_ok} AND ({m}.is_private = FALSE OR {private_ok})) END)",
        space_ok = self::space(uid, space),
    )
}
