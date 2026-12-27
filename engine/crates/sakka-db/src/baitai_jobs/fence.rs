//! The one copy of the predicate that decides whether a background job may
//! act. Every enqueue, claim, report, source read and variant write runs it
//! inside the statement or transaction that acts.
//!
//! - `REACH(uid)`: `uid` can read the job's source under the media read rule
//!   (`engine/src/api/access.rs`). An unscoped file: not private, or uploaded
//!   by `uid`. A public or unlisted space: not private, or `uid` holds a write
//!   role there. Any other space: `uid` holds a role there. A missing space or
//!   a missing media row reach nothing. A NULL `uid` matches no uploader and no
//!   role, so it reaches what an anonymous caller can read: files that are not
//!   private, outside any space or in a public or unlisted space.
//! - `CREATOR`: the job's creator still holds the authority it queued the job
//!   under. An unknown authority value is false.
//!
//! The predicates are SQL text over a `baitai_jobs` row aliased `j`. They read
//! only columns, never binds, so a caller can place them in any statement.

use super::JobAuthority;

/// Roles that may read a private space.
const ANY_ROLE: &str = "('reader','author','editor','space-admin')";
/// Roles that may write in a space, and so read its private files.
const WRITE_ROLE: &str = "('author','editor','space-admin')";

/// `uid` (an SQL expression, possibly NULL) can read job `j`'s source. The
/// comparisons with `uid` sit inside `EXISTS` conditions, so a NULL `uid`
/// leaves the result a plain boolean.
pub(super) fn reach(uid: &str) -> String {
    format!(
        "(EXISTS (SELECT 1 FROM media rm WHERE rm.filename = j.media_filename AND (
            (j.space IS NULL AND (rm.is_private = FALSE OR rm.uploaded_by = {uid}))
            OR EXISTS (SELECT 1 FROM spaces rs WHERE rs.slug = j.space AND (
                (rs.visibility IN ('public','unlisted') AND (rm.is_private = FALSE
                    OR EXISTS (SELECT 1 FROM space_permissions rp
                                WHERE rp.user_id = {uid} AND rp.space_slug = j.space
                                  AND rp.role IN {WRITE_ROLE})))
                OR (rs.visibility NOT IN ('public','unlisted')
                    AND EXISTS (SELECT 1 FROM space_permissions rp
                                 WHERE rp.user_id = {uid} AND rp.space_slug = j.space
                                   AND rp.role IN {ANY_ROLE})))))))"
    )
}

/// The arm of `CREATOR` for one authority kind. A `match` without a wildcard
/// arm, so a new kind cannot be added without saying what it must still hold.
fn creator_arm(kind: JobAuthorityKind) -> String {
    match kind {
        JobAuthorityKind::System => {
            "(j.created_by IS NULL AND j.created_by_key IS NULL)".to_string()
        }
        JobAuthorityKind::Admin => format!(
            "(EXISTS (SELECT 1 FROM users cu WHERE cu.id = j.created_by AND cu.role = 'admin')
              AND {})",
            reach("j.created_by")
        ),
        JobAuthorityKind::Uploader => format!(
            "(j.created_by IS NOT NULL AND (
                (j.space IS NOT NULL AND EXISTS (SELECT 1 FROM space_permissions cp
                    WHERE cp.user_id = j.created_by AND cp.space_slug = j.space
                      AND cp.role IN {WRITE_ROLE}))
                OR (j.space IS NULL AND EXISTS (SELECT 1 FROM media cm
                    WHERE cm.filename = j.media_filename AND cm.uploaded_by = j.created_by))))"
        ),
        // A key without an owner reaches what an anonymous caller can read. A
        // key whose owner is disabled reaches nothing.
        JobAuthorityKind::SubmitKey => format!(
            "EXISTS (SELECT 1 FROM baitai_api_keys ck
                WHERE ck.id = j.created_by_key AND ck.role = 'submit' AND ck.revoked = FALSE
                  AND {}
                  AND {}
                  AND ((j.space IS NOT NULL AND (ck.space_scope = 'owner_readable'
                          OR EXISTS (SELECT 1 FROM baitai_api_key_spaces cs
                              WHERE cs.key_id = ck.id AND cs.space = j.space)))
                       OR (j.space IS NULL AND ck.instance_media = TRUE)))",
            crate::baitai_api_keys::owner_not_disabled("ck.owner_user_id"),
            reach("ck.owner_user_id")
        ),
    }
}

