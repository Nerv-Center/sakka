//! A space-settings body held across removal must not publish private content.

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

struct ObservedBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: std::sync::Arc<tokio::sync::Notify>,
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

async fn held_patch_case(initial_visibility: &str, revoke_token: bool, expected: StatusCode) {
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug,name,visibility) VALUES ('proof','CTF{held_private_space}',$1)",
    ))
    .bind(initial_visibility)
    .execute(&pool)
    .await
    .unwrap();
    sakka_db::theme_assignments::set(&pool, "space.proof", "old-theme")
        .await
        .unwrap();
    std::fs::create_dir_all(temporary.path().join("themes/new-theme")).unwrap();
    let actor = sakka_db::users::create(
        &pool,
        "held-space-settings-admin",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-space-settings-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&pool, actor, "proof", "space-admin")
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, standing, "proof", "space-admin")
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-space-settings-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &session, standing, 3600)
        .await
        .unwrap();
    std::fs::write(
        temporary.path().join("sakka.toml"),
        "title = \"Held Space Settings\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(temporary.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let request = Request::builder()
        .method(Method::PATCH)
        .uri("/settings/space/proof")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("request reached body extraction");

    if revoke_token {
        let id = sakka_db::test_support::api_token_by_hash(&pool, &sakka_auth::sha256_hex(&token))
            .await
            .unwrap()
            .unwrap()
            .id;
        sakka_db::api_tokens::delete(&pool, id).await.unwrap();
    } else {
        let removal = Request::builder()
            .method(Method::DELETE)
            .uri(format!("/admin/spaces/proof/permissions/{actor}"))
            .header(header::COOKIE, format!("sakka_session={session}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(removal).await.unwrap().status(),
            StatusCode::OK
        );
    }
    let fresh = Request::builder()
        .uri("/settings/space/proof")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(fresh).await.unwrap().status(), expected);

    let patch_tail: &'static [u8] = if revoke_token {
        b"\"visibility\":\"public\",\"theme\":\"new-theme\"}"
    } else if initial_visibility == "private" {
        b"\"visibility\":\"public\"}"
    } else {
        b"\"visibility\":\"unlisted\"}"
    };
    body_tx
        .send(Ok(Bytes::from_static(patch_tail)))
        .await
        .unwrap();
    drop(body_tx);
    let response = held.await.unwrap();
    let status = response.status();
    let response_body = to_bytes(response.into_body(), 4096).await.unwrap();
    eprintln!(
        "held private-space PATCH: {status}: {}",
        String::from_utf8_lossy(&response_body)
    );
    assert_eq!(status, expected);
    assert_eq!(
        sakka_db::spaces::get(&pool, "proof")
            .await
            .unwrap()
            .unwrap()
            .visibility
            .as_str(),
        initial_visibility
    );
    assert_eq!(
        sakka_db::theme_assignments::get(&pool, "space.proof")
            .await
            .unwrap()
            .as_deref(),
        Some("old-theme")
    );
    let anonymous = Request::builder()
        .uri("/spaces/proof")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(anonymous).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    if initial_visibility == "private" {
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!String::from_utf8_lossy(&body).contains("CTF{held_private_space}"));
    }
}

#[tokio::test]
async fn removed_private_space_admin_cannot_finish_held_visibility_patch() {
    held_patch_case("private", false, StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn removed_public_space_admin_cannot_finish_held_visibility_patch() {
    held_patch_case("public", false, StatusCode::FORBIDDEN).await;
}

#[tokio::test]
async fn revoked_space_admin_token_cannot_finish_held_visibility_patch() {
    held_patch_case("private", true, StatusCode::UNAUTHORIZED).await;
}
