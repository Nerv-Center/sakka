//! A record that only versions of the current file may remain counts for the
//! next file of the name, and never replaces a record about the file itself.

use super::*;
use crate::test_support::HANG_LIMIT;

const NAME: &str = "clip.mov";

fn row() -> MediaRow {
    MediaRow {
        filename: NAME.into(),
        content_type: "video/quicktime".into(),
        size: 1,
        sha256: "sha-clip".into(),
        uploaded_at: 1,
        uploaded_by: None,
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    }
}

async fn stored() -> Pool {
    let pool = crate::test_support::pool().await;
    crate::media::upsert(&pool, &row()).await.unwrap();
    pool
}

async fn claim(pool: &Pool, names: &[&str]) -> Claim {
    let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
    acquire(pool, &names, None, true, true, false)
        .await
        .unwrap()
        .expect("the names are free")
}

/// Whether the record of `NAME` is only about versions, or `None` without one.
async fn only_versions(pool: &Pool) -> Option<bool> {
    let record: Option<(bool, bool)> = sqlx::query_as(crate::sq(
        "SELECT retain_authority, own_versions_only FROM media_uploads WHERE filename = $1",
    ))
    .bind(NAME)
    .fetch_optional(pool)
    .await
    .unwrap();
    record.map(|(kept, only_versions)| {
        assert!(kept);
        only_versions
    })
}

async fn record_versions(pool: &Pool) {
    let mut claim = claim(pool, &[NAME]).await;
    claim.record_versions().await.unwrap();
    claim.finish_unchanged().await.unwrap();
}

#[tokio::test]
async fn a_record_of_versions_lasts_while_the_file_has_its_name() {
    for end in ["deleted", "moved", "unknown", "crashed"] {
        let pool = stored().await;
        record_versions(&pool).await;
        for _ in 0..2 {
            assert_eq!(only_versions(&pool).await, Some(true), "{end}");
            let claim = claim(&pool, &[NAME]).await;
            assert!(claim.retained(), "{end}");
            assert!(!claim.fully_retained(), "{end}");
            claim.finish().await.unwrap();
        }

        match end {
            "deleted" => {
                let mut claim = claim(&pool, &[NAME]).await;
                let mut tx = claim.transaction().await.unwrap();
                crate::media::delete(&mut **tx, NAME).await.unwrap();
                claim.release(&mut tx, true).await.unwrap();
                tx.commit().await.unwrap();
                claim.committed();
            }
            "moved" => {
                const NEW: &str = "news/clip.mov";
                let mut claim = claim(&pool, &[NAME, NEW]).await;
                let mut tx = claim.transaction().await.unwrap();
                let new_row = MediaRow {
                    filename: NEW.into(),
                    ..row()
                };
                crate::media::rename::rename_row(&mut tx, NAME, &new_row)
                    .await
                    .unwrap();
                claim.release_except(&mut tx, NAME).await.unwrap();
                tx.commit().await.unwrap();
                claim.narrow_to(NAME);
                claim.finish().await.unwrap();
            }
            "unknown" => claim(&pool, &[NAME]).await.uncertain().await.unwrap(),
            // A claim of a server that stopped is never ended.
            _ => {
                sqlx::query("UPDATE media_uploads SET pending = TRUE")
                    .execute(&pool)
                    .await
                    .unwrap();
                claim(&pool, &[NAME]).await.finish().await.unwrap();
            }
        }
        assert_eq!(only_versions(&pool).await, Some(false), "{end}");
        // A new file does not turn it back.
        crate::media::upsert(&pool, &row()).await.unwrap();
        let claim = claim(&pool, &[NAME]).await;
        assert!(claim.fully_retained(), "{end}");
        claim.finish().await.unwrap();
        assert_eq!(only_versions(&pool).await, Some(false), "{end}");
    }
}

#[tokio::test]
async fn a_record_of_versions_never_replaces_one_of_the_file() {
    for versions_first in [false, true] {
        for one_claim in [false, true] {
            let case = format!("versions first: {versions_first}, one claim: {one_claim}");
            let pool = stored().await;
            let mut open = claim(&pool, &[NAME]).await;
            for versions in [versions_first, !versions_first] {
                if versions {
                    open.record_versions().await.unwrap();
                } else {
                    open.record_replica().await.unwrap();
                }
                if !one_claim {
                    open.finish_unchanged().await.unwrap();
                    open = claim(&pool, &[NAME]).await;
                }
            }
            open.finish_unchanged().await.unwrap();
            assert_eq!(only_versions(&pool).await, Some(false), "{case}");
        }
    }
}

#[tokio::test]
async fn a_dropped_claim_records_the_versions_it_could_not_record() {
    use crate::test_support::{allow_write, reject_write_when};
    let pool = stored().await;
    let mut open = claim(&pool, &[NAME]).await;
    // Only the record of a file that is still claimed fails.
    let condition = "NEW.retain_authority AND NOT NEW.verified";
    reject_write_when(&pool, "media_uploads", "UPDATE", condition).await;
    open.record_versions().await.unwrap_err();
    drop(open);
    tokio::time::timeout(HANG_LIMIT, async {
        while read_blocked(&pool, NAME).await.unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the dropped claim frees the file");
    allow_write(&pool, "media_uploads", "UPDATE").await;
    assert_eq!(only_versions(&pool).await, Some(true));
}

#[tokio::test]
async fn a_file_with_versions_left_over_is_found_by_its_bytes() {
    let pool = stored().await;
    record_versions(&pool).await;
    for expected in [true, false] {
        let found = find_by_checksum(&pool, "sha-clip", "", false, "local")
            .await
            .unwrap();
        assert_eq!(found.is_some(), expected);
        let mut claim = claim(&pool, &[NAME]).await;
        claim.record_replica().await.unwrap();
        claim.finish_unchanged().await.unwrap();
    }
}
