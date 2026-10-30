//! Operator permission is explicit, local-assignment state, not an admin role alias.

#![cfg(feature = "test-support")]

use sakka_db::operators;
use sakka_db::users::{self, Role};

#[tokio::test]
async fn admin_requires_explicit_operator_assignment() {
    let pool = sakka_db::test_support::pool().await;
    let admin = users::create(&pool, "admin", "test-hash", Role::Admin)
        .await
        .unwrap();
    assert!(!operators::has(&pool, admin).await.unwrap());
    operators::grant(&pool, admin).await.unwrap();
    assert!(operators::has(&pool, admin).await.unwrap());
    operators::grant(&pool, admin).await.unwrap();
    assert_eq!(operators::list(&pool).await.unwrap().len(), 1);
    assert!(operators::revoke(&pool, admin).await.unwrap());
    assert!(!operators::has(&pool, admin).await.unwrap());
    assert!(!operators::revoke(&pool, admin).await.unwrap());
}

#[tokio::test]
async fn ordinary_or_missing_accounts_cannot_be_operators() {
    let pool = sakka_db::test_support::pool().await;
    let user = users::create(&pool, "member", "test-hash", Role::User)
        .await
        .unwrap();
    assert!(operators::grant(&pool, user).await.is_err());
    assert!(operators::grant(&pool, i64::MAX).await.is_err());
    assert!(!operators::has(&pool, user).await.unwrap());
    assert!(operators::list(&pool).await.unwrap().is_empty());
}

#[tokio::test]
async fn operator_checks_current_role_and_does_not_transfer_on_account_deletion() {
    let pool = sakka_db::test_support::pool().await;
    let admin = users::create(&pool, "owner", "test-hash", Role::Admin)
        .await
        .unwrap();
    users::create(&pool, "spare-admin", "test-hash", Role::Admin)
        .await
        .unwrap();
    operators::grant(&pool, admin).await.unwrap();
    users::update_role(&pool, admin, Role::User).await.unwrap();
    assert!(!operators::has(&pool, admin).await.unwrap());
    assert!(operators::assigned(&pool, admin).await.unwrap());
    users::delete(&pool, admin).await.unwrap();
    let replacement = users::create(&pool, "owner", "test-hash", Role::Admin)
        .await
        .unwrap();
    assert!(!operators::has(&pool, replacement).await.unwrap());
    assert!(!operators::assigned(&pool, replacement).await.unwrap());
    assert!(operators::list(&pool).await.unwrap().is_empty());
}
