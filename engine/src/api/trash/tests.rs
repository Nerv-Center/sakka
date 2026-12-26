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
    trashed_post_in("general", false).await
}

async fn trashed_post_in(
    category: &str,
    draft: bool,
) -> (TempDir, Arc<AppState>, AuthUser, String) {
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
        category,
        "synthetic",
        user_id,
        draft,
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
        Path(("trash-auth".into(), category.into(), "synthetic".into())),
        session_headers(&session),
    )
    .await
    .unwrap();
    assert!(
        tmp.path()
            .join(format!(".trash/trash-auth/{category}/synthetic.typ"))
            .is_file()
    );
    (tmp, state, user, session)
}

/// The address breaks a rule, so the post comes back as a draft. It is still a
/// blocked one unless it was a draft in the trash: for a post that went there
/// before the trash kept that, its file says so.
#[tokio::test]
async fn a_scheduled_post_that_the_restore_makes_a_draft_comes_back_blocked() {
    let category = "c".repeat(97);
    for was_draft in [false, true] {
        let (_tmp, state, user, session) = trashed_post_in(&category, was_draft).await;
        let updated = sqlx::query("UPDATE trashed_post_authors SET draft=NULL,access_lost_at=1")
            .execute(&state.pool)
            .await
            .unwrap();
        assert_eq!(updated.rows_affected(), 1);
        let restored = restore(
            State(state.clone()),
            crate::api::write_authority::WriteAuthority::for_test_headers(
                user,
                &session_headers(&session),
                crate::api::policy::AuthLevel::Admin,
                Some("trash-auth"),
            ),
            Path(("trash-auth".into(), category.clone(), "synthetic".into())),
        )
        .await;
        assert!(restored.is_ok());
        let row: (bool, bool) =
            sqlx::query_as("SELECT draft,access_lost_at IS NOT NULL FROM posts")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(row, (true, !was_draft), "was a draft: {was_draft}");
    }
}

/// Trash reads wait for the trashed source without holding the runtime thread.
#[cfg(unix)]
#[tokio::test]
async fn trash_reads_sources_off_the_runtime_thread() {
    use crate::test_fifo::assert_reads_off_runtime;
    const SOURCE: &[u8] = b"---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n";
    let (tmp, state, user, _) = trashed_post().await;
    let trashed = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let listed = assert_reads_off_runtime(&trashed, SOURCE, list(State(state), Extension(user)))
        .await
        .unwrap();
    assert!(listed.0.iter().any(|entry| entry.title == "Held"));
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
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user,
            &session_headers(&session),
            crate::api::policy::AuthLevel::Admin,
            Some("trash-auth"),
        ),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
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
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user,
            &session_headers(&session),
            crate::api::policy::AuthLevel::Admin,
            Some("trash-auth"),
        ),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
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
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user,
            &session_headers(&session),
            crate::api::policy::AuthLevel::Admin,
            Some("trash-auth"),
        ),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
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
            .extension(crate::api::local_peer())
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
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user.clone(),
            &session_headers(&session),
            crate::api::policy::AuthLevel::Admin,
            Some("trash-auth"),
        ),
        Path(("trash-auth".into(), "general".into(), "missing".into())),
    )
    .await;
    assert_eq!(missing.err().unwrap().0, StatusCode::NOT_FOUND);

    let trash = tmp.path().join(".trash/trash-auth/general/synthetic.typ");
    let original = std::fs::read(&trash).unwrap();
    let source = tmp.path().join("content/trash-auth/general/synthetic.typ");
    std::fs::write(&source, b"occupied destination").unwrap();
    let occupied = restore(
        axum::extract::State(state.clone()),
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user.clone(),
            &session_headers(&session),
            crate::api::policy::AuthLevel::Admin,
            Some("trash-auth"),
        ),
        Path(("trash-auth".into(), "general".into(), "synthetic".into())),
    )
    .await;
    assert_eq!(occupied.err().unwrap().0, StatusCode::CONFLICT);
    assert_eq!(std::fs::read(&source).unwrap(), b"occupied destination");
    assert_eq!(std::fs::read(&trash).unwrap(), original);

    let missing = destroy(
        axum::extract::State(state),
        crate::api::write_authority::WriteAuthority::for_test_headers(
            user,
            &session_headers(&session),
            crate::api::policy::AuthLevel::Admin,
            Some("trash-auth"),
        ),
        Path(("trash-auth".into(), "general".into(), "missing".into())),
    )
    .await;
    assert_eq!(missing.err().unwrap().0, StatusCode::NOT_FOUND);
}

#[derive(Clone, Copy)]
enum TrashOperation {
    Restore,
    Destroy,
}

async fn held_trash_operation_serializes_password_change(operation: TrashOperation) {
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
    let phase = match operation {
        TrashOperation::Restore => "filesystem-move-applied",
        TrashOperation::Destroy => "filesystem-remove-applied",
    };
    let (applied, resume) = crate::api::auth::credential_race_tests::install(
        phase,
        &state.project_dir.to_string_lossy(),
    );
    let operation_state = state.clone();
    let held = tokio::spawn(async move {
        let path = Path(("trash-auth".into(), "general".into(), "synthetic".into()));
        match operation {
            TrashOperation::Restore => restore(
                axum::extract::State(operation_state),
                crate::api::write_authority::WriteAuthority::for_test_headers(
                    user,
                    &headers,
                    crate::api::policy::AuthLevel::Admin,
                    Some("trash-auth"),
                ),
                path,
            )
            .await
            .map(|_| ()),
            TrashOperation::Destroy => destroy(
                axum::extract::State(operation_state),
                crate::api::write_authority::WriteAuthority::for_test_headers(
                    user,
                    &headers,
                    crate::api::policy::AuthLevel::Admin,
                    Some("trash-auth"),
                ),
                path,
            )
            .await
            .map(|_| ()),
        }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, applied)
        .await
        .unwrap()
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
    resume.send(()).unwrap();
    let status = held
        .await
        .unwrap()
        .err()
        .map_or(StatusCode::OK, |error| error.0);
    change.await.unwrap();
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_trash_restore_serializes_password_change() {
    held_trash_operation_serializes_password_change(TrashOperation::Restore).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_trash_destroy_serializes_password_change() {
    held_trash_operation_serializes_password_change(TrashOperation::Destroy).await;
}

#[test]
fn a_restore_that_repairs_the_slug_names_both_addresses_in_its_commit() {
    assert_eq!(
        restore_commit_message("news", "general", "entry", "entry"),
        "Restore news/general/entry"
    );
    assert_eq!(
        restore_commit_message("news", "general", "v1.0", "v1-0"),
        "Restore news/general/v1.0 as news/general/v1-0"
    );
}
