//! The final authority check of a media mutation, made in the transaction
//! that commits its metadata.
//!
//! A claim checks authority when it reserves filenames, before any storage
//! I/O. Moving bytes can take long enough for a revocation to finish in
//! between, so the metadata write rechecks the same policy under the user and
//! space locks. When it is refused, the caller undoes its storage I/O instead
//! of committing.

use super::{ClaimAdmission, MutationPurpose, current_mutator};
use crate::Db;
use anyhow::Result;
use sqlx::Transaction;

/// Current permission to commit a media mutation's metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationAuthority {
    Allowed,
    CredentialRevoked,
    ScopeDenied,
    ScopeHidden,
}

/// Recheck the presenting credential and the purpose's media policy for
/// `names` inside `tx`, after the claim was reserved and its storage I/O ran.
pub async fn authorize_mutation(
    tx: &mut Transaction<'_, Db>,
    actor: crate::grant_authority::GrantActor<'_>,
    purpose: MutationPurpose<'_>,
    names: &[String],
) -> Result<MutationAuthority> {
    Ok(match current_mutator(tx, actor, purpose, names).await? {
        Ok(_) => MutationAuthority::Allowed,
        Err(ClaimAdmission::CredentialRevoked) => MutationAuthority::CredentialRevoked,
        Err(ClaimAdmission::ScopeDenied) => MutationAuthority::ScopeDenied,
        Err(ClaimAdmission::ScopeHidden) => MutationAuthority::ScopeHidden,
        Err(ClaimAdmission::Claimed(..) | ClaimAdmission::Conflict) => {
            unreachable!("a policy check reserves no claim")
        }
    })
}

/// Recheck a visibility change at its final metadata write.
pub async fn authorize_visibility(
    tx: &mut Transaction<'_, Db>,
    actor: crate::grant_authority::GrantActor<'_>,
    filename: &str,
) -> Result<MutationAuthority> {
    authorize_mutation(
        tx,
        actor,
        MutationPurpose::Visibility,
        &[filename.to_owned()],
    )
    .await
}
