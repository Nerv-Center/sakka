//! Tests for instance settings storage and migration behavior.

use super::*;
use crate::test_support::pool as test_database;

#[tokio::test]
async fn site_default_visibility_round_trips() {
    let pool = test_database().await;
    // The key is seeded as empty by the migration; GET should return no value
    // (empty string → None via non_empty).
    let before = get_site_overrides(&pool).await.unwrap();
    assert!(
        before.default_visibility.is_none(),
        "default_visibility starts as None (empty seeded value)",
    );

    // Persist a non-empty value and confirm GET returns it.
    set(&pool, SITE_DEFAULT_VISIBILITY, "unlisted")
        .await
        .unwrap();
    let after = get(&pool, SITE_DEFAULT_VISIBILITY).await.unwrap();
    assert_eq!(after.as_deref(), Some("unlisted"));

    let overrides = get_site_overrides(&pool).await.unwrap();
    assert_eq!(
        overrides.default_visibility.as_deref(),
        Some("unlisted"),
        "get_site_overrides must surface the persisted default_visibility",
    );

    // Clearing back to empty → None again.
    set(&pool, SITE_DEFAULT_VISIBILITY, "").await.unwrap();
    let cleared = get_site_overrides(&pool).await.unwrap();
    assert!(
        cleared.default_visibility.is_none(),
        "clearing to empty string yields None from get_site_overrides",
    );
}

#[tokio::test]
async fn test_get_unknown_key_returns_none() {
    let pool = test_database().await;
    assert!(get(&pool, "nonexistent_key").await.unwrap().is_none());
}

#[tokio::test]
async fn test_set_and_get_round_trip() {
    let pool = test_database().await;
    set(&pool, "custom_key", "hello world").await.unwrap();
    let val = get(&pool, "custom_key").await.unwrap().expect("must exist");
    assert_eq!(val, "hello world");
}

#[tokio::test]
async fn test_set_overwrites_existing_value() {
    let pool = test_database().await;
    set(&pool, REGISTRATION_OPEN, "false").await.unwrap();
    set(&pool, REGISTRATION_OPEN, "true").await.unwrap();
    let val = get(&pool, REGISTRATION_OPEN).await.unwrap().unwrap();
    assert_eq!(val, "true");
}

#[tokio::test]
async fn test_get_all_contains_seeded_defaults() {
    let pool = test_database().await;
    let all = get_all(&pool).await.unwrap();
    assert_eq!(
        all.get(REGISTRATION_OPEN).map(|s| s.as_str()),
        Some("false")
    );
    assert_eq!(all.get(INVITE_TTL_HOURS).map(|s| s.as_str()), Some("72"));
}

/// Self-registered accounts are always regular users, so the
/// `default_role` setting was removed. A migration deletes the row the
/// settings seed created, so no database keeps a value nothing reads.
#[tokio::test]
async fn migrations_leave_no_default_role_row() {
    let pool = test_database().await;
    assert_eq!(get(&pool, "default_role").await.unwrap(), None);
}

#[tokio::test]
async fn test_registration_open_parses_false() {
    let pool = test_database().await;
    assert!(!registration_open(&pool).await.unwrap());
}

#[tokio::test]
async fn test_registration_open_parses_true() {
    let pool = test_database().await;
    set(&pool, REGISTRATION_OPEN, "true").await.unwrap();
    assert!(registration_open(&pool).await.unwrap());
}

#[tokio::test]
async fn test_invite_ttl_hours_parses_u64() {
    let pool = test_database().await;
    assert_eq!(invite_ttl_hours(&pool).await.unwrap(), 72);
}

#[tokio::test]
async fn test_invite_ttl_hours_custom_value() {
    let pool = test_database().await;
    set(&pool, INVITE_TTL_HOURS, "168").await.unwrap();
    assert_eq!(invite_ttl_hours(&pool).await.unwrap(), 168);
}

#[tokio::test]
async fn test_sql_injection_in_key() {
    let pool = test_database().await;
    let injection = "'; DROP TABLE settings; --";
    set(&pool, injection, "value").await.unwrap();
    // Table must survive.
    let val = get(&pool, injection)
        .await
        .unwrap()
        .expect("must find injected key");
    assert_eq!(val, "value");
    // Other keys must be unaffected.
    assert!(get(&pool, REGISTRATION_OPEN).await.unwrap().is_some());
}

