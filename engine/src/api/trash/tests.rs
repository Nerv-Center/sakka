//! Regression tests for Trash mutation authority at the final write boundary.

use super::*;
use axum::body::Body;
use axum::http::{HeaderMap, StatusCode, header};
use tempfile::TempDir;
use tower::ServiceExt;

fn session_headers(session: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    headers
}

async fn trashed_post() -> (TempDir, Arc<AppState>, AuthUser, String) {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "trash-auth", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "trash-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "trash-auth", "space-admin")
        .await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "trash-auth",
        "general",
        "synthetic",
        user_id,
        false,
        "public",
    )
    .await;
    let user = AuthUser {
        id: user_id,
        username: "trash-admin".into(),
        role: "admin".into(),
    };
    let _ = crate::api::posts::delete(
        axum::extract::State(state.clone()),
        Extension(user.clone()),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
        session_headers(&session),
    )
    .await
    .unwrap();
    assert!(
        tmp.path()
            .join(".trash/trash-auth/general/synthetic.typ")
            .is_file()
    );
    (tmp, state, user, session)
}

/// Trash reads wait for the trashed source without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn trash_reads_sources_off_the_runtime_thread() {
    use crate::test_fifo::assert_reads_off_runtime;
    const SOURCE: &[u8] = b"---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n";
    let path = || Path(("trash-auth".into(), "general".into(), "synthetic".into()));

    let (tmp, state, user, _) = trashed_post().await;
    let trashed = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let listed = assert_reads_off_runtime(&trashed, SOURCE, list(State(state), Extension(user)))
        .await
        .unwrap();
    assert!(listed.0.iter().any(|entry| entry.title == "Held"));

    let (tmp, state, user, session) = trashed_post().await;
    let restore = restore(
        State(state),
        Extension(user),
        path(),
        session_headers(&session),
    );
    let restored = assert_reads_off_runtime(&trashed_in(&tmp), SOURCE, restore)
        .await
        .unwrap();
    assert_eq!(restored.title, "Held");

    let (tmp, state, user, session) = trashed_post().await;
    let destroy = destroy(
        State(state),
        Extension(user),
        path(),
        session_headers(&session),
    );
    let destroyed = assert_reads_off_runtime(&trashed_in(&tmp), SOURCE, destroy)
        .await
        .unwrap();
    assert_eq!(destroyed.deleted, "synthetic");
    assert!(!trashed_in(&tmp).exists());
}

#[cfg(unix)]
fn trashed_in(tmp: &TempDir) -> std::path::PathBuf {
    tmp.path().join(".trash/trash-auth/general/synthetic.typ")
}

#[tokio::test]
async fn revoked_administrator_cannot_restore_trashed_post() {
    let (tmp, state, user, session) = trashed_post().await;
    sakka_db::users::update_password_by_id(&state.pool, user.id, "new-password")
        .await
        .unwrap();
    let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let source = tmp.path().join("content/trash-auth/general/synthetic.typ");
    let original = std::fs::read(&trash).unwrap();
    let result = restore(
        axum::extract::State(state.clone()),
        Extension(user),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
        session_headers(&session),
    )
    .await;
    let status = result.err().map_or(StatusCode::OK, |error| error.0);
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(std::fs::read(trash).unwrap(), original);
    assert!(!source.exists());
}

#[tokio::test]
async fn revoked_administrator_cannot_destroy_trashed_post() {
    let (tmp, state, user, session) = trashed_post().await;
    sakka_db::users::update_password_by_id(&state.pool, user.id, "new-password")
        .await
        .unwrap();
    let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let source = tmp.path().join("content/trash-auth/general/synthetic.typ");
    let original = std::fs::read(&trash).unwrap();
    let result = destroy(
        axum::extract::State(state.clone()),
        Extension(user),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
        session_headers(&session),
    )
    .await;
    let status = result.err().map_or(StatusCode::OK, |error| error.0);
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(std::fs::read(trash).unwrap(), original);
    assert!(!source.exists());
}

#[tokio::test]
async fn demoted_administrator_cannot_restore_trashed_post() {
    let (tmp, state, user, session) = trashed_post().await;
    let _ = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "retained-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    // Isolate the role check: the normal role-update API also revokes sessions.
    sqlx::query("UPDATE users SET role='user' WHERE id=$1")
        .bind(user.id)
        .execute(&state.pool)
        .await
        .unwrap();
    let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let original = std::fs::read(&trash).unwrap();
    let result = restore(
        axum::extract::State(state.clone()),
        Extension(user),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
        session_headers(&session),
    )
    .await;
    assert_eq!(
        result.err().map_or(StatusCode::OK, |error| error.0),
        StatusCode::FORBIDDEN
    );
    assert_eq!(std::fs::read(trash).unwrap(), original);
}

