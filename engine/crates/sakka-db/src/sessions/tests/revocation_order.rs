//! Direct credential deletion shares the authority transaction's user-row lock.

use super::*;
use std::time::Duration;

#[tokio::test]
async fn session_revocation_waits_for_the_admitted_user_transaction() {
    // PostgreSQL's clean-up does not wait; see
    // `the_clean_up_leaves_out_an_account_in_use`.
    let kinds: &[&str] = if cfg!(feature = "postgres") {
        &["token", "user"]
    } else {
        &["token", "user", "expired"]
    };
    for &kind in kinds {
        let tmp = tempfile::tempdir().unwrap();
        let pool = crate::test_support::concurrent_pool(tmp.path()).await;
        let user = make_user(&pool).await;
        create(
            &pool,
            "held-session",
            user,
            if kind == "expired" { -1 } else { 3600 },
        )
        .await
        .unwrap();
        let mut authority = pool.begin().await.unwrap();
        let _ =
            crate::users::lock_active_credential(&mut authority, user, &sha256_hex("held-session"))
                .await
                .unwrap();
        let (started, waiting) = tokio::sync::oneshot::channel();
        let mut revoker = tokio::spawn({
            let pool = pool.clone();
            async move {
                started.send(()).unwrap();
                match kind {
                    "token" => delete(&pool, "held-session").await,
                    "user" => delete_for_user(&pool, user).await,
                    _ => delete_expired(&pool).await,
                }
            }
        });
        waiting.await.unwrap();
        let early = tokio::time::timeout(Duration::from_millis(200), &mut revoker).await;
        let overtook_authority = early.is_ok();
        authority.rollback().await.unwrap();
        match early {
            Ok(result) => result.unwrap().unwrap(),
            Err(_) => tokio::time::timeout(crate::test_support::HANG_LIMIT, revoker)
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
        }
        assert!(
            !overtook_authority,
            "{kind} session revocation ignored the admitted user's row lock"
        );
        assert!(
            find_for_user(&pool, "held-session")
                .await
                .unwrap()
                .is_none()
        );
        crate::test_support::cleanup(pool).await;
    }
}

/// While a transaction holds one account, the clean-up removes the expired
/// sessions of the others and ends. The next run removes the rest.
#[cfg(feature = "postgres")]
#[tokio::test]
async fn the_clean_up_leaves_out_an_account_in_use() {
    let pool = test_database().await;
    let free = make_user(&pool).await;
    let held = crate::users::create(&pool, "held", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    for user in [free, held] {
        create(&pool, &format!("session-{user}"), user, -1)
            .await
            .unwrap();
    }
    let owners = async || -> Vec<i64> {
        sqlx::query_scalar("SELECT user_id FROM sessions")
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    let mut authority = crate::begin_write(&pool).await.unwrap();
    assert!(
        crate::grant_authority::lock_user(&mut authority, held)
            .await
            .unwrap()
    );
    tokio::time::timeout(crate::test_support::HANG_LIMIT, delete_expired(&pool))
        .await
        .expect("the clean-up waits for the account in use")
        .unwrap();
    assert_eq!(owners().await, [held]);
    authority.commit().await.unwrap();
    delete_expired(&pool).await.unwrap();
    assert!(owners().await.is_empty());
    crate::test_support::cleanup(pool).await;
}
