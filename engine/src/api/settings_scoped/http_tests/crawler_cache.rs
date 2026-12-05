//! A saved crawler setting applies to the next request. Every write path
//! reloads the crawler cache the request middleware reads, and an import
//! also refreshes the observation settings; the 60-second refreshes are
//! only a fallback.

use super::*;
use mamori::crawlers::{CrawlerFlags, CrawlerPolicy};

fn as_json(flags: CrawlerFlags) -> serde_json::Value {
    serde_json::to_value(flags).unwrap()
}

#[tokio::test]
async fn saving_lockdown_reaches_the_crawler_cache_at_once() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    patch_instance(&state, &[("crawler.policy", serde_json::json!("lockdown"))]).await;

    assert_eq!(
        as_json(state.crawler_cache.read().await.flags),
        as_json(CrawlerFlags::from_policy(CrawlerPolicy::Lockdown)),
        "known crawlers must not keep getting full pages after Lockdown is saved"
    );
}

#[tokio::test]
async fn saving_a_custom_crawler_rule_reaches_the_crawler_cache_at_once() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    patch_instance(&state, &[("crawler.policy", serde_json::json!("custom"))]).await;

    patch_instance(&state, &[("crawler.tarpit", serde_json::json!(true))]).await;

    assert!(state.crawler_cache.read().await.flags.tarpit);
}

/// A database that cannot be read must not lift Lockdown or the honeypot
/// bans: the reload keeps the policy in force.
#[tokio::test]
async fn a_failed_reload_keeps_lockdown_in_force() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    patch_instance(&state, &[("crawler.policy", serde_json::json!("lockdown"))]).await;
    state
        .crawler_cache
        .write()
        .await
        .honeypot_ips
        .insert("203.0.113.9".into());
    state.pool.close().await;

    state.reload_crawler_cache().await;

    let cache = state.crawler_cache.read().await;
    assert_eq!(
        as_json(cache.flags),
        as_json(CrawlerFlags::from_policy(CrawlerPolicy::Lockdown)),
        "a failed read must not fall back to the standard policy"
    );
    assert!(cache.honeypot_ips.contains("203.0.113.9"));
}

#[tokio::test]
async fn importing_a_crawler_policy_reaches_the_crawler_cache_at_once() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;

    let Json(result) = crate::api::settings::import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(crate::api::settings::SettingsImport {
            version: 2,
            settings: HashMap::from([("crawler.policy".to_string(), "lockdown".to_string())]),
            infra: HashMap::new(),
            extra: HashMap::new(),
            home: None,
        }),
    )
    .await
    .unwrap();

    assert_eq!(result.imported, 1);
    assert_eq!(
        as_json(state.crawler_cache.read().await.flags),
        as_json(CrawlerFlags::from_policy(CrawlerPolicy::Lockdown)),
    );
}

/// An import applies crawler observation settings at once, as a PATCH
/// does, instead of after the observer's 60-second refresh.
#[tokio::test]
async fn importing_observation_settings_applies_them_at_once() {
    use mamori::crawlers::observation::ObservationMode;
    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    assert_eq!(
        state.collection_observer.config().mode,
        ObservationMode::Observe
    );

    let Json(result) = crate::api::settings::import_settings(
        crate::api::settings::tests_support::import_headers(&state).await,
        State(state.clone()),
        Extension(admin_auth()),
        Json(crate::api::settings::SettingsImport {
            version: 2,
            settings: HashMap::from([("crawler.observation_mode".to_string(), "off".to_string())]),
            infra: HashMap::new(),
            extra: HashMap::new(),
            home: None,
        }),
    )
    .await
    .unwrap();

    assert_eq!(result.imported, 1);
    assert_eq!(
        state.collection_observer.config().mode,
        ObservationMode::Off
    );
}
