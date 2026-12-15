//! A held passkey deletion must respect credential revocation before its write.

use super::*;
use axum::http::{Method, header};

#[tokio::test]
async fn held_delete_cannot_remove_passkey_after_password_revokes_session() {
    let temporary = TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let username = "held-passkey-delete";
    let old_password = "Synthetic-Old-Passkey-Delete-5281!";
    let password_hash = crate::api::auth::hash_password(old_password).unwrap();
    let user_id =
        sakka_db::users::create(&pool, username, &password_hash, sakka_db::users::Role::User)
            .await
            .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let passkey_id = sakka_db::passkeys::insert(&pool, user_id, "{}", "Synthetic key", "delete01")
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(temporary.path(), pool.clone()).await);
    let app = crate::api::router(state);

    let (started, resume) =
        crate::api::auth::credential_race_tests::install("passkey-delete", username);
    let held_request = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/auth/passkeys/{passkey_id}"))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held request must pass admission before final delete")
        .unwrap();

    let changed = Request::builder()
        .method(Method::PUT)
        .uri("/auth/password")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"current":"Synthetic-Old-Passkey-Delete-5281!","new":"Synthetic-New-Passkey-Delete-5281!"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(changed).await.unwrap().status(),
        StatusCode::OK
    );
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::passkeys::list_for_user(&pool, user_id)
            .await
            .unwrap()
            .len(),
        1
    );
}
