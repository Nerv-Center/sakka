//! Selected-page scripts must not leak into the site-wide bundle.
use crate::builder::enrichment::resolve_custom_snippets;

#[tokio::test]
async fn placement_preserves_legacy_snippets_and_excludes_page_attachments() {
    let pool = sakka_db::init_in_memory().await.unwrap();
    sakka_db::settings::set(&pool, sakka_db::settings::SITE_CUSTOM_SNIPPETS, &serde_json::json!([
        {"id":"old","name":"Old","type":"js","enabled":true,"code":"legacy();","sort_order":0},
        {"id":"site","name":"Site","type":"js","enabled":true,"code":"site();","sort_order":1,"placement":"site"},
        {"id":"page","name":"Page","type":"js","enabled":true,"code":"pageOnly();","sort_order":2,"placement":"pages"}
    ]).to_string()).await.unwrap();
    let (_, js) = resolve_custom_snippets(&pool, true).await.unwrap();
    assert!(js.contains("legacy();"));
    assert!(js.contains("site();"));
    assert!(!js.contains("pageOnly"));
    assert!(
        resolve_custom_snippets(&pool, false)
            .await
            .unwrap()
            .1
            .is_empty()
    );
}
