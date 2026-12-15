//! A held TOTP removal must respect password revocation before its final write.

use super::*;
use axum::body::Body;
use axum::http::{Method, Request};
use tower::ServiceExt;

#[tokio::test]
async fn held_delete_cannot_remove_totp_after_password_revokes_session() {
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let old_password = "Synthetic-Old-TOTP-Delete-5281!";
    let password_hash = crate::api::auth::hash_password(old_password).unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "held-totp-delete",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, user_id, 3600)
        .await
        .unwrap();
    let secret = "JBSWY3DPEHPK3PXP";
    sakka_db::totp::set_secret(&pool, user_id, secret)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::test_app_state(temporary.path(), pool.clone()).await);
    let app = crate::api::router(state);

    let (started, resume) =
        crate::api::auth::credential_race_tests::install("totp-delete", "held-totp-delete");
    let request = Request::builder()
        .method(Method::DELETE)
        .uri("/auth/totp")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(format!(r#"{{"password":"{old_password}"}}"#)))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held request must verify the password before the final delete")
        .unwrap();

    let changed = Request::builder()
        .method(Method::PUT)
        .uri("/auth/password")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(
            r#"{"current":"Synthetic-Old-TOTP-Delete-5281!","new":"Synthetic-New-TOTP-Delete-5281!"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(changed).await.unwrap().status(),
        StatusCode::OK
    );
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::totp::get_secret(&pool, user_id)
            .await
            .unwrap()
            .as_deref(),
        Some(secret)
    );
}
