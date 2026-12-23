//! Durable filename claims for storage operations and uncertain write outcomes.
//! Claims serialize application metadata changes; they do not make remote
//! object storage transactional. Uncertain filenames retain ownership authority.

use crate::{
    Db, Pool, WriteTransaction,
    media::{
        MediaRow,
        upload_limits::{self, LimitRefusal, UploadLimits},
    },
};
use anyhow::{Context, Result, bail, ensure};
use sqlx::Transaction;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

fn active_tokens() -> &'static Mutex<HashSet<String>> {
    static ACTIVE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn locally_active(token: &str) -> bool {
    active_tokens()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .contains(token)
}

#[derive(sqlx::FromRow)]
struct Authority {
    token: String,
    uploaded_by: Option<i64>,
    pending: bool,
    verified: bool,
}

/// Storage operation holding one or more canonical filename claims.
pub struct Claim {
    pool: Pool,
    token: String,
    names: Vec<String>,
    /// The claimed names that had a version, each with the one the claim ended.
    ended_versions: Vec<(String, String)>,
    retained: bool,
    armed: bool,
    unknown_on_drop: bool,
}

/// Credential presented by a new upload request.
#[derive(Clone, Copy)]
pub enum UploadActor<'a> {
    GlobalToken,
    Personal {
        user_id: i64,
        presenting_hash: &'a str,
    },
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

/// Route policy applied when a user reserves filenames for a media mutation.
#[derive(Clone, Copy)]
pub enum MutationPurpose<'a> {
    /// Delete one file as its uploader or as a current administrator.
    Delete,
    /// An administrator-only batch delete.
    BulkDelete,
    /// Change one file's public/private flag.
    Visibility,
    /// Change one file's alt text, caption, focal point or tags; allowed to
    /// the same callers as `Visibility`.
    Metadata,
    /// Move one file; the destination always needs an explicit space writer.
    Move { destination: &'a str },
    /// An administrator-only move of one file to another storage backend.
    Migrate,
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

struct CurrentUploader {
    actor: Option<i64>,
    admin: bool,
    scoped_private: bool,
}

/// Verify the upload credential and current writer grant while the claim's
/// transaction holds the user and space locks. A scoped upload cannot use the
/// global machine token in place of a space member.
async fn current_uploader(
    tx: &mut Transaction<'_, Db>,
    actor: UploadActor<'_>,
    filename: &str,
) -> Result<std::result::Result<CurrentUploader, ClaimAdmission>> {
    let scope = filename.split_once('/').map(|(space, _)| space);
    let UploadActor::Personal {
        user_id,
        presenting_hash,
    } = actor
    else {
        return Ok(match scope {
            None => Ok(CurrentUploader {
                actor: None,
                admin: true,
                scoped_private: false,
            }),
            Some(_) => Err(ClaimAdmission::ScopeDenied),
        });
    };
    if !crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
        return Ok(Err(ClaimAdmission::CredentialRevoked));
    }
    let role: String = sqlx::query_scalar(crate::sq("SELECT role FROM users WHERE id=$1"))
        .bind(user_id)
        .fetch_one(&mut **tx)
        .await?;
    let admin = role == "admin";
    if let Some(space) = scope {
        let Some(visibility) = crate::grant_authority::lock_space(tx, space).await? else {
            return Ok(Err(ClaimAdmission::ScopeHidden));
        };
        let permission: Option<String> = sqlx::query_scalar(crate::sq(
            "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug=$2",
        ))
        .bind(user_id)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
        let private = !matches!(visibility.as_str(), "public" | "unlisted");
        if private
            && !permission.as_deref().is_some_and(|role| {
                matches!(
                    role,
                    "reader" | "author" | "editor" | "space-admin" | "admin"
                )
            })
        {
            return Ok(Err(ClaimAdmission::ScopeHidden));
        }
        if !permission
            .as_deref()
            .is_some_and(crate::permissions::is_write_role)
        {
            return Ok(Err(ClaimAdmission::ScopeDenied));
        }
        return Ok(Ok(CurrentUploader {
            actor: Some(user_id),
            admin,
            scoped_private: private,
        }));
    }
    if !admin {
        let writer: Option<i64> = sqlx::query_scalar(crate::sq(
            "SELECT CAST(1 AS BIGINT) FROM space_permissions
             WHERE user_id=$1 AND role IN ('author','editor','space-admin') LIMIT 1",
        ))
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        if writer.is_none() {
            return Ok(Err(ClaimAdmission::ScopeDenied));
        }
    }
    Ok(Ok(CurrentUploader {
        actor: Some(user_id),
        admin,
        scoped_private: false,
    }))
}

