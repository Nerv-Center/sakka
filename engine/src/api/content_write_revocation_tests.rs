//! Held content writes must not commit after the presenting session is revoked.

use std::{future::Future, sync::Arc};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let result = self.rx.poll_recv(cx);
        if matches!(result, std::task::Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        result
    }
}

async fn fixture() -> (tempfile::TempDir, Arc<crate::serve::AppState>, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "held-content", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-content-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(
        &state.pool,
        user_id,
        "held-content",
        "space-admin",
    )
    .await;
    (tmp, state, session)
}

pub(super) async fn finish_after_revocation(
    app: Router,
    session: &str,
    method: &str,
    path: &str,
    body: serde_json::Value,
) -> StatusCode {
    let change_app = app.clone();
    finish_after_change(app, session, method, path, body, async move {
        let change = crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(session),
            serde_json::json!({
                "current": "test-password-xyz",
                "new": "Synthetic-New-Content-Password-3928!"
            }),
        );
        assert_eq!(
            change_app.clone().oneshot(change).await.unwrap().status(),
            StatusCode::OK
        );
        assert_eq!(
            change_app
                .oneshot(crate::api::rbac_http_test::get_request(
                    "/auth/me",
                    Some(session)
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    })
    .await
}

pub(super) async fn finish_after_change<F: Future<Output = ()>>(
    app: Router,
    session: &str,
    method: &str,
    path: &str,
    body: serde_json::Value,
    change: F,
) -> StatusCode {
    let bytes = serde_json::to_vec(&body).unwrap();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    let started = Arc::new(tokio::sync::Notify::new());
    tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), started.notified())
        .await
        .expect("content write reached JSON body extraction");

    change.await;
    tx.send(Ok(Bytes::copy_from_slice(&bytes[1..])))
        .await
        .unwrap();
    drop(tx);
    held.await.unwrap().status()
}

