//! Names whose files may still be in a storage although the library no longer
//! knows them: a deletion failed, or a move ended before its result was known.

use crate::Db;
use anyhow::Result;
use sqlx::Transaction;

/// Whether an upload may use the unverified name `filename` again. It may retry
/// an upload whose result is unknown, which has a row in the library. A name
/// without one can still have files of another upload, and only a delete, which
/// removes them, frees it.
pub(super) async fn may_retry(tx: &mut Transaction<'_, Db>, filename: &str) -> Result<bool> {
    Ok(crate::media::find(&mut **tx, filename).await?.is_some())
}

#[cfg(test)]
mod tests {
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
}