/// Recheck the actor and every affected scope before a durable media claim is
/// reserved. The caller has already performed friendly handler-level checks;
/// this check decides whether the mutation may cross the persistence boundary.
async fn current_mutator(
    tx: &mut Transaction<'_, Db>,
    actor: crate::grant_authority::GrantActor<'_>,
    purpose: MutationPurpose<'_>,
    names: &[String],
) -> Result<std::result::Result<(Option<i64>, bool), ClaimAdmission>> {
    let actor_id = match actor {
        crate::grant_authority::GrantActor::GlobalToken => None,
        crate::grant_authority::GrantActor::Personal {
            user_id,
            presenting_hash,
        } => {
            if !crate::users::lock_active_credential(tx, user_id, presenting_hash).await? {
                return Ok(Err(ClaimAdmission::CredentialRevoked));
            }
            Some(user_id)
        }
    };
    let is_admin = if let Some(user_id) = actor_id {
        let role: String = sqlx::query_scalar(crate::sq("SELECT role FROM users WHERE id=$1"))
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await?;
        role == "admin"
    } else {
        true
    };
    if matches!(
        purpose,
        MutationPurpose::BulkDelete | MutationPurpose::Move { .. } | MutationPurpose::Migrate
    ) && !is_admin
    {
        return Ok(Err(ClaimAdmission::ScopeDenied));
    }
    if matches!(
        purpose,
        MutationPurpose::Visibility | MutationPurpose::Metadata
    ) && actor_id.is_none()
    {
        return Ok(Err(ClaimAdmission::CredentialRevoked));
    }

    let mut bypass_owner = is_admin;
    for name in names {
        if let Some((space, _)) = name.split_once('/') {
            let Some(visibility) = crate::grant_authority::lock_space(tx, space).await? else {
                return Ok(Err(ClaimAdmission::ScopeHidden));
            };
            let private_space = !matches!(visibility.as_str(), "public" | "unlisted");
            let private_media: Option<bool> =
                sqlx::query_scalar(crate::sq("SELECT is_private FROM media WHERE filename=$1"))
                    .bind(name)
                    .fetch_optional(&mut **tx)
                    .await?;
            let destination =
                matches!(purpose, MutationPurpose::Move { destination } if name == destination);
            let needs_writer = matches!(
                purpose,
                MutationPurpose::Visibility | MutationPurpose::Metadata
            ) || destination
                || !is_admin
                || private_space
                || private_media.unwrap_or(false);
            if needs_writer {
                let Some(user_id) = actor_id else {
                    return Ok(Err(if private_space {
                        ClaimAdmission::ScopeHidden
                    } else {
                        ClaimAdmission::ScopeDenied
                    }));
                };
                let permission: Option<String> = sqlx::query_scalar(crate::sq(
                    "SELECT role FROM space_permissions WHERE user_id=$1 AND space_slug=$2",
                ))
                .bind(user_id)
                .bind(space)
                .fetch_optional(&mut **tx)
                .await?;
                if private_space
                    && !permission.as_deref().is_some_and(|role| {
                        matches!(
                            role,
                            "reader" | "author" | "editor" | "space-admin" | "admin"
                        )
                    })
                {
                    return Ok(Err(ClaimAdmission::ScopeHidden));
                }
                if !permission
                    .as_deref()
                    .is_some_and(crate::permissions::is_write_role)
                {
                    return Ok(Err(ClaimAdmission::ScopeDenied));
                }
            }
            if matches!(
                purpose,
                MutationPurpose::Visibility | MutationPurpose::Metadata
            ) {
                bypass_owner = true;
            }
        } else if matches!(
            purpose,
            MutationPurpose::Visibility | MutationPurpose::Metadata
        ) {
            let owner: Option<i64> =
                sqlx::query_scalar(crate::sq("SELECT uploaded_by FROM media WHERE filename=$1"))
                    .bind(name)
                    .fetch_optional(&mut **tx)
                    .await?
                    .flatten();
            if owner != actor_id {
                return Ok(Err(ClaimAdmission::ScopeDenied));
            }
            bypass_owner = false;
        }
    }
    Ok(Ok((actor_id, bypass_owner)))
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
    let mut retained = false;
    for name in &names {
        let old = sqlx::query_as::<_, Authority>(crate::sq(
            "SELECT token, uploaded_by, pending, verified FROM media_uploads WHERE filename = $1",
        ))
        .bind(name)
        .fetch_optional(&mut **tx)
        .await
        .context("reading existing media filename claim")?;
        if let Some(old) = old {
            if (!admin && (actor.is_none() || actor != old.uploaded_by))
                || (old.pending && !recovery)
                || (old.pending && locally_active(&old.token))
                || (!old.verified && !recovery && !upload)
            {
                return Ok(ClaimAdmission::Conflict);
            }
            if upload && !old.verified && !stored_files::may_retry(&mut tx, name).await? {
                return Ok(ClaimAdmission::Conflict);
            }
            let result = sqlx::query(crate::sq(
                "UPDATE media_uploads SET token = $1, pending = TRUE, verified = FALSE,
                 retain_authority = TRUE WHERE filename = $2 AND token = $3",
            ))
            .bind(&token)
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
            retained = true;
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
        armed: true,
        unknown_on_drop: true,
    };
    tx.commit().await?;
    Ok(ClaimAdmission::Claimed(claim, scoped_private))
}

impl Claim {
    /// A storage request may commit remotely even if its future disappears.
    pub fn storage_started(&mut self) {
        self.unknown_on_drop = true;
    }

    /// No storage request remains in flight or has an ambiguous outcome.
    pub fn storage_confirmed(&mut self) {
        self.unknown_on_drop = false;
    }

    /// Whether this operation inherited an uncertain filename authority.
    pub fn retained(&self) -> bool {
        self.retained
    }

    /// Lock and verify every claim before changing application metadata.
    /// Waits in the write queue with other claim operations; see `begin_write`.
    pub async fn transaction(&self) -> Result<WriteTransaction> {
        let mut tx = crate::begin_write(&self.pool).await?;
        self.verify(&mut tx).await?;
        Ok(tx)
    }

    /// Like [`Self::transaction`], for metadata changes that write an audit
    /// row naming `actor`. Returns the id the row names, `None` when that
    /// account was deleted after the claim was taken: the claim still
    /// finishes the work it authorized. See [`crate::audit::lock_actor`].
    pub async fn transaction_naming(
        &self,
        actor: Option<i64>,
    ) -> Result<(WriteTransaction, Option<i64>)> {
        let mut tx = crate::begin_write(&self.pool).await?;
        let actor = crate::audit::lock_actor(&mut tx, actor).await?;
        self.verify(&mut tx).await?;
        Ok((tx, actor))
    }

    /// Verify this claim in a caller's batch metadata transaction.
    pub async fn verify(&self, tx: &mut Transaction<'_, Db>) -> Result<()> {
        for name in &self.names {
            let result = sqlx::query(crate::sq(
                "UPDATE media_uploads SET token = token WHERE filename = $1 AND token = $2",
            ))
            .bind(name)
            .bind(&self.token)
            .execute(&mut **tx)
            .await
            .context("verifying media operation token")?;
            ensure!(
                result.rows_affected() == 1,
                "media operation was superseded"
            );
        }
        Ok(())
    }

    /// Preserve authority over a source replica left by a confirmed copy.
    /// The current verified row keeps its visibility; later name reuse does not.
    pub async fn retain_replica(&self, tx: &mut Transaction<'_, Db>) -> Result<()> {
        for name in &self.names {
            let result = sqlx::query(crate::sq(
                "UPDATE media_uploads SET retain_authority = TRUE WHERE filename = $1 AND token = $2",
            ))
            .bind(name)
            .bind(&self.token)
            .execute(&mut **tx)
            .await?;
            ensure!(
                result.rows_affected() == 1,
                "media operation was superseded"
            );
        }
        Ok(())
    }

    /// Release confirmed work, preserving any previously uncertain authority.
    pub async fn release(&self, tx: &mut Transaction<'_, Db>, verified: bool) -> Result<()> {
        for name in &self.names {
            self.release_name(tx, name, verified).await?;
        }
        Ok(())
    }

    async fn release_name(
        &self,
        tx: &mut Transaction<'_, Db>,
        name: &str,
        verified: bool,
    ) -> Result<()> {
        sqlx::query(crate::sq(
            "DELETE FROM media_uploads WHERE filename = $1 AND token = $2 AND retain_authority = FALSE",
        )).bind(name).bind(&self.token).execute(&mut **tx).await?;
        sqlx::query(crate::sq(
            "UPDATE media_uploads SET pending = FALSE, verified = verified OR $1,
             backend = CASE WHEN verified OR $1 THEN NULL ELSE backend END
             WHERE filename = $2 AND token = $3",
        ))
        .bind(verified)
        .bind(name)
        .bind(&self.token)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Mark a committed metadata transaction complete so Drop cannot undo it.
    pub fn committed(&mut self) {
        self.armed = false;
        active_tokens()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.token);
    }

    /// Complete a confirmed operation that needs no further metadata changes.
    pub async fn finish(mut self) -> Result<()> {
        let mut tx = self.transaction().await?;
        self.release(&mut tx, true).await?;
        tx.commit().await?;
        self.committed();
        Ok(())
    }

    /// Record an uncertain storage outcome before returning a retryable error.
    pub async fn uncertain(mut self) -> Result<()> {
        mark_uncertain(&self.pool, &self.token).await?;
        self.committed();
        Ok(())
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        active_tokens()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.token);
        if !self.armed {
            return;
        }
        // Cancellation may happen after a remote write committed. Never drop
        // its read/ownership authority just because the request disappeared.
        let pool = self.pool.clone();
        let token = self.token.clone();
        let unknown = self.unknown_on_drop;
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if unknown {
                    let _ = mark_uncertain(&pool, &token).await;
                } else {
                    let result: Result<()> = async {
                        let mut tx = crate::begin_write(&pool).await?;
                        sqlx::query(crate::sq("DELETE FROM media_uploads WHERE token = $1 AND retain_authority = FALSE"))
                            .bind(&token).execute(&mut **tx).await?;
                        sqlx::query(crate::sq("UPDATE media_uploads SET pending = FALSE WHERE token = $1"))
                            .bind(&token).execute(&mut **tx).await?;
                        tx.commit().await?;
                        Ok(())
                    }.await;
                    if let Err(error) = result { eprintln!("media claim cleanup failed: {error}"); }
                }
            });
        }
    }
}

