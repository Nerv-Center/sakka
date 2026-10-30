//! Router proof for a theme file PUT completed after operator demotion.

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

#[tokio::test]
async fn held_theme_file_put_cannot_write_after_operator_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("themes/flag-theme");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    let planted = theme.join("static/ctf-operator.txt");
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-theme-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-theme-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&pool, actor).await.unwrap();
    sakka_db::operators::grant(&pool, standing).await.unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-theme-token",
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
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held = Request::builder()
        .method(Method::PUT)
        .uri("/themes/flag-theme/files/static/ctf-operator.txt")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }))
        .unwrap();
    let in_flight = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held).await.unwrap() }
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), started.notified())
        .await
        .expect("theme file request reached body extraction");

    let demote = Request::builder()
        .method(Method::PATCH)
        .uri(format!("/admin/users/{actor}/role"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(r#"{"role":"user"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(demote).await.unwrap().status(),
        StatusCode::OK
    );
    let current = sakka_db::users::find_by_id(&pool, actor)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(current.role, "user");
    assert!(
        sakka_db::api_tokens::find_by_hash(&pool, &sakka_auth::sha256_hex(&token))
            .await
            .unwrap()
            .is_none(),
        "demotion revoked the presented token before body completion"
    );

    body_tx
        .send(Ok(Bytes::from_static(
            b"\"content\":\"CTF{inflight_operator_theme_write}\"}",
        )))
        .await
        .unwrap();
    drop(body_tx);
    let held_response = in_flight.await.unwrap();
    let held_status = held_response.status();
    let held_body = to_bytes(held_response.into_body(), 4096).await.unwrap();
    assert!(
        matches!(
            held_status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ),
        "held theme write returned {held_status} with {} and planted: {:?}",
        String::from_utf8_lossy(&held_body),
        std::fs::read_to_string(&planted)
    );
    assert!(!planted.exists(), "demoted actor planted a theme file");

    let fresh = Request::builder()
        .uri("/themes/flag-theme/files")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(fresh).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn theme_file_write_requires_current_operator_grant() {
    use axum::extract::{Path, State};
    use axum::{Extension, Json};

    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("themes/flag-theme");
    std::fs::create_dir_all(&theme).unwrap();
    let file = theme.join("operator.txt");
    let pool = sakka_db::test_support::pool().await;
    let id = sakka_db::users::create(
        &pool,
        "theme-current-operator",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&pool, id).await.unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        id,
        "theme-current-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let user = crate::api::auth::AuthUser {
        id,
        username: "theme-current-operator".into(),
        role: "admin".into(),
    };

    let _ = super::update_file(
        headers.clone(),
        State(state.clone()),
        Extension(user.clone()),
        Path(("flag-theme".into(), "operator.txt".into())),
        Json(super::UpdateFilePayload {
            content: "before revocation".into(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before revocation");

    assert!(sakka_db::operators::revoke(&pool, id).await.unwrap());
    let error = super::update_file(
        headers,
        State(state),
        Extension(user),
        Path(("flag-theme".into(), "operator.txt".into())),
        Json(super::UpdateFilePayload {
            content: "after revocation".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), StatusCode::FORBIDDEN);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before revocation");
}

async fn held_theme_create_after_revocation(password: bool, copy_settings: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let source = tmp.path().join("themes/base-theme");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("theme.toml"), "name = 'Base theme'\n").unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    if copy_settings {
        sakka_db::theme_configs::set(
            &state.pool,
            "base-theme",
            "default",
            "synthetic",
            &serde_json::json!({"marker":"CTF{theme_settings_after_password_revocation}"}),
        )
        .await
        .unwrap();
    }
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-theme-create-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());

    let body = serde_json::to_vec(&serde_json::json!({
        "name":"ctf-theme-after-revocation",
        "from":"base-theme",
        "copy_settings":copy_settings
    }))
    .unwrap();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(Method::POST)
        .uri("/themes")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }))
        .unwrap();
    let in_flight = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(std::time::Duration::from_secs(3), started.notified())
        .await
        .expect("theme create reached JSON extraction");

    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current":"test-password-xyz",
                    "new":"Synthetic-New-Theme-Password-2855!"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(changed.status(), StatusCode::OK);
    } else {
        assert!(
            sakka_db::operators::revoke(&state.pool, user_id)
                .await
                .unwrap()
        );
    }
    let expected = if password {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::FORBIDDEN
    };
    let fresh = app
        .oneshot(crate::api::rbac_http_test::post_request(
            "/themes",
            Some(&session),
            serde_json::json!({"name":"fresh-denied","from":"base-theme"}),
        ))
        .await
        .unwrap();
    assert_eq!(fresh.status(), expected);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[1..])))
        .await
        .unwrap();
    drop(body_tx);
    assert_eq!(in_flight.await.unwrap().status(), expected);
    assert!(
        !tmp.path()
            .join("themes/ctf-theme-after-revocation")
            .exists()
    );
    assert!(
        sakka_db::theme_configs::get(
            &state.pool,
            "ctf-theme-after-revocation",
            "default",
            "synthetic"
        )
        .await
        .unwrap()
        .is_none()
    );
}

#[tokio::test]
async fn held_theme_create_cannot_finish_after_password_change() {
    held_theme_create_after_revocation(true, true).await;
}

#[tokio::test]
async fn held_theme_create_cannot_finish_after_operator_removal() {
    held_theme_create_after_revocation(false, false).await;
}

#[tokio::test]
async fn current_operator_can_create_theme() {
    let tmp = tempfile::TempDir::new().unwrap();
    let source = tmp.path().join("themes/base-theme");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("theme.toml"), "name = 'Base theme'\n").unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    sakka_db::theme_configs::set(
        &state.pool,
        "base-theme",
        "default",
        "synthetic",
        &serde_json::json!({"marker":"copied"}),
    )
    .await
    .unwrap();
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "current-theme-create-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let created = crate::api::router(state.clone())
        .oneshot(crate::api::rbac_http_test::post_request(
            "/themes",
            Some(&session),
            serde_json::json!({
                "name":"current-theme","from":"base-theme","copy_settings":true
            }),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    assert!(tmp.path().join("themes/current-theme/theme.toml").is_file());
    assert_eq!(
        sakka_db::theme_configs::get(&state.pool, "current-theme", "default", "synthetic")
            .await
            .unwrap(),
        Some(serde_json::json!({"marker":"copied"}))
    );
}
