//! Filename claims preserve authority through collisions and remote uncertainty.

use super::*;
use crate::media::upload_limits::UploadLimits;

mod publish_authority;

async fn owner(pool: &Pool, name: &str) -> i64 {
    crate::users::create(pool, name, "*", crate::users::Role::User)
        .await
        .unwrap()
}

fn media_row(owner: i64) -> MediaRow {
    MediaRow {
        filename: "original.pdf".into(),
        content_type: "application/pdf".into(),
        size: 8,
        sha256: "matching-original".into(),
        uploaded_at: 1,
        uploaded_by: Some(owner),
        backend: "local".into(),
        is_private: false,
        probe_json: None,
    }
}

async fn session_hash(pool: &Pool, user_id: i64, token: &str) -> String {
    crate::sessions::create(pool, token, user_id, 3600)
        .await
        .unwrap();
    sakka_auth::sha256_hex(token)
}

#[tokio::test]
async fn authorized_upload_reserves_for_current_writer() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "active-uploader").await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,'public')",
    ))
    .bind("notes")
    .bind("Notes")
    .execute(&pool)
    .await
    .unwrap();
    crate::permissions::set(&pool, user_id, "notes", "author")
        .await
        .unwrap();
    let hash = session_hash(&pool, user_id, "active-upload-session").await;
    let row = media_row(user_id);
    let result = reserve_authorized(
        &pool,
        &row,
        UploadActor::Personal {
            user_id,
            presenting_hash: &hash,
        },
        UploadLimits::default(),
    )
    .await
    .unwrap();
    let AuthorizedReserve::Reserved(claim, previous, admitted) = result else {
        panic!("current writer must reserve upload");
    };
    assert!(!admitted.is_private);
    reject(claim, previous.as_ref(), &row.filename)
        .await
        .unwrap();
    let token_hash = sakka_auth::sha256_hex("active-upload-token");
    crate::api_tokens::create(&pool, user_id, "upload-token", &token_hash, "user", None)
        .await
        .unwrap();
    let AuthorizedReserve::Reserved(claim, previous, _) = reserve_authorized(
        &pool,
        &row,
        UploadActor::Personal {
            user_id,
            presenting_hash: &token_hash,
        },
        UploadLimits::default(),
    )
    .await
    .unwrap() else {
        panic!("active personal token must reserve upload");
    };
    reject(claim, previous.as_ref(), &row.filename)
        .await
        .unwrap();
}

#[tokio::test]
async fn global_token_can_reserve_unscoped_but_not_scoped_upload() {
    let pool = crate::test_support::pool().await;
    let mut row = media_row(0);
    row.uploaded_by = None;
    let AuthorizedReserve::Reserved(claim, previous, _) = reserve_authorized(
        &pool,
        &row,
        UploadActor::GlobalToken,
        UploadLimits::default(),
    )
    .await
    .unwrap() else {
        panic!("global token must retain unscoped media upload access");
    };
    reject(claim, previous.as_ref(), &row.filename)
        .await
        .unwrap();
    row.filename = "vault/private.pdf".into();
    assert!(matches!(
        reserve_authorized(
            &pool,
            &row,
            UploadActor::GlobalToken,
            UploadLimits::default()
        )
        .await
        .unwrap(),
        AuthorizedReserve::ScopeDenied
    ));
}

#[tokio::test]
async fn revoked_session_and_personal_token_cannot_reserve_upload() {
    let pool = crate::test_support::pool().await;
    let user_id = crate::users::create(&pool, "revoked-uploader", "old", crate::users::Role::Admin)
        .await
        .unwrap();
    let session = session_hash(&pool, user_id, "old-upload-session").await;
    let token = sakka_auth::sha256_hex("old-upload-personal-token");
    crate::api_tokens::create(&pool, user_id, "upload-token", &token, "user", None)
        .await
        .unwrap();
    crate::users::update_password_by_id(&pool, user_id, "new")
        .await
        .unwrap();
    let row = media_row(user_id);
    for hash in [&session, &token] {
        assert!(matches!(
            reserve_authorized(
                &pool,
                &row,
                UploadActor::Personal {
                    user_id,
                    presenting_hash: hash,
                },
                UploadLimits::default(),
            )
            .await
            .unwrap(),
            AuthorizedReserve::CredentialRevoked
        ));
    }
    let claims: i64 = sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM media_uploads WHERE filename=$1",
    ))
    .bind(&row.filename)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(claims, 0);
    assert!(
        crate::media::find(&pool, &row.filename)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn removed_writer_role_cannot_reserve_upload() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "removed-uploader").await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,'public')",
    ))
    .bind("notes")
    .bind("Notes")
    .execute(&pool)
    .await
    .unwrap();
    crate::permissions::set(&pool, user_id, "notes", "author")
        .await
        .unwrap();
    let hash = session_hash(&pool, user_id, "removed-upload-session").await;
    crate::permissions::delete(&pool, user_id, "notes")
        .await
        .unwrap();
    assert!(matches!(
        reserve_authorized(
            &pool,
            &media_row(user_id),
            UploadActor::Personal {
                user_id,
                presenting_hash: &hash,
            },
            UploadLimits::default(),
        )
        .await
        .unwrap(),
        AuthorizedReserve::ScopeDenied
    ));
}

