//! Theme deletion proofs across credential revocation.

use super::*;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

async fn fixture() -> (tempfile::TempDir, Arc<AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    let actor = sakka_db::users::create(
        &state.pool,
        "theme-delete-operator",
        "synthetic-old-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&state.pool, actor)
        .await
        .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &session, actor, 3600)
        .await
        .unwrap();
    let theme = tmp.path().join("themes/held-delete");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "name = 'Held Delete'\n").unwrap();
    std::fs::write(theme.join("ctf_flag.txt"), "CTF{theme_delete_regression}").unwrap();
    sakka_db::theme_configs::set(
        &state.pool,
        "held-delete",
        "default",
        "synthetic",
        &serde_json::json!({"marker":"before"}),
    )
    .await
    .unwrap();
    (tmp, state, actor, session)
}

fn delete_request(session: &str) -> Request<Body> {
    Request::builder()
        .method(Method::DELETE)
        .uri("/themes/held-delete")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap()
}

async fn assert_theme_intact(tmp: &tempfile::TempDir, state: &AppState) {
    assert!(tmp.path().join("themes/held-delete/ctf_flag.txt").is_file());
    assert_eq!(
        sakka_db::theme_configs::get(&state.pool, "held-delete", "default", "synthetic")
            .await
            .unwrap(),
        Some(serde_json::json!({"marker":"before"}))
    );
}

#[tokio::test]
async fn stale_operator_session_cannot_delete_theme() {
    let (tmp, state, actor, session) = fixture().await;
    sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let result = delete(
        State(state.clone()),
        Extension(AuthUser {
            id: actor,
            username: "theme-delete-operator".into(),
            role: "admin".into(),
        }),
        Path("held-delete".into()),
        headers,
    )
    .await;
    assert_eq!(result.unwrap_err().status(), StatusCode::UNAUTHORIZED);
    assert_theme_intact(&tmp, &state).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_theme_delete_cannot_finish_after_password_change() {
    use std::io::Write;

    let (tmp, state, actor, session) = fixture().await;
    let hold_dir = tmp.path().join("content/zzz-held-delete");
    std::fs::create_dir_all(&hold_dir).unwrap();
    let fifo = hold_dir.join("_space.toml");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let mut pipe = std::fs::OpenOptions::new().write(true).open(fifo).unwrap();
        opened_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        pipe.write_all(b"name = 'Synthetic hold'\n").unwrap();
    });
    let app = crate::api::router(state.clone());
    let held = tokio::spawn({
        let app = app.clone();
        let session = session.clone();
        async move { app.oneshot(delete_request(&session)).await.unwrap() }
    });
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        tokio::task::spawn_blocking(move || opened_rx.recv().unwrap()),
    )
    .await
    .expect("delete reached the space config FIFO")
    .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
        .await
        .unwrap();
    let fresh_status = app
        .clone()
        .oneshot(delete_request(&session))
        .await
        .unwrap()
        .status();
    release_tx.send(()).unwrap();
    let status = held.await.unwrap().status();
    writer.join().unwrap();
    assert!(
        matches!(
            fresh_status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "fresh revoked session returned {fresh_status}"
    );
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_theme_intact(&tmp, &state).await;
}

#[tokio::test]
async fn current_operator_can_delete_unassigned_theme_and_settings() {
    let (tmp, state, _, session) = fixture().await;
    let app = crate::api::router(state.clone());
    assert_eq!(
        app.oneshot(delete_request(&session))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert!(!tmp.path().join("themes/held-delete").exists());
    assert!(
        sakka_db::theme_configs::get(&state.pool, "held-delete", "default", "synthetic")
            .await
            .unwrap()
            .is_none()
    );
}
