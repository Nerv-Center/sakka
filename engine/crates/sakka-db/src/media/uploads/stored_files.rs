//! Names whose files may still be in a storage although the library no longer
//! knows them: a deletion failed, or a move ended before its result was known.

use crate::{Db, Pool};
use anyhow::Result;
use sqlx::Transaction;

/// Whether an upload may use the unverified name `filename` again. It may retry
/// an upload whose result is unknown, which has a row in the library. A name
/// without one can still have files of another upload, and only a delete, which
/// removes them, frees it.
pub(super) async fn may_retry(tx: &mut Transaction<'_, Db>, filename: &str) -> Result<bool> {
    Ok(crate::media::find(&mut **tx, filename).await?.is_some())
}

/// Note for each name claimed with `token` which storage holds its files: the
/// one in its row or, for the new name of a move, the one of the moved file. A
/// name without either keeps what an earlier claim noted.
pub(super) async fn record_storage(tx: &mut Transaction<'_, Db>, token: &str) -> Result<()> {
    sqlx::query(crate::sq(
        "UPDATE media_uploads SET backend = COALESCE(
             (SELECT m.backend FROM media m WHERE m.filename = media_uploads.filename),
             (SELECT MIN(m.backend) FROM media m
              JOIN media_uploads c ON c.filename = m.filename WHERE c.token = $1),
             backend)
         WHERE token = $1",
    ))
    .bind(token)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The storage that may still hold files of `filename`, a name without a row
/// in the library. `None` when nothing is left or the storage was not noted.
pub async fn storage_of_closed_name(pool: &Pool, filename: &str) -> Result<Option<String>> {
    let storage: Option<Option<String>> = sqlx::query_scalar(crate::sq(
        "SELECT backend FROM media_uploads WHERE filename = $1",
    ))
    .bind(filename)
    .fetch_optional(pool)
    .await?;
    Ok(storage.flatten())
}

#[cfg(test)]
mod tests {
    use super::storage_of_closed_name;
    use crate::media::{MediaRow, uploads};

    fn row(owner: i64) -> MediaRow {
        MediaRow {
            filename: "clip.mov".into(),
            content_type: "video/quicktime".into(),
            size: 1,
            sha256: "sha-clip".into(),
            uploaded_at: 1,
            uploaded_by: Some(owner),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        }
    }

    /// Delete the file and its row, with the files gone or possibly still there.
    async fn delete(pool: &crate::Pool, files_gone: bool) {
        let name = ["clip.mov".to_owned()];
        let claim = uploads::acquire(pool, &name, None, true, true, false)
            .await
            .unwrap()
            .expect("a delete may take the name");
        let mut tx = claim.transaction().await.unwrap();
        crate::media::delete(&mut **tx, "clip.mov").await.unwrap();
        tx.commit().await.unwrap();
        if files_gone {
            claim.finish().await.unwrap();
        } else {
            claim.uncertain().await.unwrap();
        }
    }

    #[tokio::test]
    async fn only_a_delete_frees_a_name_whose_files_may_remain() {
        let pool = crate::test_support::pool().await;
        let owner = crate::users::create(&pool, "owner", "*", crate::users::Role::User)
            .await
            .unwrap();
        crate::media::upsert(&pool, &row(owner)).await.unwrap();
        delete(&pool, false).await;
        for (actor, admin) in [(Some(owner), false), (None, true)] {
            let taken = uploads::reserve(&pool, &row(owner), actor, admin)
                .await
                .unwrap();
            assert!(taken.is_none(), "admin: {admin}");
        }

        delete(&pool, true).await;
        // An upload that wrote nothing leaves the name as it was.
        for _ in 0..2 {
            let (claim, previous) = uploads::reserve(&pool, &row(owner), Some(owner), false)
                .await
                .unwrap()
                .expect("the name is free");
            uploads::reject(claim, previous.as_ref(), "clip.mov")
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn a_closed_name_keeps_the_storage_of_its_files() {
        let pool = crate::test_support::pool().await;
        let owner = crate::users::create(&pool, "owner", "*", crate::users::Role::User)
            .await
            .unwrap();
        let stored = MediaRow {
            backend: "archive".into(),
            ..row(owner)
        };
        crate::media::upsert(&pool, &stored).await.unwrap();
        // The new name of a move sorts before or after the old one.
        for new_name in ["a.mov", "z.mov"] {
            let names = ["clip.mov".to_owned(), new_name.to_owned()];
            let claim = uploads::acquire(&pool, &names, None, true, false, false)
                .await
                .unwrap()
                .unwrap();
            claim.finish_unchanged_except(new_name).await.unwrap();
            let storage = storage_of_closed_name(&pool, new_name).await.unwrap();
            assert_eq!(storage.as_deref(), Some("archive"), "{new_name}");
        }

        // Another failed delete does not forget it, and a completed one does.
        for files_gone in [false, false, true] {
            delete(&pool, files_gone).await;
            let storage = storage_of_closed_name(&pool, "clip.mov").await.unwrap();
            assert_eq!(storage.as_deref(), (!files_gone).then_some("archive"));
        }
    }
}