#[tokio::test]
async fn scoped_private_upload_uses_current_visibility_and_membership() {
    let pool = crate::test_support::pool().await;
    let user_id = owner(&pool, "private-uploader").await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,'private')",
    ))
    .bind("vault")
    .bind("Vault")
    .execute(&pool)
    .await
    .unwrap();
    crate::permissions::set(&pool, user_id, "vault", "author")
        .await
        .unwrap();
    let hash = session_hash(&pool, user_id, "private-upload-session").await;
    let mut row = media_row(user_id);
    row.filename = "vault/private.pdf".into();
    let actor = UploadActor::Personal {
        user_id,
        presenting_hash: &hash,
    };
    let AuthorizedReserve::Reserved(claim, previous, admitted) =
        reserve_authorized(&pool, &row, actor, UploadLimits::default())
            .await
            .unwrap()
    else {
        panic!("private-space writer must reserve a private upload");
    };
    assert!(admitted.is_private);
    assert!(
        crate::media::find(&pool, &row.filename)
            .await
            .unwrap()
            .unwrap()
            .is_private
    );
    reject(claim, previous.as_ref(), &row.filename)
        .await
        .unwrap();
    crate::permissions::delete(&pool, user_id, "vault")
        .await
        .unwrap();
    assert!(matches!(
        reserve_authorized(&pool, &row, actor, UploadLimits::default())
            .await
            .unwrap(),
        AuthorizedReserve::ScopeHidden
    ));
}

#[cfg(not(feature = "postgres"))]
#[tokio::test]
async fn token_cleanup_uses_an_index_as_retained_filenames_grow() {
    let pool = crate::test_support::pool().await;
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "EXPLAIN QUERY PLAN UPDATE media_uploads SET verified = TRUE WHERE token = ?",
    )
    .bind("operation-token")
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        plan.iter()
            .any(|row| row.3.contains("idx_media_uploads_token")),
        "{plan:?}"
    );
}

#[tokio::test]
async fn two_reservations_cannot_claim_the_same_filename_on_different_backends() {
    let pool = crate::test_support::pool().await;
    let first = owner(&pool, "first").await;
    let second = owner(&pool, "second").await;
    let first_row = media_row(first);
    let mut second_row = media_row(second);
    second_row.backend = "other".into();
    let (first_result, second_result) = tokio::join!(
        reserve(&pool, &first_row, Some(first), false),
        reserve(&pool, &second_row, Some(second), false),
    );
    let mut winners = Vec::new();
    for result in [first_result, second_result] {
        if let Some((claim, previous)) = result.unwrap() {
            winners.push((claim, previous));
        }
    }
    assert_eq!(winners.len(), 1);
    assert!(read_blocked(&pool, &first_row.filename).await.unwrap());
    let (claim, previous) = winners.pop().unwrap();
    reject(claim, previous.as_ref(), &first_row.filename)
        .await
        .unwrap();
    assert!(
        crate::media::find(&pool, &first_row.filename)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!read_blocked(&pool, &first_row.filename).await.unwrap());
}

