//! Token admission: the presenting credential, firewall and zone policy.

use super::*;
use crate::users::Role;

#[tokio::test]
async fn account_access_disabled_account_cannot_use_presenting_credentials() {
    use crate::{
        grant_authority::GrantActor,
        users::{AccessUpdate, set_disabled_authorized},
    };

    let pool = test_database().await;
    let rules = Rules::new().await;
    let id = user(&pool, "disabled-token-owner", Role::User).await;
    let origin = from(LOCAL);
    let old_session = "active-before-disable";
    crate::test_support::create_session(&pool, old_session, id, 3600)
        .await
        .unwrap();
    let old_hash = sakka_auth::sha256_hex(old_session);
    let old_token = mint(&pool, &rules, origin, id, &old_hash)
        .await
        .unwrap()
        .token()
        .unwrap();

    assert_eq!(
        set_disabled_authorized(&pool, id, true, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    assert!(
        current(&pool, Presented::Session(old_session))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        current(&pool, Presented::PersonalToken(old_token.token()))
            .await
            .unwrap()
            .is_none()
    );

    // Both checks must require an enabled account even when a personal
    // credential row is still present.
    let session = "disabled-session-fixture";
    let token = "disabled-personal-token-fixture";
    let session_hash = sakka_auth::sha256_hex(session);
    let token_hash = sakka_auth::sha256_hex(token);
    crate::test_support::create_session(&pool, session, id, 3600)
        .await
        .unwrap();
    crate::test_support::create_api_token(&pool, id, "fixture", &token_hash, "user", None)
        .await
        .unwrap();
    for presented in [
        Presented::Session(session),
        Presented::PersonalToken(token),
        Presented::BoundTo {
            user_id: id,
            credential_hash: &session_hash,
        },
        Presented::BoundTo {
            user_id: id,
            credential_hash: &token_hash,
        },
    ] {
        assert_eq!(
            super::super::access(&pool, origin, presented)
                .await
                .unwrap(),
            Access::Unknown
        );
        assert!(current(&pool, presented).await.unwrap().is_none());
    }
    for hash in [&session_hash, &token_hash] {
        assert_eq!(
            refused(mint(&pool, &rules, origin, id, hash).await),
            Refusal::CredentialsChanged
        );
    }
    assert!(matches!(
        super::super::access(&pool, origin, Presented::Instance)
            .await
            .unwrap(),
        Access::Granted(_)
    ));
}

/// A session for `user_id` recording `factor`, inserted as a fixture.
async fn presenting_session(pool: &Pool, user_id: i64, factor: Option<SecondFactor>) -> String {
    let raw = sakka_auth::generate_token();
    let now = sakka_content::dates::now_seconds();
    sqlx::query(crate::sq(
        "INSERT INTO sessions (token, created_at, expires_at, user_id, second_factor)
         VALUES ($1, $2, $3, $4, $5)",
    ))
    .bind(sakka_auth::sha256_hex(&raw))
    .bind(now)
    .bind(now + 3600)
    .bind(user_id)
    .bind(factor.map(SecondFactor::as_str))
    .execute(pool)
    .await
    .unwrap();
    sakka_auth::sha256_hex(&raw)
}

async fn mint(
    pool: &Pool,
    rules: &Rules,
    origin: Origin,
    user_id: i64,
    presenting_hash: &str,
) -> Result<Admission> {
    admit(
        pool,
        rules.gate(),
        origin,
        Grant::Token {
            user_id,
            presenting_hash,
            name: "automation",
            scope: "user",
            expires_at: None,
        },
    )
    .await
}

async fn tokens_of(pool: &Pool, user_id: i64) -> Vec<Option<String>> {
    sqlx::query_scalar(crate::sq(
        "SELECT second_factor FROM api_tokens WHERE user_id=$1",
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn token_records_the_factor_of_the_presenting_session() {
    let pool = test_database().await;
    let rules = Rules::new().await;
    let id = user(&pool, "token-admin", Role::Admin).await;
    let presenting = presenting_session(&pool, id, Some(SecondFactor::Totp)).await;
    let token = mint(&pool, &rules, from(WAN), id, &presenting)
        .await
        .unwrap()
        .token()
        .unwrap();
    assert!(!token.token().is_empty());
    assert_eq!(tokens_of(&pool, id).await, vec![Some("totp".to_owned())]);

    // A token minted with that token carries the factor on.
    let child = mint(
        &pool,
        &rules,
        from(WAN),
        id,
        &sakka_auth::sha256_hex(token.token()),
    )
    .await
    .unwrap()
    .token()
    .unwrap();
    assert_ne!(child.id(), token.id());
    assert_eq!(
        tokens_of(&pool, id).await,
        vec![Some("totp".to_owned()), Some("totp".to_owned())]
    );
}

#[tokio::test]
async fn token_from_an_admin_session_without_a_factor_is_refused_off_localhost() {
    let pool = test_database().await;
    let rules = Rules::new().await;
    let id = user(&pool, "floor-admin", Role::Admin).await;
    let presenting = presenting_session(&pool, id, None).await;
    for origin in [from(LAN), from(WAN)] {
        assert_eq!(
            refused(mint(&pool, &rules, origin, id, &presenting).await),
            Refusal::MfaRequired
        );
    }
    let local = mint(&pool, &rules, from(LOCAL), id, &presenting)
        .await
        .unwrap()
        .token()
        .unwrap();
    assert!(local.id() > 0);
    assert_eq!(tokens_of(&pool, id).await, vec![None]);
}

#[tokio::test]
async fn token_is_refused_from_a_denied_zone_or_blocked_address() {
    let pool = test_database().await;
    let rules = Rules::new().await;
    let id = user(&pool, "token-user", Role::User).await;
    let presenting = presenting_session(&pool, id, None).await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#).await;
    assert_eq!(
        refused(mint(&pool, &rules, from(WAN), id, &presenting).await),
        Refusal::ZoneDenied
    );
    set_policy(&pool, "{}").await;
    rules.block(WAN).await;
    assert_eq!(
        refused(mint(&pool, &rules, from(WAN), id, &presenting).await),
        Refusal::Blocked
    );
    assert!(tokens_of(&pool, id).await.is_empty());
}

#[tokio::test]
async fn token_needs_an_active_credential_of_the_same_user() {
    let pool = test_database().await;
    let rules = Rules::new().await;
    let owner = user(&pool, "token-owner", Role::User).await;
    let other = user(&pool, "token-other", Role::User).await;
    let presenting = presenting_session(&pool, owner, None).await;
    assert_eq!(
        refused(mint(&pool, &rules, from(LOCAL), other, &presenting).await),
        Refusal::CredentialsChanged
    );
    assert_eq!(
        refused(mint(&pool, &rules, from(LOCAL), owner, "no-such-credential").await),
        Refusal::CredentialsChanged
    );
    assert!(tokens_of(&pool, other).await.is_empty());
    assert!(tokens_of(&pool, owner).await.is_empty());
}
