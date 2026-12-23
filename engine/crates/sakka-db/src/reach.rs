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

/// A publication time that is absent, empty or already past.
///
/// This is the rule of `sakka_content::content::publish_at`: an RFC 3339 time
/// with a `Z` or `+HH:MM`/`-HH:MM` offset under 24 hours, as
/// `sakka_content::dates::parse_rfc3339` reads it, holds a post back until
/// then, and text the parser refuses holds it back until the text is fixed.
/// The SQL accepts exactly the texts the parser accepts and computes the
/// instant from the digits rather than with the database's own time parser:
/// SQLite reads no offset past 14:59, and a PostgreSQL cast fails the whole
/// query on an offset past 15:59 or on text that is not a time.
///
/// The instant is compared in whole seconds, a fraction other than zero
/// rounding it up, so the SQL never counts a post due before the parser does.
/// A post can count as due up to a second after the parser publishes it.
/// Second 60 counts as the next minute's first second, its fraction ignored,
/// as the parser compares it.
pub(crate) fn due(at: &str) -> String {
    due_at(at, NOW)
}

/// The current time, as [`due_at`] compares it: Unix seconds, rounded down.
#[cfg(feature = "sqlite")]
const NOW: &str = "CAST(strftime('%s', 'now') AS INTEGER)";
/// The current time, as [`due_at`] compares it.
#[cfg(feature = "postgres")]
const NOW: &str = "(NOW() AT TIME ZONE 'UTC')";

/// [`due`] at the time `now`, an SQL expression of the same type as [`NOW`].
#[cfg(feature = "sqlite")]
fn due_at(at: &str, now: &str) -> String {
    let number = |from: u8, len: u8| format!("CAST(substr({at}, {from}, {len}) AS INTEGER)");
    let (year, month, day) = (number(1, 4), number(6, 2), number(9, 2));
    let (hour, minute, second) = (number(12, 2), number(15, 2), number(18, 2));
    // The offset's length: 1 for `Z`, 6 for a sign and `HH:MM`, 0 for none.
    let offset_len = format!(
        "(CASE WHEN substr({at}, -1) IN ('Z','z') THEN 1 \
         WHEN substr({at}, -6, 1) IN ('+','-','\u{2212}') THEN 6 ELSE 0 END)"
    );
    // Between the seconds and the offset: nothing, or `.` and digits.
    let fraction = format!("substr({at}, 20, length({at}) - 19 - {offset_len})");
    let accepted = format!(
        "({at} GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9][Tt ][0-9][0-9]:[0-9][0-9]:[0-9][0-9]*' \
         AND {offset_len} > 0 AND length({at}) >= 19 + {offset_len} \
         AND ({offset_len} = 1 OR (substr({at}, -5) GLOB '[0-9][0-9]:[0-5][0-9]' \
         AND CAST(substr({at}, -5, 2) AS INTEGER) <= 23)) \
         AND ({fraction} = '' OR ({fraction} GLOB '.[0-9]*' AND substr({fraction}, 2) NOT GLOB '*[^0-9]*')) \
         AND {month} BETWEEN 1 AND 12 AND {day} BETWEEN 1 AND {days} \
         AND {hour} <= 23 AND {minute} <= 59 AND {second} <= 60)",
        days = days_in_month(&year, &month),
    );
    let offset_seconds = format!(
        "(CASE WHEN {offset_len} = 6 THEN (CASE substr({at}, -6, 1) WHEN '+' THEN 1 ELSE -1 END) \
         * (CAST(substr({at}, -5, 2) AS INTEGER) * 3600 + CAST(substr({at}, -2) AS INTEGER) * 60) \
         ELSE 0 END)"
    );
    let instant = format!(
        "(CAST(strftime('%s', substr({at}, 1, 10)) AS INTEGER) \
         + {hour} * 3600 + {minute} * 60 + {second} \
         + (CASE WHEN {second} < 60 AND {fraction} GLOB '*[1-9]*' THEN 1 ELSE 0 END) \
         - {offset_seconds})"
    );
    format!(
        "({at} IS NULL OR {at} = '' OR CASE WHEN {accepted} THEN {instant} <= {now} ELSE FALSE END)"
    )
}