#[tokio::test]
async fn uncertain_uploads_stay_hidden_and_recover_through_owner_delete_and_retry() {
    let pool = crate::test_support::pool().await;
    let uploader = owner(&pool, "uploader").await;
    let outsider = owner(&pool, "outsider").await;
    let row = media_row(uploader);
    let (old_claim, _) = reserve(&pool, &row, Some(uploader), false)
        .await
        .unwrap()
        .unwrap();
    old_claim.uncertain().await.unwrap();
    assert!(
        read_blocked(&pool, &row.filename).await.unwrap(),
        "provisional public metadata cannot expose uncertain bytes"
    );
    assert!(
        reserve(&pool, &media_row(outsider), Some(outsider), false)
            .await
            .unwrap()
            .is_none()
    );

    let mut deletion = acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        Some(uploader),
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = deletion.transaction().await.unwrap();
    crate::media::delete(&mut **tx, &row.filename)
        .await
        .unwrap();
    deletion.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    deletion.committed();
    assert!(
        read_blocked(&pool, &row.filename).await.unwrap(),
        "late remote bytes remain protected after deletion"
    );

    let public = reserve(&pool, &row, Some(uploader), false).await.unwrap();
    assert!(
        public.is_none(),
        "uncertain prior bytes cannot arrive under a public name"
    );
    let row = MediaRow {
        is_private: true,
        ..row
    };
    let (retry, previous) = reserve(&pool, &row, Some(uploader), false)
        .await
        .unwrap()
        .unwrap();
    assert!(previous.is_none());
    let published = publish(retry, &row, Some(uploader)).await.unwrap();
    assert!(published.is_private);
    assert_eq!(published.uploaded_by, Some(uploader));
    assert!(!read_blocked(&pool, &row.filename).await.unwrap());
    let stored = crate::media::find(&pool, &row.filename)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.is_private, published.is_private);
}

#[tokio::test]
async fn recovery_supersedes_old_publication_without_reopening_filename_authority() {
    let pool = crate::test_support::pool().await;
    let uploader = owner(&pool, "uploader").await;
    let row = media_row(uploader);
    let (old, _) = reserve(&pool, &row, Some(uploader), false)
        .await
        .unwrap()
        .unwrap();
    assert!(
        acquire(
            &pool,
            std::slice::from_ref(&row.filename),
            Some(uploader),
            false,
            true,
            false
        )
        .await
        .unwrap()
        .is_none(),
        "an ordinary delete cannot supersede a locally active upload"
    );
    // Model a durable claim whose owning process is gone; a remote request
    // may still finish, but no local task is actively managing this token.
    active_tokens().lock().unwrap().remove(&old.token);
    let recovery = acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        Some(uploader),
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        publish(old, &row, Some(uploader)).await.is_err(),
        "superseded completion cannot finalize current metadata"
    );
    assert!(read_blocked(&pool, &row.filename).await.unwrap());
    recovery.uncertain().await.unwrap();
    assert!(read_blocked(&pool, &row.filename).await.unwrap());
}

