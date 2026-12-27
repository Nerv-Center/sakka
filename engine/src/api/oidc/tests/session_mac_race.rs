//! Existing linked OIDC callback held across a committed network deny.

use super::*;

#[tokio::test]
async fn linked_callback_cannot_insert_session_after_wan_deny() {
    let (_tmp, state, _local_router, provider) =
        closed_registration::provider_app("raced-linked-oidc", "raced-linked-sub").await;
    let router = oidc_router_for_ip(state.clone(), "203.0.113.57");
    let user_id = sakka_db::users::create(
        &state.pool,
        "raced-linked-oidc",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::oidc::link(&state.pool, user_id, "test", "raced-linked-sub")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();

    let (started, resume) =
        crate::api::auth::credential_race_tests::install("oidc-session", "raced-linked-oidc");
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
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    assert!(state.oidc_exchange_codes.lock().await.is_empty());
    provider.abort();
}

#[tokio::test]
async fn linked_callback_uses_new_mfa_requirement_before_session() {
    let (_tmp, state, _local_router, provider) =
        closed_registration::provider_app("raced-mfa-oidc", "raced-mfa-sub").await;
    let router = oidc_router_for_ip(state.clone(), "203.0.113.58");
    let user_id = sakka_db::users::create(
        &state.pool,
        "raced-mfa-oidc",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::oidc::link(&state.pool, user_id, "test", "raced-mfa-sub")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();

    let (started, resume) =
        crate::api::auth::credential_race_tests::install("oidc-session", "raced-mfa-oidc");
    let callback =
        tokio::spawn(async move { closed_registration::callback_location(&router).await });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    let location = callback.await.unwrap();
    assert_eq!(location, "/_kanri/login?oidc_error=mfa_not_set_up");
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    assert!(state.oidc_exchange_codes.lock().await.is_empty());
    provider.abort();
}

#[tokio::test]
async fn linked_callback_creates_a_totp_challenge_when_mfa_becomes_required() {
    let (_tmp, state, _local_router, provider) =
        closed_registration::provider_app("raced-totp-oidc", "raced-totp-sub").await;
    let router = oidc_router_for_ip(state.clone(), "203.0.113.59");
    let user_id = sakka_db::users::create(
        &state.pool,
        "raced-totp-oidc",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::oidc::link(&state.pool, user_id, "test", "raced-totp-sub")
        .await
        .unwrap();
    sakka_db::totp::set_secret(&state.pool, user_id, "JBSWY3DPEHPK3PXP")
        .await
        .unwrap();
    sakka_db::settings::set(&state.pool, sakka_db::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();

    let (started, resume) =
        crate::api::auth::credential_race_tests::install("oidc-session", "raced-totp-oidc");
    let callback =
        tokio::spawn(async move { closed_registration::callback_location(&router).await });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    sakka_db::settings::set(
        &state.pool,
        sakka_db::settings::MAC_CONFIG,
        r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#,
    )
    .await
    .unwrap();
    resume.send(()).unwrap();
    let location = callback.await.unwrap();
    let url = url::Url::parse(&format!("https://sakka.test{location}")).unwrap();
    let challenge = url
        .query_pairs()
        .find(|(key, _)| key == "oidc_mfa")
        .map(|(_, value)| value.into_owned())
        .expect("required MFA callback must return a TOTP challenge");
    assert!(state.mfa_pending.lock().await.contains_key(&challenge));
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id=$1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    assert!(state.oidc_exchange_codes.lock().await.is_empty());
    provider.abort();
}
