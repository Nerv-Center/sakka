//! The one way a background job enters the queue or returns to it.
//!
//! [`admit`] checks, in one write transaction, that the presented credential
//! is still current, that the new row's creator holds the authority it claims
//! (`CREATOR` from [`super::fence`], which includes reach to the source), and
//! that the creator is under its in-flight limit. The source's revision is
//! stamped in the same transaction, after the credential check, so a refused
//! job writes nothing. A concurrent revocation either commits first and
//! refuses the job, or waits for it.

use anyhow::Result;

use super::fence;
use super::{JobAuthority, prune_terminal_for_creator};
use crate::Pool;

/// In-flight (pending and processing) jobs one uploader may hold.
pub const UPLOADER_IN_FLIGHT_LIMIT: i64 = 50;
/// In-flight jobs one submit key may hold. A machine client gets a larger
/// bound than an interactive uploader.
pub const SUBMIT_KEY_IN_FLIGHT_LIMIT: i64 = 1000;

/// A request to queue a job, or to queue a failed one again.
pub struct Admission<'a> {
    pub authority: JobAuthority,
    /// Hash of the credential the request presented: the session or personal
    /// token for `Admin` and `Uploader`, the submit key for `SubmitKey`.
    /// `System` presents none.
    pub presented: Option<&'a str>,
    pub media_filename: &'a str,
    pub backend: &'a str,
    pub kind: &'a str,
    pub quality: i64,
    pub params_json: Option<&'a str>,
    /// The source revision the caller checked the media row against. The
    /// admission is refused with an error when the source's revision is no
    /// longer this one. `None` when the source had no revision yet; it is
    /// stamped in the admitting transaction.
    pub expected_version: Option<&'a str>,
    /// The media row the caller checked the job against. The admission is
    /// refused with an error when the source is no longer this row or its
    /// storage outcome is not verified. `None` skips the check.
    pub expected_source: Option<&'a crate::media::MediaRow>,
    /// Requeue this terminally failed job instead of inserting a new one. The
    /// job is attributed to the admission's authority from then on.
    pub retry_of: Option<i64>,
    /// Who runs the job. A retry requeues only a job admitted for the same
    /// route.
    pub route: JobRoute,
}

/// Who runs an admitted job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobRoute {
    /// Sakka's own worker plane claims it.
    Local,
    /// A remote hub claims it. Sakka keeps the row to check the job's
    /// capabilities and limits; local workers never claim it.
    Hub,
}

impl JobRoute {
    fn is_hub(self) -> bool {
        match self {
            Self::Local => false,
            Self::Hub => true,
        }
    }
}

/// Which check refused a credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revocation {
    /// The presented session, token or key is no longer active.
    Credential,
    /// The account no longer holds the role the job needs.
    Authority,
}

/// What [`admit`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// The job is queued under this id.
    Admitted(i64),
    /// The creator cannot reach the source, or the retried job is not failed.
    /// Answer as not found.
    Hidden,
    /// The creator already holds its limit of in-flight jobs.
    OverQuota,
    Revoked(Revocation),
}

/// Queue a job, or requeue a failed one, under `admission.authority`.
pub async fn admit(pool: &Pool, admission: Admission<'_>) -> Result<Admit> {
    let mut tx = crate::begin_write(pool).await?;
    if let Some(revoked) = hold_credential(&mut tx, &admission).await? {
        return Ok(Admit::Revoked(revoked));
    }
    // The source is checked only once the credential holds: revoking a
    // credential can also change the source row (an account delete clears its
    // uploader), and such a request is refused as revoked.
    if let Some(expected) = admission.expected_source {
        check_source_in(&mut tx, expected).await?;
    }
    // Stamped only once the credential holds, so a refused admission leaves
    // no revision row behind.
    let version = crate::media::versions::ensure_in(&mut tx, admission.media_filename).await?;
    if let Some(expected) = admission.expected_version {
        anyhow::ensure!(version == expected, "media changed before job submission");
    }
    let id = match admission.retry_of {
        Some(id) => {
            if !requeue_in(&mut tx, id, &admission).await? {
                return Ok(Admit::Hidden);
            }
            id
        }
        None => insert_in(&mut tx, &admission).await?,
    };
    let held: bool = sqlx::query_scalar(crate::sq(&format!(
        "SELECT {} FROM baitai_jobs j WHERE j.id = $1",
        fence::creator()
    )))
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    if !held {
        return Ok(Admit::Hidden);
    }
    let limit = match admission.authority {
        JobAuthority::Uploader(_) => Some(UPLOADER_IN_FLIGHT_LIMIT),
        JobAuthority::SubmitKey(_) => Some(SUBMIT_KEY_IN_FLIGHT_LIMIT),
        JobAuthority::Admin(_) | JobAuthority::System => None,
    };
    if let Some(limit) = limit
        && in_flight_in(&mut tx, admission.authority, id).await? >= limit
    {
        return Ok(Admit::OverQuota);
    }
    tx.commit().await?;
    if admission.retry_of.is_some() {
        let (user, key) = admission.authority.creator_columns();
        prune_terminal_for_creator(pool, user, key).await?;
    }
    Ok(Admit::Admitted(id))
}