#[tokio::test]
async fn test_sql_injection_in_value() {
    let pool = test_database().await;
    let injection = "'; DROP TABLE settings; --";
    set(&pool, "test_key", injection).await.unwrap();
    let val = get(&pool, "test_key").await.unwrap().expect("must exist");
    assert_eq!(val, injection);
}

#[tokio::test]
async fn test_seed_site_settings_seeds_on_first_run() {
    let pool = test_database().await;
    seed_site_settings(&pool, "My Blog", Some("A blog"), None, None, None, Some(10))
        .await
        .unwrap();
    let overrides = get_site_overrides(&pool).await.unwrap();
    assert_eq!(overrides.title.as_deref(), Some("My Blog"));
    assert_eq!(overrides.description.as_deref(), Some("A blog"));
    assert_eq!(overrides.posts_per_page, Some(10));
}

#[tokio::test]
async fn test_seed_site_settings_does_not_overwrite_user_changes() {
    let pool = test_database().await;
    // Simulate user setting the title via PUT /settings
    set(&pool, SITE_TITLE, "User Title").await.unwrap();
    // Seed should NOT overwrite because updated_at is now > 0
    seed_site_settings(&pool, "TOML Title", None, None, None, None, None)
        .await
        .unwrap();
    let overrides = get_site_overrides(&pool).await.unwrap();
    assert_eq!(overrides.title.as_deref(), Some("User Title"));
}

#[tokio::test]
async fn layout_overrides_absent_by_default() {
    // Fresh instance: no layout.* rows (the 0061 migration removed any
    // factory seeds) → everything inherits.
    let pool = test_database().await;
    assert_eq!(layout_overrides(&pool).await, LayoutOverrides::default());
}

#[tokio::test]
async fn layout_overrides_present_after_set_absent_after_delete() {
    let pool = test_database().await;
    set(&pool, LAYOUT_STICKY_NAV, "true").await.unwrap();
    set(&pool, LAYOUT_MAX_WIDTH, "60").await.unwrap();
    let ov = layout_overrides(&pool).await;
    assert_eq!(ov.sticky_nav, Some(true));
    assert_eq!(ov.max_width, Some(60));
    assert_eq!(ov.toc, None, "untouched keys stay inherited");

    delete(&pool, LAYOUT_STICKY_NAV).await.unwrap();
    assert_eq!(layout_overrides(&pool).await.sticky_nav, None);
}

#[tokio::test]
async fn test_get_site_overrides_returns_none_for_empty_values() {
    let pool = test_database().await;
    // All site.* keys start as empty strings in migration
    let overrides = get_site_overrides(&pool).await.unwrap();
    assert!(overrides.title.is_none());
    assert!(overrides.default_theme.is_none());
}

#[tokio::test]
async fn test_get_all_export_round_trip() {
    let pool = test_database().await;
    // Customize some settings
    set(&pool, SITE_TITLE, "My Wiki").await.unwrap();
    set(&pool, LAYOUT_MAX_WIDTH, "60").await.unwrap();
    set(&pool, SP_BLUR_AMOUNT, "12").await.unwrap();

    // Export all
    let exported = get_all(&pool).await.unwrap();
    assert_eq!(exported.get(SITE_TITLE).unwrap(), "My Wiki");
    assert_eq!(exported.get(LAYOUT_MAX_WIDTH).unwrap(), "60");
    assert_eq!(exported.get(SP_BLUR_AMOUNT).unwrap(), "12");

    // Simulate import into a fresh DB
    let pool2 = test_database().await;
    for (key, value) in &exported {
        set(&pool2, key, value).await.unwrap();
    }

    let reimported = get_all(&pool2).await.unwrap();
    assert_eq!(reimported.get(SITE_TITLE).unwrap(), "My Wiki");
    assert_eq!(reimported.get(LAYOUT_MAX_WIDTH).unwrap(), "60");
    assert_eq!(reimported.get(SP_BLUR_AMOUNT).unwrap(), "12");
}

#[tokio::test]
async fn test_import_overwrites_existing() {
    let pool = test_database().await;
    set(&pool, SITE_TITLE, "Original").await.unwrap();

    // Import overwrites
    set(&pool, SITE_TITLE, "Imported").await.unwrap();
    let val = get(&pool, SITE_TITLE).await.unwrap().unwrap();
    assert_eq!(val, "Imported");
}

#[tokio::test]
async fn test_import_adds_new_keys() {
    let pool = test_database().await;
    // Import a key that doesn't exist in defaults
    set(&pool, "custom.imported.key", "hello").await.unwrap();
    let val = get(&pool, "custom.imported.key").await.unwrap().unwrap();
    assert_eq!(val, "hello");
}

