//! A damaged stored MAC policy must not become an allow-all login policy.

use super::*;

#[tokio::test]
async fn invalid_mac_policy_cannot_authorize_a_password_login() {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = 'Security test'\nbase_url = ''\n[server]\ndev_mode = false\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let hash = hash_password("Synthetic-Password-8317!").unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "ctf-mac-denied-user",
        &hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let denied = sakka_auth::mac::MacConfig {
        roles: std::collections::HashMap::from([(
            "user".into(),
            sakka_auth::mac::ZonePolicies {
                wan: sakka_auth::mac::ZonePolicy {
                    allowed: false,
                    mfa: MfaRequirement::Optional,
                },
                ..Default::default()
            },
        )]),
        users: Default::default(),
    };
    sakka_db::mac::save_config(&pool, &denied).await.unwrap();
    let before = enforce_mac(&pool, user_id, "user", Some("203.0.113.77"))
        .await
        .unwrap_err();
    assert_eq!(before.0, StatusCode::FORBIDDEN);

    sakka_db::settings::set(&pool, sakka_db::settings::MAC_CONFIG, "{")
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let result = login(
        State(state),
        Extension(crate::api::ClientIp(Some("203.0.113.77".into()))),
        Json(LoginRequest {
            username: "ctf-mac-denied-user".into(),
            password: "Synthetic-Password-8317!".into(),
        }),
    )
    .await;
    assert_eq!(result.unwrap_err().0, StatusCode::INTERNAL_SERVER_ERROR);
    let sessions: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM sessions WHERE user_id = $1",
    ))
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sessions, 0);
}