#[tokio::test]
async fn completed_normal_delete_allows_a_new_public_owner() {
    let pool = crate::test_support::pool().await;
    let first = owner(&pool, "first").await;
    let second = owner(&pool, "second").await;
    let original = media_row(first);
    let (claim, _) = reserve(&pool, &original, Some(first), false)
        .await
        .unwrap()
        .unwrap();
    let (_, claim) = publish_held(claim, &original, None).await.unwrap();
    assert!(
        !read_blocked(&pool, &original.filename).await.unwrap(),
        "verified original is readable during its follow-up"
    );
    assert!(
        acquire(
            &pool,
            std::slice::from_ref(&original.filename),
            Some(first),
            false,
            true,
            false
        )
        .await
        .unwrap()
        .is_none()
    );
    claim.finish().await.unwrap();
    let mut delete = acquire(
        &pool,
        std::slice::from_ref(&original.filename),
        Some(first),
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = delete.transaction().await.unwrap();
    crate::media::delete(&mut **tx, &original.filename)
        .await
        .unwrap();
    delete.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    delete.committed();
    let replacement = media_row(second);
    let (claim, _) = reserve(&pool, &replacement, Some(second), false)
        .await
        .unwrap()
        .unwrap();
    let published = publish(claim, &replacement, Some(second)).await.unwrap();
    assert!(
        !published.is_private,
        "known completed deletion must not force future uploads private"
    );
    assert_eq!(published.uploaded_by, Some(second));
}

#[tokio::test]
async fn confirmed_copy_preserves_current_public_row_but_retains_deleted_name() {
    let pool = crate::test_support::pool().await;
    let uploader = owner(&pool, "uploader").await;
    let original = media_row(uploader);
    crate::media::upsert(&pool, &original).await.unwrap();
    let mut copy = acquire(
        &pool,
        std::slice::from_ref(&original.filename),
        Some(uploader),
        false,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = copy.transaction().await.unwrap();
    copy.retain_replica(&mut tx).await.unwrap();
    copy.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    copy.committed();
    assert!(!read_blocked(&pool, &original.filename).await.unwrap());
    assert!(
        !crate::media::find(&pool, &original.filename)
            .await
            .unwrap()
            .unwrap()
            .is_private
    );

    let mut deletion = acquire(
        &pool,
        std::slice::from_ref(&original.filename),
        Some(uploader),
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = deletion.transaction().await.unwrap();
    crate::media::delete(&mut **tx, &original.filename)
        .await
        .unwrap();
    deletion.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    deletion.committed();
    assert!(read_blocked(&pool, &original.filename).await.unwrap());
    for is_private in [false, true] {
        let later = MediaRow {
            is_private,
            ..original.clone()
        };
        let reserved = reserve(&pool, &later, Some(uploader), false).await.unwrap();
        assert_eq!(reserved.is_some(), is_private);
        if let Some((claim, _)) = reserved {
            let published = publish(claim, &later, Some(uploader)).await.unwrap();
            assert!(published.is_private);
        }
    }
}

#[tokio::test]
async fn ordinary_mutation_hides_previously_verified_retained_authority_until_completion() {
    let pool = crate::test_support::pool().await;
    let uploader = owner(&pool, "retained-owner").await;
    let row = media_row(uploader);
    crate::media::upsert(&pool, &row).await.unwrap();
    let mut copy = acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        Some(uploader),
        false,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    let mut tx = copy.transaction().await.unwrap();
    copy.retain_replica(&mut tx).await.unwrap();
    copy.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    copy.committed();
    assert!(!read_blocked(&pool, &row.filename).await.unwrap());
    let mutation = acquire(
        &pool,
        std::slice::from_ref(&row.filename),
        Some(uploader),
        false,
        false,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        read_blocked(&pool, &row.filename).await.unwrap(),
        "the new revision must not authorize old public metadata during a mutation"
    );
    mutation.finish().await.unwrap();
    assert!(!read_blocked(&pool, &row.filename).await.unwrap());
}

#[tokio::test]
async fn rejected_retry_preserves_previous_metadata_and_blocks_visibility_changes() {
    let pool = crate::test_support::pool().await;
    let uploader = owner(&pool, "uploader").await;
    let mut old = media_row(uploader);
    old.is_private = true;
    let (claim, _) = reserve(&pool, &old, Some(uploader), false)
        .await
        .unwrap()
        .unwrap();
    claim.uncertain().await.unwrap();
    assert!(
        acquire(
            &pool,
            &[old.filename.clone()],
            Some(uploader),
            true,
            false,
            false
        )
        .await
        .unwrap()
        .is_none()
    );
    let mut retry = old.clone();
    retry.sha256 = "different-new-body".into();
    retry.is_private = false;
    let (claim, previous) = reserve(&pool, &retry, Some(uploader), false)
        .await
        .unwrap()
        .unwrap();
    reject(claim, previous.as_ref(), &retry.filename)
        .await
        .unwrap();
    let stored = crate::media::find(&pool, &old.filename)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.sha256, old.sha256);
    assert!(stored.is_private);
    assert!(read_blocked(&pool, &old.filename).await.unwrap());
}

/// A deferred transaction that reads before it writes cannot wait for the
/// write lock: when another connection commits after the read, SQLite fails
/// the upgrade at once with SQLITE_BUSY or SQLITE_BUSY_SNAPSHOT, and the
/// pool's busy timeout does not apply. Claims on different filenames must
/// never fail with "database is locked".
#[cfg(not(feature = "postgres"))]
#[tokio::test]
async fn concurrent_claims_on_different_filenames_do_not_fail_with_database_locked() {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::init(dir.path()).await.unwrap();
    let uploader = owner(&pool, "uploader").await;
    let tasks: Vec<_> = (0..8)
        .map(|worker| {
            let pool = pool.clone();
            tokio::spawn(async move {
                for round in 0..40 {
                    let name = format!("worker-{worker}-{round}.pdf");
                    let claim = acquire(
                        &pool,
                        std::slice::from_ref(&name),
                        Some(uploader),
                        false,
                        false,
                        true,
                    )
                    .await?
                    .expect("an unclaimed filename is always granted");
                    claim.finish().await?;
                }
                anyhow::Ok(())
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap().unwrap();
    }
}

/// SQLite's busy handler polls for the write lock with growing sleeps and
/// serves no waiter first, so with many local writers one waiter can miss
/// every free moment until its busy timeout runs out. A short timeout makes
/// that reproducible in a fraction of a second; claims must still succeed.
#[cfg(not(feature = "postgres"))]
#[tokio::test]
async fn claims_wait_their_turn_when_many_writers_contend_for_the_lock() {
    const WORKERS: u32 = 16;
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::init(dir.path()).await.unwrap();
    let uploader = owner(&pool, "uploader").await;
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.path().join("sakka.sqlite"))
        .busy_timeout(std::time::Duration::from_millis(100))
        .pragma("foreign_keys", "ON");
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(WORKERS)
        .connect_with(options)
        .await
        .unwrap();
    let tasks: Vec<_> = (0..WORKERS)
        .map(|worker| {
            let pool = pool.clone();
            tokio::spawn(async move {
                for round in 0..40 {
                    let name = format!("worker-{worker}-{round}.pdf");
                    let claim = acquire(
                        &pool,
                        std::slice::from_ref(&name),
                        Some(uploader),
                        false,
                        false,
                        true,
                    )
                    .await
                    .context("acquiring")?
                    .expect("an unclaimed filename is always granted");
                    claim.finish().await.context("finishing")?;
                }
                anyhow::Ok(())
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn migration_metadata_needs_a_current_administrator() {
    let pool = crate::test_support::pool().await;
    let user = owner(&pool, "migrating-user").await;
    let user_hash = session_hash(&pool, user, "migrating-user-session").await;
    let admin = crate::users::create(&pool, "migrating-admin", "*", crate::users::Role::Admin)
        .await
        .unwrap();
    let admin_hash = session_hash(&pool, admin, "migrating-admin-session").await;
    let names = ["original.pdf".to_owned()];
    let check = |user_id: i64, presenting_hash: String| {
        let pool = pool.clone();
        let names = names.clone();
        async move {
            let mut tx = crate::begin_write(&pool).await.unwrap();
            authorize_mutation(
                &mut tx,
                crate::grant_authority::GrantActor::Personal {
                    user_id,
                    presenting_hash: &presenting_hash,
                },
                MutationPurpose::Migrate,
                &names,
            )
            .await
            .unwrap()
        }
    };
    assert_eq!(check(user, user_hash).await, MutationAuthority::ScopeDenied);
    assert_eq!(
        check(admin, admin_hash.clone()).await,
        MutationAuthority::Allowed
    );
    // Demoted with the session kept, as a role read mid-request sees it.
    sqlx::query(crate::sq("UPDATE users SET role='user' WHERE id=$1"))
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        check(admin, admin_hash).await,
        MutationAuthority::ScopeDenied
    );
    assert_eq!(
        check(admin, "revoked".into()).await,
        MutationAuthority::CredentialRevoked
    );
}

#[tokio::test]
async fn upload_whose_requester_is_deleted_before_publication_still_publishes() {
    let pool = crate::test_support::pool().await;
    let requester = owner(&pool, "deleted-requester").await;
    let original = media_row(requester);
    let (claim, _) = reserve(&pool, &original, Some(requester), false)
        .await
        .unwrap()
        .unwrap();
    crate::users::delete(&pool, requester).await.unwrap();

    let (published, claim) = publish_held(claim, &original, Some(requester))
        .await
        .unwrap();
    claim.finish().await.unwrap();

    assert_eq!(published.uploaded_by, None);
    let rows = crate::audit::list_for_resource(&pool, "media", &original.filename)
        .await
        .unwrap();
    let actors: Vec<_> = rows
        .iter()
        .map(|row| (row.action.as_str(), row.user_id))
        .collect();
    assert_eq!(actors, [(crate::audit::actions::MEDIA_UPLOAD, None)]);
}

#[tokio::test]
async fn claim_transaction_names_no_account_once_its_account_is_deleted() {
    let pool = crate::test_support::pool().await;
    let deleted = owner(&pool, "deleted-deleter").await;
    let original = media_row(deleted);
    let (claim, _) = reserve(&pool, &original, Some(deleted), false)
        .await
        .unwrap()
        .unwrap();
    publish(claim, &original, Some(deleted)).await.unwrap();
    let mut claim = acquire(
        &pool,
        std::slice::from_ref(&original.filename),
        Some(deleted),
        false,
        true,
        false,
    )
    .await
    .unwrap()
    .unwrap();
    crate::users::delete(&pool, deleted).await.unwrap();

    let (mut tx, actor) = claim.transaction_naming(Some(deleted)).await.unwrap();
    assert_eq!(actor, None);
    crate::media::delete(&mut **tx, &original.filename)
        .await
        .unwrap();
    crate::audit::log_in(
        &mut tx,
        actor,
        crate::audit::actions::MEDIA_DELETE,
        Some("media"),
        Some(&original.filename),
        None,
        None,
    )
    .await
    .unwrap();
    claim.release(&mut tx, true).await.unwrap();
    tx.commit().await.unwrap();
    claim.committed();
    assert!(
        crate::media::find(&pool, &original.filename)
            .await
            .unwrap()
            .is_none()
    );
}

/// Publishing an upload locks its owner's and its requester's account rows;
/// the expired-session sweep locks every account it sweeps in id order. With
/// the requester's id below the owner's and both swept, the two must not
/// deadlock, in either start order.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn upload_publication_and_the_session_sweep_lock_accounts_in_one_order() {
    use std::sync::Arc;
    const ROUNDS: usize = 200;
    let pool = crate::test_support::pool().await;
    let mut failures = Vec::new();
    for (order, publish_first) in [("publish", true), ("sweep", false)] {
        for round in 0..ROUNDS {
            let requester = owner(&pool, &format!("requester-{order}-{round}")).await;
            let claimed = owner(&pool, &format!("owner-{order}-{round}")).await;
            assert!(requester < claimed);
            for (user, token) in [(requester, "r"), (claimed, "o")] {
                crate::sessions::create(&pool, &format!("{order}-{round}-{token}"), user, -10)
                    .await
                    .unwrap();
            }
            let row = MediaRow {
                filename: format!("sweep-{order}-{round}.pdf"),
                ..media_row(claimed)
            };
            let (claim, _) = reserve(&pool, &row, Some(claimed), false)
                .await
                .unwrap()
                .unwrap();
            let barrier = Arc::new(tokio::sync::Barrier::new(2));
            let publish = {
                let barrier = barrier.clone();
                tokio::spawn(async move {
                    barrier.wait().await;
                    if !publish_first {
                        tokio::task::yield_now().await;
                    }
                    let result = tokio::time::timeout(crate::test_support::HANG_LIMIT, async {
                        let (row, claim) = publish_held(claim, &row, Some(requester)).await?;
                        claim.finish().await?;
                        anyhow::Ok(row)
                    })
                    .await;
                    result.map(|result| result.map(|_| ()).map_err(|error| format!("{error:#}")))
                })
            };
            let sweep = {
                let pool = pool.clone();
                tokio::spawn(async move {
                    barrier.wait().await;
                    if publish_first {
                        tokio::task::yield_now().await;
                    }
                    tokio::time::timeout(
                        crate::test_support::HANG_LIMIT,
                        crate::sessions::delete_expired(&pool),
                    )
                    .await
                    .map(|result| result.map_err(|error| format!("{error:#}")))
                })
            };
            match (publish.await.unwrap(), sweep.await.unwrap()) {
                (Ok(Ok(())), Ok(Ok(()))) => {}
                other => failures.push(format!("{order} first, round {round}: {other:?}")),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} pairs failed:\n{}",
        failures.len(),
        2 * ROUNDS,
        failures.join("\n")
    );
}

#[tokio::test]
async fn a_file_is_found_by_its_bytes_once_stored_and_while_its_follow_up_work_runs() {
    let pool = crate::test_support::pool().await;
    let owner = owner(&pool, "same-file-uploader").await;
    let row = media_row(owner);
    let find = || async {
        find_by_checksum(&pool, &row.sha256, "", false, "local")
            .await
            .unwrap()
            .map(|row| row.filename)
    };
    let (claim, _) = reserve(&pool, &row, Some(owner), false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(find().await, None, "the bytes are not stored yet");
    let (_, claim) = publish_held(claim, &row, None).await.unwrap();
    assert_eq!(find().await, Some(row.filename.clone()));
    claim.uncertain().await.unwrap();
    assert_eq!(find().await, None, "a later write may have replaced it");
}