#[tokio::test]
async fn test_set_batch_inserts_and_upserts() {
    let pool = test_database().await;
    set(&pool, SITE_TITLE, "Original").await.unwrap();

    let entries = vec![
        (SITE_TITLE, "Batch Title"),
        (SITE_DESCRIPTION, "Batch Desc"),
        ("custom.batch", "value"),
    ];
    let count = set_batch(&pool, &entries).await.unwrap();
    assert_eq!(count, 3);

    assert_eq!(
        get(&pool, SITE_TITLE).await.unwrap().unwrap(),
        "Batch Title"
    );
    assert_eq!(
        get(&pool, SITE_DESCRIPTION).await.unwrap().unwrap(),
        "Batch Desc"
    );
    assert_eq!(get(&pool, "custom.batch").await.unwrap().unwrap(), "value");
}

#[tokio::test]
async fn test_custom_snippets_default_empty() {
    let pool = test_database().await;
    assert_eq!(custom_snippets(&pool).await, "[]");
}

#[tokio::test]
async fn test_custom_snippets_round_trip() {
    let pool = test_database().await;
    let snippets =
        r#"[{"id":"1","name":"Test","type":"css","code":"body{}","enabled":true,"sort_order":0}]"#;
    set(&pool, SITE_CUSTOM_SNIPPETS, snippets).await.unwrap();
    assert_eq!(custom_snippets(&pool).await, snippets);
}

#[tokio::test]
async fn test_custom_snippets_migration_from_css() {
    let pool = test_database().await;
    set(&pool, SITE_CUSTOM_CSS, "body { color: red; }")
        .await
        .unwrap();
    let result = custom_snippets_migrated(&pool).await;
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&result).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0]["name"], "Legacy CSS");
    assert_eq!(parsed[0]["type"], "css");
    assert_eq!(parsed[0]["code"], "body { color: red; }");
    assert_eq!(parsed[0]["enabled"], true);
    // Legacy key should be cleared
    assert_eq!(custom_css(&pool).await, "");
}

#[tokio::test]
async fn test_custom_snippets_migration_from_both() {
    let pool = test_database().await;
    set(&pool, SITE_CUSTOM_CSS, ".foo{}").await.unwrap();
    set(&pool, SITE_CUSTOM_JS, "alert(1)").await.unwrap();
    let result = custom_snippets_migrated(&pool).await;
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&result).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0]["type"], "css");
    assert_eq!(parsed[1]["type"], "js");
    // Both legacy keys cleared
    assert_eq!(custom_css(&pool).await, "");
    assert_eq!(custom_js(&pool).await, "");
}

#[tokio::test]
async fn test_custom_snippets_migration_idempotent() {
    let pool = test_database().await;
    set(&pool, SITE_CUSTOM_CSS, ".test{}").await.unwrap();
    let first = custom_snippets_migrated(&pool).await;
    let second = custom_snippets_migrated(&pool).await;
    assert_eq!(first, second);
}

#[tokio::test]
async fn test_custom_snippets_no_migration_when_exists() {
    let pool = test_database().await;
    let existing =
        r#"[{"id":"x","name":"Existing","type":"css","code":"ok","enabled":true,"sort_order":0}]"#;
    set(&pool, SITE_CUSTOM_SNIPPETS, existing).await.unwrap();
    set(&pool, SITE_CUSTOM_CSS, "should-not-migrate")
        .await
        .unwrap();
    let result = custom_snippets_migrated(&pool).await;
    assert_eq!(result, existing);
    // Legacy CSS should NOT be cleared since snippets already existed
    assert_eq!(custom_css(&pool).await, "should-not-migrate");
}

#[tokio::test]
async fn test_custom_css_default_empty() {
    let pool = test_database().await;
    assert_eq!(custom_css(&pool).await, "");
}

#[tokio::test]
async fn test_custom_css_round_trip() {
    let pool = test_database().await;
    let css = ":root { --accent: red; }\n.site-nav { background: blue; }";
    set(&pool, SITE_CUSTOM_CSS, css).await.unwrap();
    assert_eq!(custom_css(&pool).await, css);
}

#[tokio::test]
async fn test_set_batch_empty_is_noop() {
    let pool = test_database().await;
    let count = set_batch(&pool, &[]).await.unwrap();
    assert_eq!(count, 0);
}
