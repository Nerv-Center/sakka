//! Durable filename claims for storage operations and uncertain write outcomes.
//! Claims serialize application metadata changes; they do not make remote
//! object storage transactional. Uncertain filenames retain ownership authority.

use crate::{
    Pool,
    media::{
        MediaRow,
        upload_limits::{self, LimitRefusal, UploadLimits},
    },
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashSet;

#[derive(sqlx::FromRow)]
struct Authority {
    token: String,
    uploaded_by: Option<i64>,
    pending: bool,
    verified: bool,
    own_versions_only: bool,
    public_upload: bool,
}

/// Admission result before original bytes are written.
pub enum AuthorizedReserve {
    Reserved(Claim, Option<MediaRow>, MediaRow),
    Conflict,
    OverLimit(LimitRefusal),
    CredentialRevoked,
    ScopeDenied,
    ScopeHidden,
}

/// Result of reserving media filenames under current request authority.
pub enum AuthorizedMutation {
    Claimed(Claim),
    Conflict,
    CredentialRevoked,
    ScopeDenied,
    ScopeHidden,
}

enum ClaimAdmission {
    Claimed(Claim, bool),
    Conflict,
    CredentialRevoked,
    ScopeDenied,
    ScopeHidden,
}

/// Claim all names atomically. Recovery may supersede a pending operation;
/// its late completion cannot update metadata using the superseded token.
pub async fn acquire(
    pool: &Pool,
    names: &[String],
    actor: Option<i64>,
    admin: bool,
    recovery: bool,
    upload: bool,
) -> Result<Option<Claim>> {
    match acquire_inner(
        pool, names, actor, admin, recovery, upload, None, None, None,
    )
    .await?
    {
        ClaimAdmission::Claimed(claim, _) => Ok(Some(claim)),
        ClaimAdmission::Conflict => Ok(None),
        _ => unreachable!("ordinary claim has no upload authority check"),
    }
}

/// Reserve filenames only while the presenting media actor's credential,
/// role, ownership and affected space grants remain current.
pub async fn acquire_mutation_authorized(
    pool: &Pool,
    names: &[String],
    actor: crate::grant_authority::GrantActor<'_>,
    purpose: MutationPurpose<'_>,
    recovery: bool,
) -> Result<AuthorizedMutation> {
    Ok(
        match acquire_inner(
            pool,
            names,
            None,
            false,
            recovery,
            false,
            None,
            None,
            Some((actor, purpose)),
        )
        .await?
        {
            ClaimAdmission::Claimed(claim, _) => AuthorizedMutation::Claimed(claim),
            ClaimAdmission::Conflict => AuthorizedMutation::Conflict,
            ClaimAdmission::CredentialRevoked => AuthorizedMutation::CredentialRevoked,
            ClaimAdmission::ScopeDenied => AuthorizedMutation::ScopeDenied,
            ClaimAdmission::ScopeHidden => AuthorizedMutation::ScopeHidden,
        },
    )
}

/// Claim derivative work only for the current source revision, without
/// invalidating sibling formats or retries of the same worker output.
pub async fn acquire_for_version(
    pool: &Pool,
    filename: &str,
    expected: &str,
    backend: &str,
) -> Result<Option<Claim>> {
    match acquire_inner(
        pool,
        &[filename.to_owned()],
        None,
        true,
        false,
        false,
        Some((expected, backend)),
        None,
        None,
    )
    .await?
    {
        ClaimAdmission::Claimed(claim, _) => Ok(Some(claim)),
        ClaimAdmission::Conflict => Ok(None),
        _ => unreachable!("version claim has no upload authority check"),
    }
}

async fn acquire_inner(
    pool: &Pool,
    names: &[String],
    actor: Option<i64>,
    admin: bool,
    recovery: bool,
    upload: bool,
    expected: Option<(&str, &str)>,
    upload_actor: Option<UploadActor<'_>>,
    mutation_actor: Option<(crate::grant_authority::GrantActor<'_>, MutationPurpose<'_>)>,
) -> Result<ClaimAdmission> {
    let token = uuid::Uuid::new_v4().to_string();
    let mut names = names.to_vec();
    names.sort();
    names.dedup();
    ensure!(
        !names.is_empty() && names.len() <= 200,
        "invalid media claim count"
    );
    // Reads the current claim before replacing it, so it must hold the write
    // lock from the start; see `begin_write`.
    let mut tx = crate::begin_write(pool).await?;
    if matches!(mutation_actor, Some((_, MutationPurpose::Move { .. }))) {
        // The spaces of both names get locked; see `rename::Recording`.
        crate::sidebars::lock_queue(&mut tx).await?;
    }
    let (actor, admin, scoped_private) = if let Some(upload_actor) = upload_actor {
        let filename = &names[0];
        match current_uploader(&mut tx, upload_actor, filename).await? {
            Ok(current) => (current.actor, current.admin, current.scoped_private),
            Err(denied) => return Ok(denied),
        }
    } else if let Some((mutation_actor, purpose)) = mutation_actor {
        match current_mutator(&mut tx, mutation_actor, purpose, &names).await? {
            Ok((actor, bypass_owner)) => (actor, bypass_owner, false),
            Err(denied) => return Ok(denied),
        }
    } else {
        (actor, admin, false)
    };
    let mut retained = Vec::new();
    let mut fully_retained = Vec::new();
    let mut open_before = Vec::new();
    for name in &names {
        let old = sqlx::query_as::<_, Authority>(crate::sq(
            "SELECT token, uploaded_by, pending, verified, own_versions_only, public_upload
             FROM media_uploads WHERE filename = $1",
        ))
        .bind(name)
        .fetch_optional(&mut **tx)
        .await
        .context("reading existing media filename claim")?;
        if old.as_ref().is_none_or(|old| old.verified) {
            open_before.push(name.clone());
        }
        if let Some(old) = old {
            // A new file belongs to the owner in this record and is private, so
            // nobody else could open the file they upload. Records of the
            // instance token and of deleted accounts have no owner, and no
            // upload uses their names.
            let is_owner = actor.is_some() && actor == old.uploaded_by;
            let may_take = is_owner || (admin && !upload);
            if !may_take
                || (old.pending && !recovery)
                || (old.pending && locally_active(&old.token))
                || (!old.verified && !recovery && !upload)
            {
                return Ok(ClaimAdmission::Conflict);
            }
            if upload && !stored_files::may_upload(&mut tx, name, old.verified).await? {
                return Ok(ClaimAdmission::Conflict);
            }
            // Versions of the current file stay its own while it is in order
            // and has the name. An operation that never ended, or another
            // file, leaves more than that.
            let own_versions_only = old.own_versions_only
                && old.verified
                && !old.pending
                && crate::media::find(&mut **tx, name).await?.is_some();
            // Only an upload that tries again goes on from public uploads.
            let public_upload = old.public_upload && upload && !old.verified;
            let result = sqlx::query(crate::sq(
                "UPDATE media_uploads SET token = $1, pending = TRUE, verified = FALSE,
                 retain_authority = TRUE, own_versions_only = $2, public_upload = $3
                 WHERE filename = $4 AND token = $5",
            ))
            .bind(&token)
            .bind(own_versions_only)
            .bind(public_upload)
            .bind(name)
            .bind(old.token)
            .execute(&mut **tx)
            .await
            .context("superseding media filename claim")?;
            if result.rows_affected() != 1 {
                return Ok(ClaimAdmission::Conflict);
            }
            // Any retained row already represents uncertainty; keep it even
            // after a later successful retry or deletion.
            retained.push(name.clone());
            if !own_versions_only {
                fully_retained.push(name.clone());
            }
        } else {
            let owner: Option<(Option<i64>,)> = sqlx::query_as(crate::sq(
                "SELECT uploaded_by FROM media WHERE filename = $1",
            ))
            .bind(name)
            .fetch_optional(&mut **tx)
            .await
            .context("reading filename owner before claim")?;
            // A rejected create-only upload must not revoke another owner's
            // capabilities merely by attempting an occupied filename.
            if upload && owner.is_some() {
                return Ok(ClaimAdmission::Conflict);
            }
            let owner = owner
                .map(|row| row.0)
                .unwrap_or(if upload { actor } else { None });
            if !upload && !admin && (actor.is_none() || actor != owner) {
                return Ok(ClaimAdmission::Conflict);
            }
            let result = sqlx::query(crate::sq(
                "INSERT INTO media_uploads (filename, token, uploaded_by, pending, retain_authority)
                 VALUES ($1, $2, $3, TRUE, FALSE) ON CONFLICT(filename) DO NOTHING",
            )).bind(name).bind(&token).bind(owner).execute(&mut **tx).await.context("creating media filename claim")?;
            if result.rows_affected() != 1 {
                return Ok(ClaimAdmission::Conflict);
            }
        }
    }
    stored_files::record_storage(&mut tx, &token).await?;
    let mut ended_versions = Vec::new();
    for name in &names {
        if let Some((expected, backend)) = expected {
            if !crate::media::versions::lock_matches(&mut tx, name, expected).await? {
                return Ok(ClaimAdmission::Conflict);
            }
            let source: Option<(String,)> = sqlx::query_as(crate::sq(
                "SELECT backend FROM media WHERE filename = $1 AND backend = $2",
            ))
            .bind(name)
            .bind(backend)
            .fetch_optional(&mut **tx)
            .await?;
            if source.is_none() {
                return Ok(ClaimAdmission::Conflict);
            }
            sqlx::query(crate::sq(
                "UPDATE media_uploads SET verified = TRUE WHERE filename = $1 AND token = $2",
            ))
            .bind(name)
            .bind(&token)
            .execute(&mut **tx)
            .await?;
        } else {
            let ended = crate::media::versions::replace(&mut tx, name).await?;
            ended_versions.extend(ended.map(|version| (name.clone(), version)));
        }
    }
    // Register before committing the row: another local request may observe
    // the commit before this task resumes from its await.
    active_tokens()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(token.clone());
    let claim = Claim {
        pool: pool.clone(),
        token,
        names,
        ended_versions,
        retained,
        fully_retained,
        open_before,
        left_on_drop: None,
        armed: true,
        unknown_on_drop: true,
    };
    tx.commit().await?;
    Ok(ClaimAdmission::Claimed(claim, scoped_private))
}

/// Find a completed upload with matching bytes and visibility in one folder.
/// Claims exclude unfinished and uncertain ones, not those in follow-up work.
/// A file with only its own versions left over is in order and is found.
pub async fn find_by_checksum(
    pool: &Pool,
    sha256: &str,
    folder: &str,
    is_private: bool,
    backend: &str,
) -> Result<Option<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(crate::sq(
        "SELECT * FROM media m WHERE m.sha256=$1 AND m.is_private=$2 AND m.backend=$3
         AND NOT EXISTS(SELECT 1 FROM media_uploads u WHERE u.filename=m.filename
             AND (NOT u.verified OR (u.retain_authority AND NOT u.own_versions_only)))
         ORDER BY m.uploaded_at, m.filename",
    ))
    .bind(sha256)
    .bind(is_private)
    .bind(backend)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().find(|row| {
        row.filename
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder)
            == folder
    }))
}

