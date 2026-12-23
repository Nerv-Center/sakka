//! What a move leaves under a file's old name. The move is committed by then,
//! so nothing here can fail it.

use sakka_db::media::uploads::Claim;

/// Delete the files made from a moved file under its old name `from`, which
/// `claim` still holds, and free the name. Whoever used the name again could
/// make an old derivative public, so when a deletion fails the name stays
/// blocked.
pub(super) async fn clear(backend: &dyn sakka_media::MediaBackend, claim: Claim, from: &str) {
    let settled = match super::super::operations::delete_variants(backend, from).await {
        Ok(()) => claim.finish().await,
        Err(error) => {
            tracing::warn!(
                filename = %from,
                error = %format!("{error:#}"),
                "Media moved but the files made from it could not be deleted; its old name stays blocked"
            );
            claim.uncertain().await
        }
    };
    if let Err(error) = settled {
        tracing::error!(filename = %from, %error, "could not settle the old name of a moved file");
    }
}