#[tokio::test]
async fn held_post_create_cannot_publish_after_password_change() {
    let (tmp, state, session) = fixture().await;
    let marker = "CTF{post_created_after_password_revocation}";
    let status = finish_after_revocation(
        crate::api::router(state.clone()),
        &session,
        "POST",
        "/spaces/held-content/general/posts",
        serde_json::json!({
            "title": marker,
            "slug": "ctf-revoked-post",
            "body": marker,
            "draft": false,
            "visibility": "public"
        }),
    )
    .await;
    eprintln!("held post create after password change: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(
        !tmp.path()
            .join("content/held-content/general/ctf-revoked-post.typ")
            .exists()
    );
    assert!(
        sakka_db::posts::find_author_id(&state.pool, "held-content", "general", "ctf-revoked-post")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn held_post_update_cannot_change_public_source_after_password_change() {
    let (tmp, state, session) = fixture().await;
    let user = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap();
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "general",
        "existing-post",
        user.id,
        false,
        "public",
    )
    .await;
    let path = tmp
        .path()
        .join("content/held-content/general/existing-post.typ");
    let original = std::fs::read_to_string(&path).unwrap();
    let marker = "CTF{post_updated_after_password_revocation}";
    let status = finish_after_revocation(
        crate::api::router(state),
        &session,
        "PUT",
        "/spaces/held-content/general/posts/existing-post",
        serde_json::json!({"title": marker, "body": marker}),
    )
    .await;
    eprintln!("held post update after password change: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

#[tokio::test]
async fn held_category_create_cannot_publish_after_password_change() {
    let (tmp, state, session) = fixture().await;
    let status = finish_after_revocation(
        crate::api::router(state.clone()),
        &session,
        "POST",
        "/spaces/held-content/categories",
        serde_json::json!({"name": "CTF Category Created After Revocation"}),
    )
    .await;
    eprintln!("held category create after password change: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let slug = "ctf-category-created-after-revocation";
    assert!(!tmp.path().join("content/held-content").join(slug).exists());
    assert!(
        sakka_db::categories::get(&state.pool, "held-content", slug)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn held_category_update_cannot_change_public_description_after_password_change() {
    let (_tmp, state, session) = fixture().await;
    sakka_db::categories::insert(
        &state.pool,
        &sakka_db::categories::CategoryRow {
            space: "held-content".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let original = sakka_db::categories::get(&state.pool, "held-content", "general")
        .await
        .unwrap()
        .unwrap()
        .description;
    let marker = "CTF{category_updated_after_password_revocation}";
    let status = finish_after_revocation(
        crate::api::router(state.clone()),
        &session,
        "PUT",
        "/spaces/held-content/categories/general",
        serde_json::json!({"description": marker}),
    )
    .await;
    eprintln!("held category update after password change: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::categories::get(&state.pool, "held-content", "general")
            .await
            .unwrap()
            .unwrap()
            .description,
        original
    );
}

#[tokio::test]
async fn held_category_delete_cannot_move_posts_or_repair_general_after_password_change() {
    let (tmp, state, session) = fixture().await;
    sakka_db::categories::insert(
        &state.pool,
        &sakka_db::categories::CategoryRow {
            space: "held-content".into(),
            slug: "delete-me".into(),
            name: "Delete Me".into(),
            description: Some("CTF{category_deleted_after_password_revocation}".into()),
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "delete-me",
        "keep-post",
        user_id,
        false,
        "public",
    )
    .await;
    let source = tmp
        .path()
        .join("content/held-content/delete-me/keep-post.typ");
    std::fs::remove_dir(tmp.path().join("content/held-content/general")).unwrap();
    let status = finish_after_revocation(
        crate::api::router(state.clone()),
        &session,
        "DELETE",
        "/spaces/held-content/categories/delete-me",
        serde_json::json!({"selected_posts": []}),
    )
    .await;
    eprintln!("held category delete after password change: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(source.is_file());
    assert!(
        sakka_db::categories::get(&state.pool, "held-content", "delete-me")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        sakka_db::categories::get(&state.pool, "held-content", "general")
            .await
            .unwrap()
            .is_none()
    );
    assert!(!tmp.path().join("content/held-content/general").exists());
}

#[tokio::test]
async fn held_category_delete_respects_removed_source_and_target_grants() {
    for removed_space in ["held-content", "held-target"] {
        let (tmp, state, session) = fixture().await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "held-target", "public")
            .await;
        let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
            .await
            .unwrap()
            .unwrap()
            .id;
        sakka_db::permissions::set(&state.pool, user_id, "held-target", "author")
            .await
            .unwrap();
        for (space, slug) in [("held-content", "delete-me"), ("held-target", "general")] {
            sakka_db::categories::insert(
                &state.pool,
                &sakka_db::categories::CategoryRow {
                    space: space.into(),
                    slug: slug.into(),
                    name: slug.into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: 0,
                },
            )
            .await
            .unwrap();
        }
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            "held-content",
            "delete-me",
            "keep-post",
            user_id,
            false,
            "public",
        )
        .await;
        let status = finish_after_change(
            crate::api::router(state.clone()),
            &session,
            "DELETE",
            "/spaces/held-content/categories/delete-me",
            serde_json::json!({
                "selected_posts": ["keep-post"],
                "target_space": "held-target",
                "target_category": "general"
            }),
            async {
                sakka_db::permissions::delete(&state.pool, user_id, removed_space)
                    .await
                    .unwrap();
            },
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "removed {removed_space}");
        assert!(
            tmp.path()
                .join("content/held-content/delete-me/keep-post.typ")
                .is_file()
        );
        assert!(
            !tmp.path()
                .join("content/held-target/general/keep-post.typ")
                .exists()
        );
        assert!(
            sakka_db::categories::get(&state.pool, "held-content", "delete-me")
                .await
                .unwrap()
                .is_some()
        );
    }
}

#[tokio::test]
async fn held_post_move_cannot_relocate_source_after_password_change() {
    let (tmp, state, session) = fixture().await;
    let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "general",
        "keep-post",
        user_id,
        false,
        "public",
    )
    .await;
    sakka_db::categories::insert(
        &state.pool,
        &sakka_db::categories::CategoryRow {
            space: "held-content".into(),
            slug: "moved".into(),
            name: "Moved".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("content/held-content/moved")).unwrap();
    let source = tmp
        .path()
        .join("content/held-content/general/keep-post.typ");
    let destination = tmp.path().join("content/held-content/moved/keep-post.typ");
    let status = finish_after_revocation(
        crate::api::router(state.clone()),
        &session,
        "POST",
        "/spaces/held-content/general/posts/keep-post/move",
        serde_json::json!({"target_space": "held-content", "target_category": "moved"}),
    )
    .await;
    eprintln!("held post move after password change: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(source.is_file());
    assert!(!destination.exists());
    assert_eq!(
        sakka_db::posts::find_author_id(&state.pool, "held-content", "general", "keep-post")
            .await
            .unwrap(),
        Some(user_id)
    );
    assert!(
        sakka_db::posts::find_author_id(&state.pool, "held-content", "moved", "keep-post")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn held_post_move_respects_removed_source_and_target_grants() {
    for removed_space in ["held-content", "held-target"] {
        let (tmp, state, session) = fixture().await;
        crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "held-target", "public")
            .await;
        let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
            .await
            .unwrap()
            .unwrap()
            .id;
        sakka_db::permissions::set(&state.pool, user_id, "held-target", "author")
            .await
            .unwrap();
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            "held-content",
            "general",
            "keep-post",
            user_id,
            false,
            "public",
        )
        .await;
        let status = finish_after_change(
            crate::api::router(state.clone()),
            &session,
            "POST",
            "/spaces/held-content/general/posts/keep-post/move",
            serde_json::json!({
                "target_space": "held-target",
                "target_category": "general"
            }),
            async {
                sakka_db::permissions::delete(&state.pool, user_id, removed_space)
                    .await
                    .unwrap();
            },
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "removed {removed_space}");
        assert!(
            tmp.path()
                .join("content/held-content/general/keep-post.typ")
                .is_file()
        );
        assert!(
            !tmp.path()
                .join("content/held-target/general/keep-post.typ")
                .exists()
        );
    }
}

#[tokio::test]
async fn current_writer_can_update_and_removed_writer_cannot() {
    let (_tmp, state, session) = fixture().await;
    sakka_db::categories::insert(
        &state.pool,
        &sakka_db::categories::CategoryRow {
            space: "held-content".into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let request = |value: &str| {
        Request::builder()
            .method("PUT")
            .uri("/spaces/held-content/categories/general")
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={session}"))
            .body(Body::from(
                serde_json::json!({"description": value}).to_string(),
            ))
            .unwrap()
    };
    assert_eq!(
        app.clone()
            .oneshot(request("Current Writer"))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap()
        .id;
    sakka_db::permissions::delete(&state.pool, user_id, "held-content")
        .await
        .unwrap();
    assert_eq!(
        app.clone()
            .oneshot(request("Removed Writer"))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        sakka_db::categories::get(&state.pool, "held-content", "general")
            .await
            .unwrap()
            .unwrap()
            .description
            .as_deref(),
        Some("Current Writer")
    );
    sqlx::query("UPDATE spaces SET visibility='private' WHERE slug='held-content'")
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(
        app.oneshot(request("Hidden Writer"))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn stale_presenting_session_cannot_trash_post_after_password_change() {
    let (tmp, state, session) = fixture().await;
    let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "general",
        "keep-post",
        user_id,
        false,
        "public",
    )
    .await;
    let source = tmp
        .path()
        .join("content/held-content/general/keep-post.typ");
    let trash = tmp.path().join(".trash/held-content/general/keep-post.typ");
    let app = crate::api::router(state.clone());
    let change = crate::api::rbac_http_test::put_request(
        "/auth/password",
        Some(&session),
        serde_json::json!({
            "current": "test-password-xyz",
            "new": "Synthetic-New-Trash-Password-8111!"
        }),
    );
    assert_eq!(app.oneshot(change).await.unwrap().status(), StatusCode::OK);
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let result = crate::api::posts::delete(
        axum::extract::State(state),
        axum::Extension(crate::api::auth::AuthUser {
            id: user_id,
            username: "held-content-admin".into(),
            role: "admin".into(),
        }),
        axum::extract::Path(("held-content".into(), "general".into(), "keep-post".into())),
        headers,
    )
    .await;
    let status = result.err().map_or(StatusCode::OK, |error| error.0);
    eprintln!("stale presenting session post trash: {status}");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(source.is_file());
    assert!(!trash.exists());
}

#[tokio::test]
async fn post_trash_conflict_keeps_source_and_existing_trash() {
    let (tmp, state, session) = fixture().await;
    let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "general",
        "keep-post",
        user_id,
        false,
        "public",
    )
    .await;
    let source = tmp
        .path()
        .join("content/held-content/general/keep-post.typ");
    let original = std::fs::read(&source).unwrap();
    let trash = tmp.path().join(".trash/held-content/general/keep-post.typ");
    std::fs::create_dir_all(trash.parent().unwrap()).unwrap();
    std::fs::write(&trash, b"existing trash").unwrap();
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let error = crate::api::posts::delete(
        axum::extract::State(state),
        axum::Extension(crate::api::auth::AuthUser {
            id: user_id,
            username: "held-content-admin".into(),
            role: "admin".into(),
        }),
        axum::extract::Path(("held-content".into(), "general".into(), "keep-post".into())),
        headers,
    )
    .await
    .err()
    .expect("existing Trash filename must be rejected");
    assert_eq!(error.0, StatusCode::CONFLICT);
    assert_eq!(std::fs::read(source).unwrap(), original);
    assert_eq!(std::fs::read(trash).unwrap(), b"existing trash");
}

#[tokio::test]
async fn removed_post_writer_cannot_trash_source() {
    let (tmp, state, session) = fixture().await;
    let user_id = sakka_db::users::find_by_username(&state.pool, "held-content-admin")
        .await
        .unwrap()
        .unwrap()
        .id;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "general",
        "keep-post",
        user_id,
        false,
        "public",
    )
    .await;
    sakka_db::permissions::delete(&state.pool, user_id, "held-content")
        .await
        .unwrap();
    let source = tmp
        .path()
        .join("content/held-content/general/keep-post.typ");
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let error = crate::api::posts::delete(
        axum::extract::State(state),
        axum::Extension(crate::api::auth::AuthUser {
            id: user_id,
            username: "held-content-admin".into(),
            role: "admin".into(),
        }),
        axum::extract::Path(("held-content".into(), "general".into(), "keep-post".into())),
        headers,
    )
    .await
    .err()
    .expect("removed writer must be rejected");
    assert_eq!(error.0, StatusCode::FORBIDDEN);
    assert!(source.is_file());
    assert!(
        !tmp.path()
            .join(".trash/held-content/general/keep-post.typ")
            .exists()
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_post_trash_serializes_password_change_until_source_move_commits() {
    use std::io::Write;

    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "held-content", "public").await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-content-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(
        &state.pool,
        user_id,
        "held-content",
        "space-admin",
    )
    .await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "held-content",
        "general",
        "fifo-post",
        user_id,
        false,
        "public",
    )
    .await;
    let source = tmp
        .path()
        .join("content/held-content/general/fifo-post.typ");
    let original = std::fs::read(&source).unwrap();
    std::fs::remove_file(&source).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );

    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let writer_source = source.clone();
    let writer = std::thread::spawn(move || {
        let mut pipe = std::fs::OpenOptions::new()
            .write(true)
            .open(writer_source)
            .unwrap();
        opened_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        pipe.write_all(&original).unwrap();
    });
    let delete_state = state.clone();
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let held = tokio::spawn(async move {
        crate::api::posts::delete(
            axum::extract::State(delete_state),
            axum::Extension(crate::api::auth::AuthUser {
                id: user_id,
                username: "held-content-admin".into(),
                role: "admin".into(),
            }),
            axum::extract::Path(("held-content".into(), "general".into(), "fifo-post".into())),
            headers,
        )
        .await
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        tokio::task::spawn_blocking(move || opened_rx.recv().unwrap()),
    )
    .await
    .expect("post delete reached the source FIFO")
    .unwrap();

    let change_pool = state.pool.clone();
    let (change_started_tx, change_started_rx) = tokio::sync::oneshot::channel();
    let change = tokio::spawn(async move {
        change_started_tx.send(()).unwrap();
        sakka_db::users::update_password_by_id(&change_pool, user_id, "new")
            .await
            .unwrap();
    });
    change_started_rx.await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let change_waited_for_delete = !change.is_finished();
    release_tx.send(()).unwrap();
    let result = held.await.unwrap();
    let status = result.err().map_or(StatusCode::OK, |error| error.0);
    change.await.unwrap();
    writer.join().unwrap();
    eprintln!("post trash status: {status}; password change waited: {change_waited_for_delete}");
    assert_eq!(status, StatusCode::OK);
    assert!(change_waited_for_delete);
    assert!(!source.exists());
    assert!(
        tmp.path()
            .join(".trash/held-content/general/fifo-post.typ")
            .is_file()
    );
    let app = crate::api::router(state);
    assert_eq!(
        app.oneshot(crate::api::rbac_http_test::get_request(
            "/auth/me",
            Some(&session)
        ))
        .await
        .unwrap()
        .status(),
        StatusCode::UNAUTHORIZED
    );
}