/// Both stored metadata and outstanding claims reserve an exact filename.
pub async fn name_taken(pool: &Pool, filename: &str) -> Result<bool> {
    let (taken,): (bool,) = sqlx::query_as(crate::sq(
        "SELECT EXISTS(SELECT 1 FROM media WHERE filename = $1)
         OR EXISTS(SELECT 1 FROM media_uploads WHERE filename = $1)",
    ))
    .bind(filename)
    .fetch_one(pool)
    .await?;
    Ok(taken)
}

/// Claim and reserve the owner/privacy row before any original bytes are sent.
pub async fn reserve(
    pool: &Pool,
    row: &MediaRow,
    actor: Option<i64>,
    admin: bool,
) -> Result<Option<(Claim, Option<MediaRow>)>> {
    let Some(claim) = acquire(
        pool,
        std::slice::from_ref(&row.filename),
        actor,
        admin,
        false,
        true,
    )
    .await?
    else {
        return Ok(None);
    };
    match reserve_claimed(row, claim, UploadLimits::default()).await? {
        Reservation::Reserved(claim, previous) => Ok(Some((claim, previous))),
        Reservation::Taken => Ok(None),
        Reservation::OverLimit(_) => bail!("upload limit refused a reservation without limits"),
    }
}

/// Reserve a new upload only while its presenting credential and current
/// writer grant are valid in the filename-claim transaction.
pub async fn reserve_authorized(
    pool: &Pool,
    row: &MediaRow,
    actor: UploadActor<'_>,
    limits: UploadLimits,
) -> Result<AuthorizedReserve> {
    let (claim, scoped_private) = match acquire_inner(
        pool,
        std::slice::from_ref(&row.filename),
        None,
        false,
        false,
        true,
        None,
        Some(actor),
        None,
    )
    .await?
    {
        ClaimAdmission::Claimed(claim, private) => (claim, private),
        ClaimAdmission::Conflict => return Ok(AuthorizedReserve::Conflict),
        ClaimAdmission::CredentialRevoked => return Ok(AuthorizedReserve::CredentialRevoked),
        ClaimAdmission::ScopeDenied => return Ok(AuthorizedReserve::ScopeDenied),
        ClaimAdmission::ScopeHidden => return Ok(AuthorizedReserve::ScopeHidden),
    };
    let mut row = row.clone();
    row.is_private |= scoped_private;
    Ok(match reserve_claimed(&row, claim, limits).await? {
        Reservation::Reserved(claim, previous) => AuthorizedReserve::Reserved(claim, previous, row),
        Reservation::Taken => AuthorizedReserve::Conflict,
        Reservation::OverLimit(refusal) => AuthorizedReserve::OverLimit(refusal),
    })
}