/// [`due`] at the time `now`, an SQL expression of the same type as [`NOW`].
#[cfg(feature = "postgres")]
fn due_at(at: &str, now: &str) -> String {
    let number = |from: u8, len: u8| format!("substr({at}, {from}, {len})::int");
    let (year, month, day) = (number(1, 4), number(6, 2), number(9, 2));
    let (hour, minute, second) = (number(12, 2), number(15, 2), number(18, 2));
    // The pattern leaves only the day of the month to check. Every cast sits
    // in a branch the pattern guards, so no stored text fails the query.
    let accepted = format!(
        "(CASE WHEN {at} ~ '{RFC3339}' THEN {day} BETWEEN 1 AND {days} ELSE FALSE END)",
        days = days_in_month(&year, &month),
    );
    // `timestamp + interval` never fails, whatever the digits are; a UTC
    // `timestamp` keeps day arithmetic out of the session time zone.
    let instant = format!(
        "(timestamp '2000-01-01' + make_interval(years => {year} - 2000, months => {month} - 1, \
         days => {day} - 1, hours => {hour}, mins => {minute}, \
         secs => {second} + CASE WHEN {second} < 60 AND {at} ~ '^.{{19}}\\.[0-9]*[1-9]' \
         THEN 1 ELSE 0 END) \
         - CASE WHEN right({at}, 1) IN ('Z','z') THEN interval '0' \
         ELSE (CASE left(right({at}, 6), 1) WHEN '+' THEN 1 ELSE -1 END) \
         * make_interval(hours => left(right({at}, 5), 2)::int, mins => right({at}, 2)::int) END)"
    );
    format!(
        "({at} IS NULL OR {at} = '' OR CASE WHEN {accepted} THEN {instant} <= {now} ELSE FALSE END)"
    )
}
/// The text forms the content parser accepts, but for the day of the month.
#[cfg(feature = "postgres")]
const RFC3339: &str = "^[0-9]{4}-(0[1-9]|1[0-2])-[0-9]{2}[Tt ]([01][0-9]|2[0-3]):[0-5][0-9]:([0-5][0-9]|60)(\\.[0-9]+)?([Zz]|[-+\u{2212}]([01][0-9]|2[0-3]):[0-5][0-9])$";

/// The number of days in month `month` of year `year`, both SQL integers, in
/// the proleptic Gregorian calendar the parser uses.
fn days_in_month(year: &str, month: &str) -> String {
    format!(
        "(CASE WHEN {month} = 2 THEN (CASE WHEN ({year} % 4 = 0 AND {year} % 100 <> 0) \
         OR {year} % 400 = 0 THEN 29 ELSE 28 END) WHEN {month} IN (4, 6, 9, 11) THEN 30 ELSE 31 END)"
    )
}

/// The stored author of the `posts` row aliased `p` may no longer publish it:
/// the account is disabled or gone, or holds no write role in the post's space.
/// The roles are those of `permissions::is_write_role`, which leaves out the
/// legacy `admin` value. A post with no stored author is never refused.
pub(crate) fn refused_author(p: &str) -> String {
    format!(
        "({p}.author_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM users reach_author \
         JOIN space_permissions reach_grant ON reach_grant.user_id = reach_author.id \
         JOIN spaces reach_home ON reach_home.slug = reach_grant.space_slug \
         WHERE reach_author.id = {p}.author_id AND reach_author.disabled = FALSE \
         AND reach_grant.space_slug = {p}.space \
         AND reach_grant.role IN ('author','editor','space-admin')))"
    )
}

/// The document store manages the `posts` row aliased `p`: its address is
/// reserved.
pub(crate) fn managed(p: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM post_route_reservations reach_route \
         WHERE reach_route.space = {p}.space AND reach_route.category = {p}.category \
         AND reach_route.slug = {p}.slug)"
    )
}

#[cfg(feature = "sqlite")]
const NOW_SECONDS: &str = NOW;
#[cfg(feature = "postgres")]
const NOW_SECONDS: &str = "FLOOR(EXTRACT(EPOCH FROM NOW()))::bigint";

/// `seconds`, an SQL expression of Unix seconds, as [`due_at`] compares it.
#[cfg(feature = "sqlite")]
fn instant(seconds: &str) -> String {
    seconds.to_owned()
}

