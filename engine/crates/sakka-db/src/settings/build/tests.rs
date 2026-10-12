//! Build settings distinguish missing rows from failed reads and preserve failed migrations.

use super::*;
use crate::settings;

#[tokio::test]
async fn failed_reads_never_become_build_defaults() {
    let pool = crate::init_in_memory().await.unwrap();
    pool.close().await;
    let errors = [
        layout_overrides(&pool).await.is_err(),
        home_sections(&pool).await.is_err(),
        crawler_policy(&pool).await.is_err(),
        crawler_custom_flags(&pool).await.is_err(),
        canary_secret(&pool).await.is_err(),
        custom_snippets_migrated(&pool).await.is_err(),
    ];
    assert!(errors.iter().all(|failed| *failed), "required helpers suppressed read failures: {errors:?}");
}

async fn reject_writes(pool: &Pool) {
    sqlx::query("CREATE TRIGGER reject_settings_write BEFORE INSERT ON settings BEGIN SELECT RAISE(FAIL, 'write rejected'); END")
        .execute(pool).await.unwrap();
}

#[tokio::test]
async fn canary_write_failure_is_an_error() {
    let pool = crate::init_in_memory().await.unwrap();
    settings::delete(&pool, settings::CANARY_SECRET).await.unwrap();
    reject_writes(&pool).await;
    assert!(canary_secret(&pool).await.is_err());
    assert!(settings::get(&pool, settings::CANARY_SECRET).await.unwrap().is_none());
}

#[tokio::test]
async fn failed_snippet_migration_preserves_legacy_input() {
    let pool = crate::init_in_memory().await.unwrap();
    settings::set(&pool, settings::SITE_CUSTOM_CSS, ".legacy { color:red; }").await.unwrap();
    reject_writes(&pool).await;
    assert!(custom_snippets_migrated(&pool).await.is_err());
    assert_eq!(settings::get(&pool, settings::SITE_CUSTOM_CSS).await.unwrap().as_deref(), Some(".legacy { color:red; }"));
}

#[tokio::test]
async fn absent_settings_and_successful_migration_keep_existing_defaults() {
    let pool = crate::init_in_memory().await.unwrap();
    assert_eq!(layout_overrides(&pool).await.unwrap(), settings::LayoutOverrides::default());
    assert_eq!(home_sections(&pool).await.unwrap(), settings::home_sections(&pool).await);
    assert_eq!(crawler_policy(&pool).await.unwrap(), settings::crawler_policy(&pool).await);
    settings::set(&pool, settings::SITE_CUSTOM_CSS, ".legacy {}" ).await.unwrap();
    let migrated = custom_snippets_migrated(&pool).await.unwrap();
    assert!(migrated.contains(".legacy {}"));
    assert_eq!(settings::get(&pool, settings::SITE_CUSTOM_CSS).await.unwrap().as_deref(), Some(""));
    assert_eq!(custom_snippets_migrated(&pool).await.unwrap(), migrated);
    let secret = canary_secret(&pool).await.unwrap();
    assert_eq!(secret.len(), 48);
    assert_eq!(canary_secret(&pool).await.unwrap(), secret);
}