enum Reservation {
    Reserved(Claim, Option<MediaRow>),
    Taken,
    OverLimit(LimitRefusal),
}

async fn reserve_claimed(
    row: &MediaRow,
    mut claim: Claim,
    limits: UploadLimits,
) -> Result<Reservation> {
    let mut tx = claim.transaction().await?;
    let previous =
        sqlx::query_as::<_, MediaRow>(crate::sq("SELECT * FROM media WHERE filename = $1"))
            .bind(&row.filename)
            .fetch_optional(&mut **tx)
            .await
            .context("reading metadata for upload reservation")?;
    // Files of a deleted upload may still arrive under its name, so a new one
    // could only be private there. A public one gets another name.
    let taken = match previous {
        Some(_) => !claim.retained(),
        None => claim.retained() && !row.is_private,
    };
    if taken {
        claim.release(&mut tx, previous.is_none()).await?;
        tx.commit().await?;
        claim.committed();
        return Ok(Reservation::Taken);
    }
    if let Some(refusal) = upload_limits::admit(&mut tx, limits, row, previous.as_ref()).await? {
        claim.release(&mut tx, previous.is_none()).await?;
        tx.commit().await?;
        claim.committed();
        return Ok(Reservation::OverLimit(refusal));
    }
    if previous.is_none() {
        // While this row is provisional, pending claims deny all reads.
        crate::media::upsert(&mut **tx, row)
            .await
            .context("inserting provisional upload metadata")?;
    }
    let public = !row.is_private && previous.as_ref().is_none_or(|row| !row.is_private);
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET public_upload = $1 AND (public_upload OR NOT retain_authority)
         WHERE filename = $2 AND token = $3",
    ))
    .bind(public)
    .bind(&row.filename)
    .bind(&claim.token)
    .execute(&mut **tx)
    .await
    .context("noting whether the upload is public")?;
    tx.commit().await?;
    Ok(Reservation::Reserved(claim, previous))
}

