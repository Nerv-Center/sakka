//! Reproduce first-factor MFA challenge exhaustion through the login handler.

use super::*;

async fn login_for(
    state: &Arc<AppState>,
    username: &str,
    password: &str,
) -> Result<axum::response::Response, ApiError> {
    login(
        State(state.clone()),
        Extension(ClientIp(Some("203.0.113.12".into()))),
        Json(LoginRequest {
            username: username.into(),
            password: password.into(),
        }),
    )
    .await
}

#[tokio::test]
async fn one_account_cannot_exhaust_mfa_challenges_for_another() {
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let password = "Synthetic-Mfa-Password-2839!";
    let hash = hash_password(password).unwrap();
    let attacker =
        sakka_db::users::create(&pool, "mfa-flooder", &hash, sakka_db::users::Role::User)
            .await
            .unwrap();
    let victim = sakka_db::users::create(&pool, "mfa-victim", &hash, sakka_db::users::Role::User)
        .await
        .unwrap();
    for id in [attacker, victim] {
        sakka_db::totp::set_secret(&pool, id, "JBSWY3DPEHPK3PXP")
            .await
            .unwrap();
    }
    let state = Arc::new(crate::serve::test_app_state(temporary.path(), pool).await);

    for index in 0..200 {
        let response = login_for(&state, "mfa-flooder", password).await;
        assert_eq!(
            response
                .as_ref()
                .map(|r| r.status())
                .map_err(ApiError::status),
            Ok(StatusCode::ACCEPTED),
            "attacker first-factor login {index}"
        );
    }
    let response = login_for(&state, "mfa-victim", password).await;
    println!(
        "victim first-factor login after 200 attacker challenges: {:?}",
        response
            .as_ref()
            .map(|r| r.status())
            .map_err(ApiError::status)
    );
    assert_eq!(
        response
            .as_ref()
            .map(|r| r.status())
            .map_err(ApiError::status),
        Ok(StatusCode::ACCEPTED),
        "one account exhausted the shared MFA challenge store"
    );
    let pending = state.mfa_pending.lock().await;
    assert!(
        pending
            .values()
            .filter(|challenge| challenge.user_id == attacker)
            .count()
            <= 8
    );
    assert_eq!(
        pending
            .values()
            .filter(|challenge| challenge.user_id == victim)
            .count(),
        1
    );
}