/// Keep read and ownership authority for an operation whose storage outcome
/// is unknown, over the names it has not released.
async fn mark_uncertain(pool: &Pool, token: &str) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET pending = FALSE, verified = FALSE,
         retain_authority = TRUE WHERE token = $1 AND pending = TRUE",
    ))
    .bind(token)
    .execute(&mut **tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Find a completed upload with matching bytes and visibility in one folder.
/// Claims exclude unfinished and uncertain ones, not those in follow-up work.
pub async fn find_by_checksum(
    pool: &Pool,
    sha256: &str,
    folder: &str,
    is_private: bool,
    backend: &str,
) -> Result<Option<MediaRow>> {
    let rows = sqlx::query_as::<_, MediaRow>(crate::sq(
        "SELECT * FROM media m WHERE m.sha256=$1 AND m.is_private=$2 AND m.backend=$3
         AND NOT EXISTS(SELECT 1 FROM media_uploads u WHERE u.filename=m.filename AND (NOT u.verified OR u.retain_authority))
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
    if previous.is_some() && !claim.retained() {
        claim.release(&mut tx, false).await?;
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

/// Publish matching successful upload metadata, retaining private authority
/// when a previous request may still complete against the same object key.
/// The `media.upload` audit row names `requester`, as in [`publish_held`].
pub async fn publish(claim: Claim, row: &MediaRow, requester: Option<i64>) -> Result<MediaRow> {
    let (row, claim) = publish_held(claim, row, requester).await?;
    claim.finish().await?;
    Ok(row)
}

/// Publish verified original metadata while retaining its live operation claim
/// through all derivative and probe work owned by the upload. The upload's
/// `media.upload` audit row commits with the metadata and names `requester`,
/// the account that made the upload request (`None` for the instance token).
/// A retry that supersedes another upload's claim keeps that claim's owner,
/// so the requester can differ from the owner the row records.
pub async fn publish_held(
    mut claim: Claim,
    row: &MediaRow,
    requester: Option<i64>,
) -> Result<(MediaRow, Claim)> {
    let owner_sql = "SELECT uploaded_by FROM media_uploads WHERE filename = $1 AND token = $2";
    let mut tx = crate::begin_write(&claim.pool).await?;
    // Lock the owner and the audited account before the claim's rows, which
    // an account delete's cascade also updates; then read the owner again,
    // cleared if its account was deleted before the lock. The two accounts
    // are locked lowest id first, the order the expired-session sweep and
    // other multi-account writes take, so neither waits on the other in turn.
    let claimed: Option<Option<i64>> = sqlx::query_scalar(crate::sq(owner_sql))
        .bind(&row.filename)
        .bind(&claim.token)
        .fetch_optional(&mut **tx)
        .await?;
    let mut accounts: Vec<i64> = claimed.flatten().into_iter().chain(requester).collect();
    accounts.sort_unstable();
    accounts.dedup();
    let mut locked = Vec::new();
    for account in accounts {
        locked.extend(crate::audit::lock_actor(&mut tx, Some(account)).await?);
    }
    let requester = requester.filter(|id| locked.contains(id));
    claim.verify(&mut tx).await?;
    let mut row = row.clone();
    row.uploaded_by = sqlx::query_scalar(crate::sq(owner_sql))
        .bind(&row.filename)
        .bind(&claim.token)
        .fetch_one(&mut **tx)
        .await?;
    row.is_private |= claim.retained();
    crate::media::upsert(&mut **tx, &row).await?;
    sqlx::query(crate::sq(
        "UPDATE media SET is_private = $1 WHERE filename = $2",
    ))
    .bind(row.is_private)
    .bind(&row.filename)
    .execute(&mut **tx)
    .await?;
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET verified = TRUE WHERE token = $1",
    ))
    .bind(&claim.token)
    .execute(&mut **tx)
    .await?;
    crate::audit::log_in(
        &mut tx,
        requester,
        crate::audit::actions::MEDIA_UPLOAD,
        Some("media"),
        Some(&row.filename),
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    claim.storage_confirmed();
    Ok((row, claim))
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

mod encodes;
mod moved_name;
mod mutation_authority;
mod stored_files;
pub use mutation_authority::*;
pub use stored_files::storage_of_closed_name;

#[cfg(test)]
mod tests;
