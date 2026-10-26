use super::*;

#[tokio::test]
async fn migration_does_not_elevate_existing_admins() {
    let pool = crate::test_support::pool_at_version(96).await;
    let admin = crate::users::create(
        &pool,
        "existing-admin",
        "test-hash",
        crate::users::Role::Admin,
    )
    .await
    .unwrap();
    crate::test_support::finish_migrations(&pool).await;
    assert!(!has(&pool, admin).await.unwrap());
    assert!(list(&pool).await.unwrap().is_empty());
}
