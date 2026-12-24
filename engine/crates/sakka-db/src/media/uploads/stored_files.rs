//! Names whose files may still be in a storage although the library no longer
//! knows them: a deletion failed, or a move ended before its result was known.

use crate::{Db, Pool};
use anyhow::Result;
use sqlx::Transaction;

/// Whether an upload may use `filename`, a name with an earlier claim. A
/// verified name is taken while it has a row in the library, and free after
/// that. An unverified one with a row is an upload whose result is unknown,
/// which may be retried. Without a row it can still have files of another
/// upload, and only a delete, which removes them, frees it.
pub(super) async fn may_upload(
    tx: &mut Transaction<'_, Db>,
    filename: &str,
    verified: bool,
) -> Result<bool> {
    let has_row = crate::media::find(&mut **tx, filename).await?.is_some();
    Ok(verified != has_row)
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
        let private = MediaRow {
            is_private: true,
            ..row(owner)
        };
        crate::media::upsert(&pool, &row(owner)).await.unwrap();
        delete(&pool, false).await;
        for (actor, admin) in [(Some(owner), false), (Some(owner), true)] {
            let taken = uploads::reserve(&pool, &private, actor, admin)
                .await
                .unwrap();
            assert!(taken.is_none(), "admin: {admin}");
        }

        delete(&pool, true).await;
        // An upload that wrote nothing leaves the name as it was.
        for _ in 0..2 {
            let (claim, previous) = uploads::reserve(&pool, &private, Some(owner), false)
                .await
                .unwrap()
                .expect("the name is free");
            uploads::reject(claim, previous.as_ref(), "clip.mov")
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn an_upload_takes_no_name_that_another_account_used() {
        for (deleted, verified) in [(false, true), (false, false), (true, true), (true, false)] {
            let pool = crate::test_support::pool().await;
            let mut accounts = Vec::new();
            for name in ["earlier", "uploader"] {
                let id = crate::users::create(&pool, name, "*", crate::users::Role::Admin);
                accounts.push(id.await.unwrap());
            }
            let (earlier, uploader) = (accounts[0], accounts[1]);
            if !verified {
                crate::media::upsert(&pool, &row(earlier)).await.unwrap();
            }
            sqlx::query(crate::sq(
                "INSERT INTO media_uploads
                 (filename, token, uploaded_by, pending, verified, retain_authority)
                 VALUES ('clip.mov', 'earlier', $1, FALSE, $2, TRUE)",
            ))
            .bind(earlier)
            .bind(verified)
            .execute(&pool)
            .await
            .unwrap();
            if deleted {
                crate::users::delete(&pool, earlier).await.unwrap();
            }
            for (actor, admin) in [
                (Some(uploader), false),
                (Some(uploader), true),
                (None, true),
            ] {
                for is_private in [false, true] {
                    let upload = MediaRow {
                        is_private,
                        ..row(uploader)
                    };
                    let reserved = uploads::reserve(&pool, &upload, actor, admin)
                        .await
                        .unwrap();
                    let case = format!("{actor:?}, admin: {admin}, private: {is_private}");
                    assert!(
                        reserved.is_none(),
                        "{case}, deleted: {deleted}, verified: {verified}"
                    );
                }
            }
            // An administrator may still change or delete what is there.
            let name = ["clip.mov".to_owned()];
            let claim = uploads::acquire(&pool, &name, Some(uploader), true, true, false)
                .await
                .unwrap()
                .expect("an administrator may take the name");
            claim.finish_unchanged().await.unwrap();
        }
    }

    #[tokio::test]
    async fn an_upload_takes_only_a_free_name_or_one_whose_upload_is_unknown() {
        for (verified, has_row, is_private, allowed) in [
            (true, true, false, false),
            (true, true, true, false),
            // Files of the earlier upload must not appear at a public address.
            (true, false, false, false),
            (true, false, true, true),
            (false, true, false, true),
            (false, true, true, true),
            (false, false, false, false),
            (false, false, true, false),
        ] {
            let case = format!("verified: {verified}, row: {has_row}, private: {is_private}");
            let pool = crate::test_support::pool().await;
            let owner = crate::users::create(&pool, "owner", "*", crate::users::Role::User)
                .await
                .unwrap();
            if has_row {
                crate::media::upsert(&pool, &row(owner)).await.unwrap();
            }
            sqlx::query(crate::sq(
                "INSERT INTO media_uploads
                 (filename, token, uploaded_by, pending, verified, retain_authority)
                 VALUES ('clip.mov', 'earlier', $1, FALSE, $2, TRUE)",
            ))
            .bind(owner)
            .bind(verified)
            .execute(&pool)
            .await
            .unwrap();

            let upload = MediaRow {
                is_private,
                ..row(owner)
            };
            let reserved = uploads::reserve(&pool, &upload, Some(owner), false)
                .await
                .unwrap();
            assert_eq!(reserved.is_some(), allowed, "{case}");
            if let Some((claim, previous)) = reserved {
                uploads::reject(claim, previous.as_ref(), "clip.mov")
                    .await
                    .unwrap();
            }
            // An upload that wrote nothing leaves the name as it was.
            let after: (bool, bool) = sqlx::query_as("SELECT pending, verified FROM media_uploads")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(after, (false, verified), "{case}");
            let stored = crate::media::find(&pool, "clip.mov").await.unwrap();
            assert_eq!(stored.is_some(), has_row, "{case}");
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
