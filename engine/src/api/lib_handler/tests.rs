//! Authorization regressions for CMS library source and metadata.
//! Exercises the real router; it does not trust handler-only role checks.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use super::*;

#[tokio::test]
async fn anonymous_cannot_read_library_source_or_list_modules() {
    let tmp = tempfile::TempDir::new().unwrap();
    let lib_dir = tmp.path().join("lib");
    std::fs::create_dir_all(&lib_dir).unwrap();
    let source = "#let private_marker = \"CTF{private_typst_source}\"\n";
    std::fs::write(lib_dir.join("ctf-secret.typ"), source).unwrap();

    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    let source_request = Request::builder()
        .uri("/lib/ctf-secret")
        .body(Body::empty())
        .unwrap();
    let source_response = app.clone().oneshot(source_request).await.unwrap();
    assert_eq!(source_response.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(source_response.into_body(), 1024).await.unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("CTF{private_typst_source}"));

    let list_request = Request::builder().uri("/lib").body(Body::empty()).unwrap();
    let list_response = app.clone().oneshot(list_request).await.unwrap();
    assert_eq!(list_response.status(), StatusCode::UNAUTHORIZED);

    let password_hash = crate::api::auth::hash_password("test-password").unwrap();
    let user_id = sakka_db::users::create(
        &pool,
        "ctf-user",
        &password_hash,
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let user_token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &user_token, user_id, 3600)
        .await
        .unwrap();
    let user_list = Request::builder()
        .uri("/lib")
        .header("cookie", format!("sakka_session={user_token}"))
        .body(Body::empty())
        .unwrap();
    let denied = app.clone().oneshot(user_list).await.unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let body = to_bytes(denied.into_body(), 1024).await.unwrap();
    assert!(!String::from_utf8_lossy(&body).contains("private_marker"));

    sakka_db::permissions::set(&pool, user_id, "proof", "author")
        .await
        .unwrap();
    let writer_list = Request::builder()
        .uri("/lib")
        .header("cookie", format!("sakka_session={user_token}"))
        .body(Body::empty())
        .unwrap();
    let allowed = app.oneshot(writer_list).await.unwrap();
    assert_eq!(allowed.status(), StatusCode::OK);
    let body = to_bytes(allowed.into_body(), 4096).await.unwrap();
    assert!(String::from_utf8_lossy(&body).contains("private_marker"));
}
