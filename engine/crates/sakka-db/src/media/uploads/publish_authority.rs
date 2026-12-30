//! The final authority check of an upload, made in the transaction that
//! publishes the file.
//!
//! [`reserve_authorized`](super::reserve_authorized) checks the uploader
//! before the file is written to storage. A slow storage leaves room for a
//! sign-out, a revoked token, a disabled account or a lost space role to
//! finish before the file is published, so publishing checks the same again.

use super::{
    Claim, ClaimAdmission, UploadActor, current_uploader, lock_publication_accounts,
    write_publication,
};
use crate::media::MediaRow;
use anyhow::Result;

/// Why an upload may no longer be stored under the name it asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadRefusal {
    CredentialRevoked,
    ScopeDenied,
    ScopeHidden,
    /// The space turned private and the storage chosen for a public file must
    /// not hold one of a private space.
    SpaceBecamePrivate,
}

/// The result of publishing an upload under current authority.
pub enum AuthorizedPublish {
    Published(MediaRow, Claim),
    /// Nothing was published. The file is still in storage and the claim still
    /// holds its name, so the caller deletes the file and ends the claim.
    Refused(Claim, UploadRefusal),
}

/// Publish the verified metadata of the upload of `actor`, only while the
/// credential it presented, its account and its space role still allow the
/// upload. The upload's `media.upload` audit row commits with the metadata and
/// names that account. A file whose space turned private in the meantime is
/// private, or refused unless `private_allowed`. The claim stays held for the
/// derivative and probe work of the upload.
///
/// Fails when another operation has taken over the name, so a caller deletes a
/// refused file only while the name is still its own.
pub async fn publish_authorized(
    mut claim: Claim,
    row: &MediaRow,
    actor: UploadActor<'_>,
    private_allowed: bool,
) -> Result<AuthorizedPublish> {
    let requester = match actor {
        UploadActor::GlobalToken => None,
        UploadActor::Personal { user_id, .. } => Some(user_id),
    };
    let mut tx = crate::begin_write(&claim.pool).await?;
    // The check below locks the account for writing. Taken after the weaker
    // lock of `lock_publication_accounts`, that lock would deadlock with a
    // deletion of the account.
    if let Some(user_id) = requester {
        crate::grant_authority::lock_user(&mut tx, user_id).await?;
    }
    let requester = lock_publication_accounts(&mut tx, &claim, row, requester).await?;
    let refusal = match current_uploader(&mut tx, actor, &row.filename).await? {
        Ok(current) if current.scoped_private && !row.is_private && !private_allowed => {
            UploadRefusal::SpaceBecamePrivate
        }
        Ok(current) => {
            let mut row = row.clone();
            row.is_private |= current.scoped_private;
            let row = write_publication(&mut tx, &claim, &row, requester).await?;
            tx.commit().await?;
            claim.storage_confirmed();
            return Ok(AuthorizedPublish::Published(row, claim));
        }
        Err(ClaimAdmission::CredentialRevoked) => UploadRefusal::CredentialRevoked,
        Err(ClaimAdmission::ScopeDenied) => UploadRefusal::ScopeDenied,
        Err(ClaimAdmission::ScopeHidden) => UploadRefusal::ScopeHidden,
        Err(ClaimAdmission::Claimed(..) | ClaimAdmission::Conflict) => {
            unreachable!("an uploader check reserves no claim")
        }
    };
    claim.verify(&mut tx).await?;
    Ok(AuthorizedPublish::Refused(claim, refusal))
}