#[tokio::test]
async fn configured_global_token_can_restore_and_destroy_trashed_posts() {
    for method in ["POST", "DELETE"] {
        let (tmp, state, _user, _session) = trashed_post().await;
        let request = axum::http::Request::builder()
            .method(method)
            .uri("/trash/trash-auth/general/synthetic")
            .header(header::AUTHORIZATION, "Bearer rbac-test-token")
            .body(Body::empty())
            .unwrap();
        let response = crate::api::router(state).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "global token {method}");
        let source = tmp.path().join("content/trash-auth/general/synthetic.typ");
        let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
        assert!(!trash.exists());
        assert_eq!(source.exists(), method == "POST");
    }
}

#[tokio::test]
async fn authorized_trash_errors_preserve_missing_and_occupied_sources() {
    let (tmp, state, user, session) = trashed_post().await;
    let missing = restore(
        axum::extract::State(state.clone()),
        Extension(user.clone()),
        Path(("trash-auth".into(), "general".into(), "missing".into())),
        session_headers(&session),
    )
    .await;
    assert_eq!(missing.err().unwrap().0, StatusCode::NOT_FOUND);

    let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let original = std::fs::read(&trash).unwrap();
    let source = tmp.path().join("content/trash-auth/general/synthetic.typ");
    std::fs::write(&source, b"occupied destination").unwrap();
    let occupied = restore(
        axum::extract::State(state.clone()),
        Extension(user.clone()),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
        session_headers(&session),
    )
    .await;
    assert_eq!(occupied.err().unwrap().0, StatusCode::CONFLICT);
    assert_eq!(std::fs::read(&source).unwrap(), b"occupied destination");
    assert_eq!(std::fs::read(&trash).unwrap(), original);

    let missing = destroy(
        axum::extract::State(state),
        Extension(user),
        Path(("trash-auth".into(), "general".into(), "missing".into())),
        session_headers(&session),
    )
    .await;
    assert_eq!(missing.err().unwrap().0, StatusCode::NOT_FOUND);
}

#[cfg(unix)]
#[derive(Clone, Copy)]
enum TrashOperation {
    Restore,
    Destroy,
}

#[cfg(unix)]
async fn held_trash_operation_serializes_password_change(operation: TrashOperation) {
    use std::io::Write;

    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "trash-auth", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "trash-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, user_id, "trash-auth", "space-admin")
        .await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "trash-auth",
        "general",
        "synthetic",
        user_id,
        false,
        "public",
    )
    .await;
    let user = AuthUser {
        id: user_id,
        username: "trash-admin".into(),
        role: "admin".into(),
    };
    let headers = session_headers(&session);
    let _ = crate::api::posts::delete(
        axum::extract::State(state.clone()),
        Extension(user.clone()),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
        headers.clone(),
    )
    .await
    .unwrap();
    let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let source = tmp.path().join("content/trash-auth/general/synthetic.typ");
    let original = std::fs::read(&trash).unwrap();
    std::fs::remove_file(&trash).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&trash)
            .status()
            .unwrap()
            .success()
    );

    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let writer_path = trash.clone();
    let writer = std::thread::spawn(move || {
        let mut pipe = std::fs::OpenOptions::new()
            .write(true)
            .open(writer_path)
            .unwrap();
        opened_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        pipe.write_all(&original).unwrap();
    });
    let operation_state = state.clone();
    let held = tokio::spawn(async move {
        let path = Path(("trash-auth".into(), "general".into(), "synthetic".into()));
        match operation {
            TrashOperation::Restore => restore(
                axum::extract::State(operation_state),
                Extension(user),
                path,
                headers,
            )
            .await
            .map(|_| ()),
            TrashOperation::Destroy => destroy(
                axum::extract::State(operation_state),
                Extension(user),
                path,
                headers,
            )
            .await
            .map(|_| ()),
        }
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        tokio::task::spawn_blocking(move || opened_rx.recv().unwrap()),
    )
    .await
    .expect("Trash operation reached the FIFO")
    .unwrap();

    let change_pool = state.pool.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let change = tokio::spawn(async move {
        started_tx.send(()).unwrap();
        sakka_db::users::update_password_by_id(&change_pool, user_id, "new-password")
            .await
            .unwrap();
    });
    started_rx.await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let change_waited = !change.is_finished();
    release_tx.send(()).unwrap();
    let status = held
        .await
        .unwrap()
        .err()
        .map_or(StatusCode::OK, |error| error.0);
    change.await.unwrap();
    writer.join().unwrap();
    eprintln!("Trash operation status: {status}; password change waited: {change_waited}");
    assert_eq!(status, StatusCode::OK);
    assert!(
        change_waited,
        "password change must wait for the guarded Trash mutation"
    );
    match operation {
        TrashOperation::Restore => assert!(source.is_file() && !trash.exists()),
        TrashOperation::Destroy => assert!(!source.exists() && !trash.exists()),
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_trash_restore_serializes_password_change() {
    held_trash_operation_serializes_password_change(TrashOperation::Restore).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_trash_destroy_serializes_password_change() {
    held_trash_operation_serializes_password_change(TrashOperation::Destroy).await;
}
