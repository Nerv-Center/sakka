//! Hourly credential removal must follow independent filesystem recovery.

#[tokio::test]
async fn credential_cleanup_waits_for_project_recovery_ownership() {
    let project = tempfile::tempdir().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user = sakka_db::users::create(&pool, "expired", "hash", sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::sessions::create(&pool, "expired-token", user, -3600)
        .await
        .unwrap();
    let gate = crate::mutation_store::recovery::acquire(project.path(), &pool)
        .await
        .unwrap();
    let mut cleaning = tokio::spawn({
        let (path, pool) = (project.path().to_owned(), pool.clone());
        async move { super::cleanup_authority(&path, &pool).await }
    });
    let early = tokio::time::timeout(std::time::Duration::from_millis(150), &mut cleaning).await;
    let overtook = early.is_ok();
    let retained: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    drop(gate);
    match early {
        Ok(result) => result.unwrap().unwrap(),
        Err(_) => cleaning.await.unwrap().unwrap(),
    }
    assert!(
        !overtook,
        "credential cleanup bypassed project recovery ownership"
    );
    assert_eq!(retained, 1);
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0);
}