/// Fail unless the source still is `expected` and its storage outcome is
/// verified.
async fn check_source_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    expected: &crate::media::MediaRow,
) -> Result<()> {
    let current = crate::media::find(&mut **tx, &expected.filename)
        .await?
        .ok_or_else(|| anyhow::anyhow!("media is no longer indexed"))?;
    anyhow::ensure!(
        current.backend == expected.backend
            && current.sha256 == expected.sha256
            && current.uploaded_by == expected.uploaded_by
            && current.uploaded_at == expected.uploaded_at
            && current.is_private == expected.is_private,
        "media changed before job submission"
    );
    anyhow::ensure!(
        !crate::media::uploads::read_blocked(&mut **tx, &expected.filename).await?,
        "media storage outcome is not verified"
    );
    Ok(())
}

/// Lock and recheck the presented credential. `None` means it holds.
async fn hold_credential(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    admission: &Admission<'_>,
) -> Result<Option<Revocation>> {
    match admission.authority {
        JobAuthority::Admin(user_id) | JobAuthority::Uploader(user_id) => {
            let Some(hash) = admission.presented else {
                return Ok(Some(Revocation::Credential));
            };
            if !crate::users::lock_active_credential(tx, user_id, hash).await? {
                return Ok(Some(Revocation::Credential));
            }
            if matches!(admission.authority, JobAuthority::Admin(_)) {
                let role: Option<String> =
                    sqlx::query_scalar(crate::sq("SELECT role FROM users WHERE id = $1"))
                        .bind(user_id)
                        .fetch_optional(&mut **tx)
                        .await?;
                if role.as_deref() != Some("admin") {
                    return Ok(Some(Revocation::Authority));
                }
            }
            Ok(None)
        }
        JobAuthority::SubmitKey(key_id) => {
            let Some(hash) = admission.presented else {
                return Ok(Some(Revocation::Credential));
            };
            let current: Option<i64> = sqlx::query_scalar(crate::sq(&format!(
                "UPDATE baitai_api_keys SET id = id
                  WHERE id = $1 AND key_hash = $2 AND role = 'submit' AND revoked = FALSE
                    AND {}
                  RETURNING id",
                crate::baitai_api_keys::owner_not_disabled("owner_user_id")
            )))
            .bind(key_id)
            .bind(hash)
            .fetch_optional(&mut **tx)
            .await?;
            Ok(current.is_none().then_some(Revocation::Credential))
        }
        JobAuthority::System => Ok(None),
    }
}

async fn insert_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    admission: &Admission<'_>,
) -> Result<i64> {
    let now = sakka_content::dates::now_seconds();
    let (created_by, created_by_key) = admission.authority.creator_columns();
    let space = sakka_content::media_scope::scoped_prefix(admission.media_filename);
    let id = sqlx::query_scalar::<_, i64>(crate::sq(
        "INSERT INTO baitai_jobs
            (media_filename, space, backend, kind, quality, params_json, status, progress,
             attempts, created_at, created_by, created_by_key, authority, source_version,
             hub_routed)
         VALUES ($1, $2, $3, $4, $5, $6, 'pending', 0, 0, $7, $8, $9, $10,
                 (SELECT version FROM media_versions WHERE filename = $1), $11)
         RETURNING id",
    ))
    .bind(admission.media_filename)
    .bind(space)
    .bind(admission.backend)
    .bind(admission.kind)
    .bind(admission.quality)
    .bind(admission.params_json)
    .bind(now)
    .bind(created_by)
    .bind(created_by_key)
    .bind(fence::JobAuthorityKind::of(admission.authority).as_str())
    .bind(admission.route.is_hub())
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

/// Requeue a failed job under the admission's authority, bound to the
/// source's current revision. False when no failed job has that id.
async fn requeue_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    id: i64,
    admission: &Admission<'_>,
) -> Result<bool> {
    let (created_by, created_by_key) = admission.authority.creator_columns();
    let result = sqlx::query(crate::sq(
        "UPDATE baitai_jobs
            SET status = 'pending', attempts = 0, progress = 0,
                claimed_by = NULL, claimed_at = NULL, claim_token = NULL,
                last_error = NULL, error_log = NULL,
                completed_at = NULL,
                download_url = NULL, outputs_json = NULL,
                source_version = (SELECT version FROM media_versions
                                   WHERE filename = baitai_jobs.media_filename),
                authority = $1, created_by = $2, created_by_key = $3
          WHERE id = $4 AND status = 'failed' AND hub_routed = $5",
    ))
    .bind(fence::JobAuthorityKind::of(admission.authority).as_str())
    .bind(created_by)
    .bind(created_by_key)
    .bind(id)
    .bind(admission.route.is_hub())
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// The creator's in-flight jobs other than `except`.
async fn in_flight_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    authority: JobAuthority,
    except: i64,
) -> Result<i64> {
    let (column, id) = match authority {
        JobAuthority::Uploader(user) | JobAuthority::Admin(user) => ("created_by", user),
        JobAuthority::SubmitKey(key) => ("created_by_key", key),
        JobAuthority::System => return Ok(0),
    };
    let count: i64 = sqlx::query_scalar(crate::sq(&format!(
        "SELECT COUNT(*) FROM baitai_jobs
          WHERE {column} = $1 AND id <> $2 AND status IN ('pending', 'processing')"
    )))
    .bind(id)
    .bind(except)
    .fetch_one(&mut **tx)
    .await?;
    Ok(count)
}