/// Roll back a definitely unwritten upload without erasing prior authority. A
/// name that had no file goes back to being free for an upload.
pub async fn reject(mut claim: Claim, previous: Option<&MediaRow>, filename: &str) -> Result<()> {
    let mut tx = claim.transaction().await?;
    if previous.is_none() {
        crate::media::delete(&mut **tx, filename).await?;
    }
    claim.release(&mut tx, previous.is_none()).await?;
    tx.commit().await?;
    claim.committed();
    Ok(())
}

/// [`publish_held`], ending the claim. For tests that need a stored file.
#[cfg(any(test, feature = "test-support"))]
pub async fn publish(claim: Claim, row: &MediaRow, requester: Option<i64>) -> Result<MediaRow> {
    let (row, claim) = publish_held(claim, row, requester).await?;
    claim.finish().await?;
    Ok(row)
}

/// [`publish_authorized`] without the check of the uploader, for tests that
/// need a stored file whose claim is still held. The audit row names
/// `requester`.
#[cfg(any(test, feature = "test-support"))]
pub async fn publish_held(
    mut claim: Claim,
    row: &MediaRow,
    requester: Option<i64>,
) -> Result<(MediaRow, Claim)> {
    let mut tx = crate::begin_write(&claim.pool).await?;
    let requester = lock_publication_accounts(&mut tx, &claim, row, requester).await?;
    let row = write_publication(&mut tx, &claim, row, requester).await?;
    tx.commit().await?;
    claim.storage_confirmed();
    Ok((row, claim))
}

