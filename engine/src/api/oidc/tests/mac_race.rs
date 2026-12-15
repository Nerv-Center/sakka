//! Callback regression for a network rule committed during OIDC provisioning.

use super::*;

#[tokio::test]
async fn callback_cannot_provision_after_current_wan_deny() {
    let (_tmp, state, _local_router, provider) =
        closed_registration::provider_app("raced-oidc", "raced-oidc-sub").await;
    let router = oidc_router_for_ip(state.clone(), "203.0.113.44");
    sakka_db::users::create(
        &state.pool,
        "existing-admin",
        "*",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "true")
        .await
        .unwrap();

    let (started, resume) =
        crate::api::auth::credential_race_tests::install("oidc-provision", "raced-oidc");
    let callback =
        tokio::spawn(async move { closed_registration::callback_location(&router).await });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    let location = callback.await.unwrap();
    assert_eq!(location, "/_kanri/login?oidc_error=zone_denied");
    assert!(
        sakka_db::users::find_by_username(&state.pool, "raced-oidc")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sakka_db::oidc::find_by_subject(&state.pool, "test", "raced-oidc-sub")
            .await
            .unwrap(),
        None
    );
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    assert!(state.oidc_exchange_codes.lock().await.is_empty());
    provider.abort();
}
