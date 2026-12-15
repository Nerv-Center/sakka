//! Direct credential deletion shares the authority transaction's user-row lock.

use super::*;
use std::time::Duration;

#[tokio::test]
async fn session_revocation_waits_for_the_admitted_user_transaction() {
    for kind in ["token", "user", "expired"] {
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
