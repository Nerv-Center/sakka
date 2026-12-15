//! Router proofs for theme writes held across credential or operator revocation.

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
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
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
        sakka_db::test_support::api_token_by_hash(&pool, &sakka_auth::sha256_hex(&token))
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
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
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

async fn held_theme_setting_after_revocation(
    route: &str,
    key: &str,
    before: serde_json::Value,
    change: serde_json::Value,
    password: bool,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    sakka_db::theme_configs::set(&state.pool, "vanilla-base", "default", key, &before)
        .await
        .unwrap();
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-theme-setting-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let body = serde_json::to_vec(&change).unwrap();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(Method::PUT)
        .uri(route)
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
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("theme setting write reached JSON extraction");

    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current":"test-password-xyz",
                    "new":"Synthetic-New-Theme-Setting-Password-2856!"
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
        .oneshot(crate::api::rbac_http_test::put_request(
            route,
            Some(&session),
            change,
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
    assert_eq!(
        sakka_db::theme_configs::get(&state.pool, "vanilla-base", "default", key)
            .await
            .unwrap(),
        Some(before)
    );
}

#[tokio::test]
async fn held_theme_tokens_cannot_write_after_password_change() {
    held_theme_setting_after_revocation(
        "/themes/vanilla-base/tokens?scope=default",
        "tokens",
        serde_json::json!({"ornament.glyph":"before"}),
        serde_json::json!({"light":{"ornament.glyph":"after"},"dark":{}}),
        true,
    )
    .await;
}

#[tokio::test]
async fn held_theme_tokens_cannot_write_after_operator_removal() {
    held_theme_setting_after_revocation(
        "/themes/vanilla-base/tokens?scope=default",
        "tokens",
        serde_json::json!({"ornament.glyph":"before"}),
        serde_json::json!({"light":{"ornament.glyph":"after"},"dark":{}}),
        false,
    )
    .await;
}

#[tokio::test]
async fn held_theme_structure_cannot_write_after_password_change() {
    held_theme_setting_after_revocation(
        "/themes/vanilla-base/structure?scope=default",
        "structure",
        serde_json::json!({"density":"comfy"}),
        serde_json::json!({"density":"compact"}),
        true,
    )
    .await;
}

#[tokio::test]
async fn held_theme_structure_cannot_write_after_operator_removal() {
    held_theme_setting_after_revocation(
        "/themes/vanilla-base/structure?scope=default",
        "structure",
        serde_json::json!({"density":"comfy"}),
        serde_json::json!({"density":"compact"}),
        false,
    )
    .await;
}

#[tokio::test]
async fn current_operator_can_update_theme_tokens_and_structure() {
    let tmp = tempfile::TempDir::new().unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "current-theme-settings-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    for (route, body, key, expected) in [
        (
            "/themes/vanilla-base/tokens?scope=default",
            serde_json::json!({"light":{"ornament.glyph":"current"},"dark":{}}),
            "tokens",
            serde_json::json!({"ornament.glyph":"current"}),
        ),
        (
            "/themes/vanilla-base/structure?scope=default",
            serde_json::json!({"density":"compact"}),
            "structure",
            serde_json::json!({"density":"compact"}),
        ),
    ] {
        let response = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                route,
                Some(&session),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{route}");
        assert_eq!(
            sakka_db::theme_configs::get(&state.pool, "vanilla-base", "default", key)
                .await
                .unwrap(),
            Some(expected),
            "{route}"
        );
    }
}

async fn held_theme_style_after_revocation(style_kind: &str, password: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("themes/style-theme");
    std::fs::create_dir_all(theme.join("static")).unwrap();
    let manifest = theme.join("theme.toml");
    let stylesheet = theme.join("static/style.css");
    std::fs::write(&manifest, "name = 'Style theme'\n").unwrap();
    std::fs::write(&stylesheet, "/* base */\n").unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-theme-style-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let (style_key, source, css) = if style_kind == "cards" {
        (
            "ctf-card",
            "name",
            ".space-card--ctf-card { color: red; } /* CTF{theme_card_after_password_revocation} */",
        )
    } else {
        (
            "ctf-section",
            "title",
            ".section--ctf-section { color: red; } /* CTF{theme_section_after_password_revocation} */",
        )
    };
    let route = format!("/themes/style-theme/{style_kind}/{style_key}");
    let payload = serde_json::json!({
        "spec": {"style": style_key, "slots": [{"region": "title", "source": source}]},
        "css": css
    });
    let body = serde_json::to_vec(&payload).unwrap();
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    let request = Request::builder()
        .method(Method::PUT)
        .uri(route.as_str())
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
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("style write reached JSON extraction");

    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current":"test-password-xyz",
                    "new":"Synthetic-New-Style-Password-2857!"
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
        .oneshot(crate::api::rbac_http_test::put_request(
            &route,
            Some(&session),
            payload,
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
    assert_eq!(
        std::fs::read_to_string(manifest).unwrap(),
        "name = 'Style theme'\n"
    );
    assert_eq!(std::fs::read_to_string(stylesheet).unwrap(), "/* base */\n");
}

#[tokio::test]
async fn held_card_style_cannot_write_after_password_change() {
    held_theme_style_after_revocation("cards", true).await;
}

#[tokio::test]
async fn held_card_style_cannot_write_after_operator_removal() {
    held_theme_style_after_revocation("cards", false).await;
}

#[tokio::test]
async fn held_section_style_cannot_write_after_password_change() {
    held_theme_style_after_revocation("sections", true).await;
}

#[tokio::test]
async fn held_section_style_cannot_write_after_operator_removal() {
    held_theme_style_after_revocation("sections", false).await;
}

fn synthetic_font_upload() -> Vec<u8> {
    let marker = b"CTF{theme_font_after_password_revocation}";
    let mut font = vec![0; 48];
    font[..4].copy_from_slice(b"wOF2");
    font[4..8].copy_from_slice(b"\0\x01\0\0");
    font[12..14].copy_from_slice(&1u16.to_be_bytes());
    font.extend_from_slice(marker);
    let len = font.len() as u32;
    font[8..12].copy_from_slice(&len.to_be_bytes());
    let mut body = b"--sakka-ctf-font-boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ctf_font_after_revocation.woff2\"\r\nContent-Type: font/woff2\r\n\r\n".to_vec();
    body.extend_from_slice(&font);
    body.extend_from_slice(b"\r\n--sakka-ctf-font-boundary--\r\n");
    body
}

async fn held_font_upload_after_revocation(password: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("themes/font-theme");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "name = 'Font theme'\n").unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "held-font-upload-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let body = synthetic_font_upload();
    let request = |payload: Body| {
        Request::builder()
            .method(Method::POST)
            .uri("/themes/font-theme/fonts")
            .header(
                header::CONTENT_TYPE,
                "multipart/form-data; boundary=sakka-ctf-font-boundary",
            )
            .header(header::COOKIE, format!("sakka_session={session}"))
            .body(payload)
            .unwrap()
    };
    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    body_tx
        .send(Ok(Bytes::copy_from_slice(&body[..1])))
        .await
        .unwrap();
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    let in_flight = tokio::spawn({
        let app = app.clone();
        let held = request(Body::from_stream(ObservedBody {
            rx: body_rx,
            started: started.clone(),
        }));
        async move { app.oneshot(held).await.unwrap() }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started.notified())
        .await
        .expect("font upload reached multipart extraction");

    if password {
        let changed = app
            .clone()
            .oneshot(crate::api::rbac_http_test::put_request(
                "/auth/password",
                Some(&session),
                serde_json::json!({
                    "current":"test-password-xyz",
                    "new":"Synthetic-New-Font-Password-2858!"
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
        .oneshot(request(Body::from(body.clone())))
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
        !theme
            .join("static/fonts/ctf_font_after_revocation.woff2")
            .exists()
    );
}

#[tokio::test]
async fn held_font_upload_cannot_write_after_password_change() {
    held_font_upload_after_revocation(true).await;
}

#[tokio::test]
async fn held_font_upload_cannot_write_after_operator_removal() {
    held_font_upload_after_revocation(false).await;
}

#[tokio::test]
async fn current_operator_can_upload_font() {
    let tmp = tempfile::TempDir::new().unwrap();
    let theme = tmp.path().join("themes/font-theme");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::write(theme.join("theme.toml"), "name = 'Font theme'\n").unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "current-font-upload-operator",
        sakka_db::users::Role::Admin,
    )
    .await;
    sakka_db::operators::grant(&state.pool, user_id)
        .await
        .unwrap();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/themes/font-theme/fonts")
        .header(
            header::CONTENT_TYPE,
            "multipart/form-data; boundary=sakka-ctf-font-boundary",
        )
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(synthetic_font_upload()))
        .unwrap();
    let response = crate::api::router(state).oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let stored = std::fs::read(theme.join("static/fonts/ctf_font_after_revocation.woff2")).unwrap();
    assert!(
        stored
            .windows(b"CTF{theme_font_after_password_revocation}".len())
            .any(|bytes| bytes == b"CTF{theme_font_after_password_revocation}")
    );
}
