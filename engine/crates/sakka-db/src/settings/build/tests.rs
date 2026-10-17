//! Build settings distinguish missing rows from failed reads and preserve failed migrations.

use super::*;
use crate::settings;

#[tokio::test]
async fn failed_reads_never_become_build_defaults() {
    let pool = crate::test_support::pool().await;
    pool.close().await;
    let errors = [
        layout_overrides(&pool).await.is_err(),
        home_sections(&pool).await.is_err(),
        crawler_policy(&pool).await.is_err(),
        crawler_custom_flags(&pool).await.is_err(),
        canary_secret(&pool).await.is_err(),
        custom_snippets_migrated(&pool).await.is_err(),
    ];
    assert!(
        errors.iter().all(|failed| *failed),
        "required helpers suppressed read failures: {errors:?}"
    );
}

async fn reject_writes(pool: &Pool) {
    crate::test_support::reject_write(pool, "settings", "INSERT").await;
}

#[tokio::test]
async fn canary_write_failure_is_an_error() {
    let pool = crate::test_support::pool().await;
    settings::delete(&pool, settings::CANARY_SECRET)
        .await
        .unwrap();
    reject_writes(&pool).await;
    assert!(canary_secret(&pool).await.is_err());
    assert!(
        settings::get(&pool, settings::CANARY_SECRET)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn failed_snippet_migration_preserves_legacy_input() {
    let pool = crate::test_support::pool().await;
    settings::set(&pool, settings::SITE_CUSTOM_CSS, ".legacy { color:red; }")
        .await
        .unwrap();
    reject_writes(&pool).await;
    assert!(custom_snippets_migrated(&pool).await.is_err());
    assert_eq!(
        settings::get(&pool, settings::SITE_CUSTOM_CSS)
            .await
            .unwrap()
            .as_deref(),
        Some(".legacy { color:red; }")
    );
}

#[tokio::test]
async fn absent_settings_and_successful_migration_keep_existing_defaults() {
    let pool = crate::test_support::pool().await;
    assert_eq!(
        layout_overrides(&pool).await.unwrap(),
        settings::LayoutOverrides::default()
    );
    assert_eq!(
        home_sections(&pool).await.unwrap(),
        settings::home_sections(&pool).await
    );
    assert_eq!(
        crawler_policy(&pool).await.unwrap(),
        settings::crawler_policy(&pool).await
    );
    settings::set(&pool, settings::SITE_CUSTOM_CSS, ".legacy {}")
        .await
        .unwrap();
    let migrated = custom_snippets_migrated(&pool).await.unwrap();
    assert!(migrated.contains(".legacy {}"));
    assert_eq!(
        settings::get(&pool, settings::SITE_CUSTOM_CSS)
            .await
            .unwrap()
            .as_deref(),
        Some("")
    );
    assert_eq!(custom_snippets_migrated(&pool).await.unwrap(), migrated);
    let secret = canary_secret(&pool).await.unwrap();
    assert_eq!(secret.len(), 48);
    assert_eq!(canary_secret(&pool).await.unwrap(), secret);
}
