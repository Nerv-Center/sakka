//! What a move leaves under a file's old name. The move is committed by then,
//! so nothing here can fail it.

use sakka_db::media::uploads::Claim;

/// Delete what is left under the old name `from` of a moved file, which `claim`
/// still holds, and free the name: the files made from it and, where a rename
/// copies, the original. Whoever used the name again could make an old file
/// public, so when a deletion fails the name stays blocked. Returns whether the
/// storage answered.
pub(super) async fn clear(
    backend: &dyn sakka_media::MediaBackend,
    claim: Claim,
    from: &str,
) -> bool {
    let deleted = async {
        if backend.rename_copies() {
            backend.delete(from).await?;
        }
        super::super::operations::delete_variants(backend, from).await
    }
    .await;
    let answered = !deleted.as_ref().is_err_and(sakka_media::is_unanswered);
    let settled = match deleted {
        Ok(()) => claim.finish().await,
        Err(error) => {
            tracing::warn!(
                filename = %from,
                error = %format!("{error:#}"),
                "Media moved but its old files could not be deleted; the old name stays blocked"
            );
            claim.uncertain().await
        }
    };
    if let Err(error) = settled {
        tracing::error!(filename = %from, %error, "could not settle the old name of a moved file");
    }
    answered
}
