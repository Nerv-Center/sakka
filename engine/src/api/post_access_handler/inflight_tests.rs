//! Held share-link creation must retain current administrator authority.

use super::*;
use axum::{
    body::{Body, Bytes},
    http::{Request, StatusCode, header},
};
use serde_json::json;
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for ObservedBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = self.rx.poll_recv(cx);
        if matches!(next, Poll::Ready(Some(_))) {
            self.started.notify_one();
        }
        next
    }
}

/// A private post by `author` with its source file, so the reader shows it to
/// its author and the shared gate lets the author's requests through.
async fn seed_private_post(pool: &sakka_db::Pool, project_dir: &std::path::Path, author: i64) {
    sakka_db::spaces::insert(
        pool,
        &sakka_db::spaces::SpaceRow {
            slug: "example".into(),
            name: "Example".into(),
            description: None,
            theme: None,
            space_type: "blog".into(),
            layout: None,
            sections_json: None,
            cover: None,
            cover_remix_id: None,
            visibility: "public".parse().unwrap(),
            default_visibility: None,
            default_license: None,
            sort_order: 0,
            backend_name: None,
            git_remote: None,
            cover_video: None,
            card_label: None,
            accent_color: None,
            card_source: None,
            card_animation: None,
        },
    )
    .await
    .unwrap();
    sakka_db::posts::upsert(
        pool,
        &sakka_db::posts::PostRow {
            space: "example".into(),
            category: "general".into(),
            slug: "private-post".into(),
            title: "Synthetic private post".into(),
            date: "2026-10-30".into(),
            summary: None,
            draft: false,
            sticky: false,
            visibility: sakka_content::content::post_visibility::PostVisibility::Private,
            publish_at: None,
            content_type: "post".into(),
            parent_category: None,
            parent_slug: None,
            tags: "[]".into(),
            file_mtime: 1000,
            author_id: Some(author),
            license: None,
            cover: None,
        },
    )
    .await
    .unwrap();
    let category = project_dir.join("content").join("example").join("general");
    std::fs::create_dir_all(&category).unwrap();
    std::fs::write(
        category.join("private-post.typ"),
        "---\ntitle = \"Synthetic private post\"\ndate = \"2026-10-30\"\n\
         visibility = \"private\"\n---\n\nSynthetic body.\n",
    )
    .unwrap();
}

