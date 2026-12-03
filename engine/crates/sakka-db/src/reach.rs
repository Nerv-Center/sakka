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

/// A publication time that is absent, already past, or not a time.
///
/// This is the content parser's rule: only an RFC 3339 time with a `Z` or
/// `+HH:MM`/`-HH:MM` offset, any offset under 24 hours, holds a post back, and
/// text the parser cannot read publishes the post at once. The instant is
/// computed from the digits rather than by the database's own time parser:
/// SQLite reads no offset past 14:59, and a PostgreSQL cast fails the whole
/// query on an offset past 15:59 or on text that is not a time.
///
/// The SQL matches every form the parser accepts and some it refuses. It must
/// never be stricter: a scheduled time it failed to match would count as due
/// before its time. A form the parser refuses but the SQL matches, such as an
/// offset of 24:00 or a 30 February, is compared as a time, so such a post may
/// stay hidden although the parser publishes it.
#[cfg(feature = "sqlite")]
pub(crate) fn due(at: &str) -> String {
    let offset_minutes = format!(
        "CASE WHEN substr({at}, -1) IN ('Z','z') THEN 0 \
         WHEN substr({at}, -6, 1) IN ('+','-','\u{2212}') \
         AND substr({at}, -5) GLOB '[0-9][0-9]:[0-9][0-9]' \
         THEN (CASE substr({at}, -6, 1) WHEN '+' THEN 1 ELSE -1 END) \
         * (CAST(substr({at}, -5, 2) AS INTEGER) * 60 + CAST(substr({at}, -2) AS INTEGER)) END"
    );
    format!(
        "({at} IS NULL OR NOT COALESCE(({at} GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9][Tt ][0-9][0-9]:[0-9][0-9]:[0-9][0-9]*') \
         AND (julianday(substr({at}, 1, 10) || ' ' || substr({at}, 12, 5)) \
         + CAST(substr({at}, 18, 2) AS INTEGER) / 86400.0 - ({offset_minutes}) / 1440.0 \
         > julianday('now')), FALSE))"
    )
}
#[cfg(feature = "postgres")]
pub(crate) fn due(at: &str) -> String {
    // `timestamp + interval` never fails, whatever the digits are; a UTC
    // `timestamp` keeps day arithmetic out of the session time zone.
    format!(
        "({at} IS NULL OR NOT COALESCE(CASE WHEN {at} ~ '{RFC3339}' THEN \
         timestamp '2000-01-01' + make_interval(years => substr({at}, 1, 4)::int - 2000, \
         months => substr({at}, 6, 2)::int - 1, days => substr({at}, 9, 2)::int - 1, \
         hours => substr({at}, 12, 2)::int, mins => substr({at}, 15, 2)::int, \
         secs => substr({at}, 18, 2)::int) \
         - CASE WHEN right({at}, 1) IN ('Z','z') THEN interval '0' \
         ELSE (CASE left(right({at}, 6), 1) WHEN '+' THEN 1 ELSE -1 END) \
         * make_interval(hours => left(right({at}, 5), 2)::int, mins => right({at}, 2)::int) END \
         > NOW() AT TIME ZONE 'UTC' END, FALSE))"
    )
}
/// The text form [`due`] computes an instant from on PostgreSQL.
#[cfg(feature = "postgres")]
const RFC3339: &str = "^[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt ][0-9]{2}:[0-9]{2}:[0-9]{2}(\\.[0-9]+)?([Zz]|[-+\u{2212}][0-9]{2}:[0-9]{2})$";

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

#[cfg(test)]
mod tests;