/// Lock the owner and the audited account before the claim's rows, which
/// an account delete's cascade also updates. [`write_publication`] then reads
/// the owner again, cleared if its account was deleted before the lock. The two
/// accounts are locked lowest id first, the order the expired-session sweep and
/// other multi-account writes take, so neither waits on the other in turn.
/// Returns `requester` while its account exists.
async fn lock_publication_accounts(
    tx: &mut crate::WriteTransaction,
    claim: &Claim,
    row: &MediaRow,
    requester: Option<i64>,
) -> Result<Option<i64>> {
    let claimed: Option<Option<i64>> = sqlx::query_scalar(crate::sq(
        "SELECT uploaded_by FROM media_uploads WHERE filename = $1 AND token = $2",
    ))
    .bind(&row.filename)
    .bind(&claim.token)
    .fetch_optional(&mut ***tx)
    .await?;
    let mut accounts: Vec<i64> = claimed.flatten().into_iter().chain(requester).collect();
    accounts.sort_unstable();
    accounts.dedup();
    let mut locked = Vec::new();
    for account in accounts {
        locked.extend(crate::audit::lock_actor(tx, Some(account)).await?);
    }
    Ok(requester.filter(|id| locked.contains(id)))
}

/// Write the metadata of a stored file and its `media.upload` audit row. The
/// row gets the owner its claim recorded: the requester, or nobody when that
/// account was deleted in the meantime. It stays private when an earlier
/// request may still complete against the same object key, unless all of those
/// were public uploads of the same account.
async fn write_publication(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    claim: &Claim,
    row: &MediaRow,
    requester: Option<i64>,
) -> Result<MediaRow> {
    claim.verify(tx).await?;
    let mut row = row.clone();
    let (uploaded_by, public_upload): (Option<i64>, bool) = sqlx::query_as(crate::sq(
        "SELECT uploaded_by, public_upload FROM media_uploads
         WHERE filename = $1 AND token = $2",
    ))
    .bind(&row.filename)
    .bind(&claim.token)
    .fetch_one(&mut **tx)
    .await?;
    row.uploaded_by = uploaded_by;
    row.is_private |= claim.retained() && !public_upload;
    crate::media::upsert(&mut **tx, &row).await?;
    sqlx::query(crate::sq(
        "UPDATE media SET is_private = $1 WHERE filename = $2",
    ))
    .bind(row.is_private)
    .bind(&row.filename)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET verified = TRUE, public_upload = FALSE WHERE token = $1",
    ))
    .bind(&claim.token)
    .execute(&mut **tx)
    .await?;
    crate::audit::log_in(
        tx,
        requester,
        crate::audit::actions::MEDIA_UPLOAD,
        Some("media"),
        Some(&row.filename),
        None,
        None,
    )
    .await?;
    Ok(row)
}