#[tokio::test]
async fn revoked_admin_session_cannot_mint_private_share_link() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "share-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    seed_private_post(&state.pool, tmp.path(), admin_id).await;
    let app = crate::api::router(state.clone());
    let payload = json!({"ttl_hours":1}).to_string().into_bytes();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let held_request = Request::builder()
        .method("POST")
        .uri("/admin/posts/example/general/private-post/share")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("share request reached body extraction");

    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({"current":"test-password-xyz", "new":"Synthetic-New-Share-Password-2814!"}),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/posts/example/general/private-post/share",
            Some(&session),
            json!({"ttl_hours":1}),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);

    tx.send(Ok(Bytes::copy_from_slice(&payload[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::post_access::get_share_nonce(&state.pool, "example", "general", "private-post",)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn current_admin_can_still_mint_share_links_the_global_token_cannot() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "share-admin-control",
        sakka_db::users::Role::Admin,
    )
    .await;
    seed_private_post(&state.pool, tmp.path(), admin_id).await;
    let app = crate::api::router(state.clone());
    let path = "/admin/posts/example/general/private-post/share";
    let personal = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            path,
            Some(&session),
            json!({"ttl_hours":1}),
        ))
        .await
        .unwrap();
    let personal_status = personal.status();
    let personal_body = axum::body::to_bytes(personal.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        personal_status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&personal_body)
    );
    // The global token acts for no account, so the admin's private post is
    // hidden from it like a missing one.
    let global = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header(header::AUTHORIZATION, "Bearer rbac-test-token")
                .extension(crate::api::local_peer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"ttl_hours":1}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(global.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn revoked_admin_session_cannot_grant_private_post_access() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "grant-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (reader_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "grant-reader",
        sakka_db::users::Role::User,
    )
    .await;
    seed_private_post(&state.pool, tmp.path(), admin_id).await;
    let app = crate::api::router(state.clone());
    let payload = json!({"user_id":reader_id}).to_string().into_bytes();
    let (tx, rx) = tokio::sync::mpsc::channel(2);
    tx.send(Ok(Bytes::copy_from_slice(&payload[..1])))
        .await
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let held_request = Request::builder()
        .method("POST")
        .uri("/admin/posts/example/general/private-post/access")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("grant reached body extraction");

    let changed = app
        .clone()
        .oneshot(crate::api::rbac_http_test::put_request(
            "/auth/password",
            Some(&session),
            json!({"current":"test-password-xyz", "new":"Synthetic-New-Grant-Password-2814!"}),
        ))
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::OK);
    let fresh = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/admin/posts/example/general/private-post/access",
            Some(&session),
            json!({"user_id":reader_id}),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), StatusCode::UNAUTHORIZED);

    tx.send(Ok(Bytes::copy_from_slice(&payload[1..])))
        .await
        .unwrap();
    drop(tx);
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::post_access::get_bit_index(&state.pool, "example", "general", "private-post",)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        sakka_db::post_access::get_user_mask(&state.pool, reader_id)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn current_admin_can_still_grant_private_post_access_the_global_token_cannot() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "grant-admin-control",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (reader_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "grant-reader-control",
        sakka_db::users::Role::User,
    )
    .await;
    seed_private_post(&state.pool, tmp.path(), admin_id).await;
    let app = crate::api::router(state.clone());
    let path = "/admin/posts/example/general/private-post/access";
    let personal = app
        .clone()
        .oneshot(crate::api::rbac_http_test::post_request(
            path,
            Some(&session),
            json!({"user_id":reader_id}),
        ))
        .await
        .unwrap();
    assert_eq!(personal.status(), StatusCode::OK);
    // The global token acts for no account, so the admin's private post is
    // hidden from it like a missing one.
    let global = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header(header::AUTHORIZATION, "Bearer rbac-test-token")
                .extension(crate::api::local_peer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"user_id":reader_id}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(global.status(), StatusCode::NOT_FOUND);
    let bit_index =
        sakka_db::post_access::get_bit_index(&state.pool, "example", "general", "private-post")
            .await
            .unwrap()
            .unwrap();
    assert!(
        sakka_db::post_access::has_access(&state.pool, reader_id, bit_index)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn revoked_admin_session_cannot_revoke_private_reader_access() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "revoke-access-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (reader_id, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "revoke-access-reader",
        sakka_db::users::Role::User,
    )
    .await;
    seed_private_post(&state.pool, tmp.path(), admin_id).await;
    let index =
        sakka_db::post_access::ensure_bit_index(&state.pool, "example", "general", "private-post")
            .await
            .unwrap();
    sakka_db::post_access::grant(&state.pool, reader_id, index)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let path = format!("/admin/posts/example/general/private-post/access/{reader_id}");
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "private-access-revoke",
        "revoke-access-admin",
    );
    let held = tokio::spawn({
        let app = app.clone();
        let path = path.clone();
        let session = session.clone();
        async move {
            app.oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(path)
                    .header(header::COOKIE, format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
        }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held access revoke must pass route admission")
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, admin_id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(
        sakka_db::post_access::has_access(&state.pool, reader_id, index)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn revoked_admin_session_cannot_revoke_private_share_links() {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (admin_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "revoke-share-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    seed_private_post(&state.pool, tmp.path(), admin_id).await;
    let nonce = sakka_db::post_access::ensure_share_nonce(
        &state.pool,
        "example",
        "general",
        "private-post",
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let path = "/admin/posts/example/general/private-post/share/revoke";
    let (started, resume) = crate::api::auth::credential_race_tests::install(
        "private-share-revoke",
        "revoke-share-admin",
    );
    let held = tokio::spawn({
        let app = app.clone();
        let session = session.clone();
        async move {
            app.oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header(header::COOKIE, format!("sakka_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
        }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("held share revoke must pass route admission")
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, admin_id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    assert_eq!(held.await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::post_access::get_share_nonce(&state.pool, "example", "general", "private-post")
            .await
            .unwrap(),
        Some(nonce)
    );
}