/// The creator of job `j` still holds the authority recorded in `j.authority`.
pub(super) fn creator() -> String {
    let arms: String = JobAuthorityKind::ALL
        .iter()
        .map(|kind| format!(" WHEN '{}' THEN {}", kind.as_str(), creator_arm(*kind)))
        .collect();
    format!("(CASE j.authority{arms} ELSE FALSE END)")
}

/// (a) and (c): `token` is a current `baitai` token whose owner is an enabled
/// site admin who can read job `j`'s source. `token` and `now` are SQL
/// expressions.
pub(super) fn worker(token: &str, now: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM api_tokens wt JOIN users wu ON wu.id = wt.user_id
                  WHERE wt.id = {token} AND wt.scope = 'baitai' AND wu.role = 'admin'
                    AND wu.disabled = FALSE
                    AND (wt.expires_at IS NULL OR wt.expires_at > {now})
                    AND {reach})",
        reach = reach("wu.id")
    )
}

/// `LIVE` for job `j`: (a) the worker credential holds, (b) the job is
/// processing under exactly this claim, (c) the worker's owner reaches the
/// source and (d) the creator still holds its authority.
pub(super) fn live(token: &str, claim: &str, now: &str) -> String {
    format!(
        "(j.status = 'processing' AND j.hub_routed = FALSE
          AND j.claimed_by = {token} AND j.claim_token = {claim}
          AND {worker} AND {creator})",
        worker = worker(token, now),
        creator = creator(),
    )
}

/// `LIVE` for the job whose id is `id`, as a condition a statement on
/// `baitai_jobs` (unaliased) can add to its `WHERE`.
pub(super) fn live_row(token: &str, claim: &str, now: &str, id: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM baitai_jobs j WHERE j.id = {id} AND {live})",
        live = live(token, claim, now)
    )
}

/// Hold the worker token and its owner's row until the caller's transaction
/// commits, so a demotion, disable or token deletion serializes with the act it
/// would refuse. SQLite's immediate write transaction already holds the write
/// lock. PostgreSQL takes these row locks in `OF` list order: the owner comes
/// first because a disable locks the owner and then deletes its tokens.
pub(super) async fn hold_worker(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    token: i64,
) -> Result<(), sqlx::Error> {
    #[cfg(feature = "postgres")]
    sqlx::query(crate::sq(
        "SELECT 1 FROM api_tokens t JOIN users u ON u.id = t.user_id
          WHERE t.id = $1 FOR SHARE OF u, t",
    ))
    .bind(token)
    .fetch_optional(&mut **tx)
    .await?;
    #[cfg(feature = "sqlite")]
    let _ = (tx, token);
    Ok(())
}

/// The stored form of a [`JobAuthority`], without its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JobAuthorityKind {
    Admin,
    Uploader,
    SubmitKey,
    System,
}

impl JobAuthorityKind {
    pub(super) const ALL: [Self; 4] = [Self::Admin, Self::Uploader, Self::SubmitKey, Self::System];

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Uploader => "uploader",
            Self::SubmitKey => "submit_key",
            Self::System => "system",
        }
    }

    pub(super) fn of(authority: JobAuthority) -> Self {
        match authority {
            JobAuthority::Admin(_) => Self::Admin,
            JobAuthority::Uploader(_) => Self::Uploader,
            JobAuthority::SubmitKey(_) => Self::SubmitKey,
            JobAuthority::System => Self::System,
        }
    }
}