/// Deny unverified bytes and orphaned objects protected by a tombstone.
pub async fn read_blocked<'e>(
    executor: impl sqlx::Executor<'e, Database = crate::Db>,
    filename: &str,
) -> Result<bool> {
    let row: Option<(bool,)> = sqlx::query_as(crate::sq(
        "SELECT NOT u.verified OR NOT EXISTS(SELECT 1 FROM media m WHERE m.filename = u.filename)
         FROM media_uploads u WHERE u.filename = $1",
    ))
    .bind(filename)
    .fetch_optional(executor)
    .await?;
    Ok(row.is_some_and(|row| row.0))
}

/// Whether an operation on `filename` ended without confirming what it left in
/// storage, which keeps the name blocked. One that still runs does not count.
pub async fn unresolved(pool: &Pool, filename: &str) -> Result<bool> {
    let row: Option<(bool,)> = sqlx::query_as(crate::sq(
        "SELECT NOT pending AND NOT verified FROM media_uploads WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some_and(|row| row.0))
}

/// Return the filenames whose unfinished upload state blocks reads.
pub async fn read_blocked_many(pool: &Pool, filenames: &[String]) -> Result<HashSet<String>> {
    let mut blocked = HashSet::new();
    for chunk in filenames.chunks(500) {
        let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT u.filename FROM media_uploads u
             WHERE (NOT u.verified OR NOT EXISTS(
                 SELECT 1 FROM media m WHERE m.filename = u.filename
             )) AND u.filename IN ({})",
            placeholders.join(", ")
        );
        let sql = crate::q(&raw);
        let mut query = sqlx::query_as::<_, (String,)>(sqlx::AssertSqlSafe(sql));
        for filename in chunk {
            query = query.bind(filename);
        }
        blocked.extend(query.fetch_all(pool).await?.into_iter().map(|row| row.0));
    }
    Ok(blocked)
}

/// Persistent uploader identity for recovery of an uncertain, deleted upload.
pub async fn owner(pool: &Pool, filename: &str) -> Result<Option<i64>> {
    let row: Option<(Option<i64>,)> = sqlx::query_as(crate::sq(
        "SELECT uploaded_by FROM media_uploads WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|row| row.0))
}

/// Filenames excluded from filesystem and metadata listings during operations.
pub async fn blocked_names(pool: &Pool) -> Result<std::collections::HashSet<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(crate::sq(
        "SELECT filename FROM media_uploads u WHERE verified = FALSE
         OR NOT EXISTS(SELECT 1 FROM media m WHERE m.filename = u.filename)",
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

mod actors;
mod claim;
mod encodes;
mod moved_name;
mod mutation_authority;
mod publish_authority;
mod stored_files;
pub use actors::{MutationPurpose, UploadActor};
use actors::{current_mutator, current_uploader};
pub use claim::Claim;
use claim::active_tokens;
pub(super) use claim::locally_active;
pub use mutation_authority::*;
pub use publish_authority::{AuthorizedPublish, UploadRefusal, publish_authorized};
pub use stored_files::storage_of_closed_name;

#[cfg(test)]
mod public_retry_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod version_record_tests;
