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

#[cfg(windows)]
#[tokio::test]
async fn drive_relative_module_name_cannot_write_outside_library() {
    let current_dir = std::env::current_dir().unwrap();
    let drive = current_dir.to_str().unwrap().chars().next().unwrap();
    assert!(drive.is_ascii_alphabetic());
    let tmp = tempfile::tempdir_in(&current_dir).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let user_id = sakka_db::users::create(
        &pool,
        "library-operator",
        &crate::api::auth::hash_password("test-password").unwrap(),
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&pool, user_id).await.unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, user_id, 3600)
        .await
        .unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let app = crate::api::router(state);
    let flag = "CTF{windows_drive_relative_lib_escape}";
    let body = serde_json::json!({"content": flag}).to_string();
    let filename = format!("ctf_windows_escape_{}.typ", std::process::id());
    let escaped = current_dir.join(&filename);
    assert!(!escaped.exists());
    let request = Request::builder()
        .method("PUT")
        .uri(format!(
            "/lib/{drive}:{}",
            filename.trim_end_matches(".typ")
        ))
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let response_body = to_bytes(response.into_body(), 4096).await.unwrap();
    let planted = escaped.exists();
    if planted {
        assert_eq!(std::fs::read_to_string(&escaped).unwrap(), flag);
        std::fs::remove_file(&escaped).unwrap();
    }
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "{}",
        String::from_utf8_lossy(&response_body)
    );
    assert!(!planted, "drive-relative module was written outside lib");
}

/// Library reads wait for the file without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn library_reads_leave_the_runtime_thread_free() {
    use crate::api::rbac_http_test::{create_test_user, grant_space_role, seed_space};
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("lib")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let module = tmp.path().join("lib/held.typ");
    let source = b"#let held_marker = 1\n";

    let one = crate::test_fifo::assert_reads_off_runtime(
        &module,
        source,
        get_one(State(state.clone()), Path("held".into())),
    )
    .await
    .unwrap();
    assert_eq!(one.content.as_bytes(), source);

    seed_space(&pool, tmp.path(), "library-space", "public").await;
    let (id, _) = create_test_user(&pool, "library-writer", sakka_db::users::Role::User).await;
    grant_space_role(&pool, id, "library-space", "editor").await;
    let writer = AuthUser {
        id,
        username: "library-writer".into(),
        role: "user".into(),
    };
    let listed = crate::test_fifo::assert_reads_off_runtime(
        &module,
        source,
        list(State(state), Extension(writer)),
    )
    .await
    .unwrap();
    assert_eq!(listed[0].exports, ["held_marker"]);
}