/// `seconds`, an SQL expression of Unix seconds, as [`due_at`] compares it.
#[cfg(feature = "postgres")]
fn instant(seconds: &str) -> String {
    format!("(timestamp '1970-01-01' + ({seconds}) * interval '1 second')")
}

/// [`due`] at the Unix time `seconds`.
pub(crate) fn due_by(at: &str, seconds: i64) -> String {
    due_at(at, &instant(&seconds.to_string()))
}

/// The Unix second up to which a publication time of the `posts` row aliased
/// `p` stays in force whatever its author may do now, from the record that
/// `post_schedules::settled` keeps. `NULL` when no time does.
///
/// Before the first record nothing tells whether a managed post, or a file
/// post outside a blog, was public while its author could publish, so every
/// passed time of such a post stays in force. The scheduler removes the time
/// of a blog's file post when it publishes it, so one that is still there
/// published nothing.
pub(crate) fn settled_through(p: &str) -> String {
    let key = crate::post_schedules::SETTLED;
    #[cfg(feature = "sqlite")]
    let (through, held) = (
        "CAST(reach_settled.value AS INTEGER)",
        format!(
            "instr(reach_settled.value, char(10)||{p}.space||'/'||{p}.category||'/'||{p}.slug||char(10)) > 0"
        ),
    );
    #[cfg(feature = "postgres")]
    let (through, held) = (
        "split_part(reach_settled.value, chr(10), 1)::bigint",
        format!(
            "strpos(reach_settled.value, chr(10)||{p}.space||'/'||{p}.category||'/'||{p}.slug||chr(10)) > 0"
        ),
    );
    format!(
        "(CASE WHEN EXISTS (SELECT 1 FROM settings reach_settled WHERE reach_settled.key = '{key}') \
         THEN (SELECT CASE WHEN {held} THEN NULL ELSE {through} END \
         FROM settings reach_settled WHERE reach_settled.key = '{key}') \
         WHEN {managed} OR EXISTS (SELECT 1 FROM spaces reach_kind \
         WHERE reach_kind.slug = {p}.space AND reach_kind.space_type <> 'blog') \
         THEN {NOW_SECONDS} ELSE NULL END)",
        managed = managed(p),
    )
}

/// The publication time of the `posts` row aliased `p` stays in force whatever
/// its author may do now ([`settled_through`]).
pub(crate) fn settled(p: &str) -> String {
    let through = instant(&settled_through(p));
    format!(
        "COALESCE({}, FALSE)",
        due_at(&format!("{p}.publish_at"), &through)
    )
}

/// The `posts` row aliased `p` has a publication time that does not publish
/// it: its author is refused ([`refused_author`]), and was already when the
/// time passed or before the scheduler settled it ([`settled`]).
pub(crate) fn refused_schedule(p: &str) -> String {
    format!(
        "({p}.publish_at IS NOT NULL AND {p}.publish_at <> '' AND {} AND NOT {})",
        refused_author(p),
        settled(p)
    )
}

/// The publication time of the `posts` row aliased `p` does not hold it back:
/// it is [`due`], and its author is not refused ([`refused_schedule`]).
pub(crate) fn released(p: &str) -> String {
    format!(
        "({} AND NOT {})",
        due(&format!("{p}.publish_at")),
        refused_schedule(p)
    )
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
/// is published, public or unlisted, and released; or `uid` wrote it; or it is a
/// draft shared with `uid`.
pub fn post(uid: &str, p: &str) -> String {
    format!(
        "({space} AND (({p}.draft = FALSE AND {p}.visibility IN ('public','unlisted') AND {released}) \
         OR {p}.author_id = {uid} OR {share}))",
        space = space(uid, &format!("{p}.space")),
        released = released(p),
        share = draft_share(uid, p),
    )
}

/// As [`post`], for a listing that offers posts to discover: an unlisted post
/// also needs a role in its space.
pub fn discover_post(uid: &str, p: &str) -> String {
    format!(
        "({space} AND (({p}.draft = FALSE AND ({p}.visibility = 'public' \
         OR ({p}.visibility = 'unlisted' AND {member})) AND {released}) \
         OR {p}.author_id = {uid} OR {share}))",
        space = space(uid, &format!("{p}.space")),
        member = role_in(uid, &format!("{p}.space"), ANY_ROLE),
        released = released(p),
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
mod refused_author_tests;
#[cfg(test)]
mod tests;
