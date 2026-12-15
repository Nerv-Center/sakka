//! Router proof for a settings body completed after administrator demotion.

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

async fn direct_admin(
    operator: bool,
) -> (
    tempfile::TempDir,
    std::sync::Arc<crate::serve::AppState>,
    crate::api::auth::AuthUser,
    axum::http::HeaderMap,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let id = sakka_db::users::create(
        &pool,
        "direct-settings-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::users::create(
        &pool,
        "standing-settings-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    if operator {
        sakka_db::operators::grant(&pool, id).await.unwrap();
    }
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        id,
        "direct-settings-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let user = crate::api::auth::AuthUser {
        id,
        username: "direct-settings-admin".into(),
        role: "admin".into(),
    };
    (tmp, state, user, headers)
}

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
async fn held_settings_patch_cannot_reopen_registration_after_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-settings-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-settings-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-settings-token",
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
        tmp.path().join("sakka.toml"),
        "title = \"Held Settings Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state);

    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held = Request::builder()
        .method(Method::PATCH)
        .uri("/settings/instance")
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
        .expect("settings request reached body extraction");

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
        "demotion must revoke the presented token before the held body completes"
    );
    body_tx
        .send(Ok(Bytes::from_static(b"\"registration_open\":true}")))
        .await
        .unwrap();
    drop(body_tx);

    let response = in_flight.await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    eprintln!(
        "held settings PATCH: {status}: {}",
        String::from_utf8_lossy(&body)
    );
    assert!(matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ));
    assert!(!sakka_db::settings::registration_open(&pool).await.unwrap());

    let registration = Request::builder()
        .method(Method::POST)
        .uri("/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"username":"ctf-held-settings","password":"Synthetic-Password-81264!"}"#,
        ))
        .unwrap();
    assert_ne!(
        app.oneshot(registration).await.unwrap().status(),
        StatusCode::OK,
        "held settings write must not permit a planted account"
    );
}

#[tokio::test]
async fn revoked_administrator_cannot_put_or_delete_instance_secrets() {
    let (_tmp, state, user, headers) = direct_admin(true).await;
    sakka_db::settings::set(&state.pool, "security.abuseipdb_key", "unchanged-secret")
        .await
        .unwrap();
    assert!(
        sakka_db::users::update_role(&state.pool, user.id, sakka_db::users::Role::User)
            .await
            .unwrap()
    );

    let put = super::put_instance_secret(
        headers.clone(),
        axum::extract::State(state.clone()),
        axum::Extension(user.clone()),
        axum::extract::Path("security.abuseipdb_key".to_string()),
        axum::Json(super::SecretBody {
            value: "planted-secret".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(put.status(), StatusCode::UNAUTHORIZED);
    let delete = super::delete_instance_secret(
        headers,
        axum::extract::State(state.clone()),
        axum::Extension(user),
        axum::extract::Path("security.abuseipdb_key".to_string()),
    )
    .await
    .unwrap_err();
    assert_eq!(delete.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
            .await
            .unwrap()
            .as_deref(),
        Some("unchanged-secret")
    );
}

#[tokio::test]
async fn operator_removal_denies_instance_patch_and_failed_toml_save_rolls_back_kv() {
    let (tmp, state, user, headers) = direct_admin(true).await;
    let patch = serde_json::Map::from_iter([(
        "base_url".to_string(),
        serde_json::json!("https://denied.example"),
    )]);
    assert!(
        sakka_db::operators::revoke(&state.pool, user.id)
            .await
            .unwrap()
    );
    let denied = super::patch_instance_settings(
        headers.clone(),
        axum::extract::State(state.clone()),
        axum::Extension(user.clone()),
        axum::Json(patch),
    )
    .await
    .unwrap_err();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        sakka_content::config::SiteConfig::load(&state.project_dir)
            .unwrap()
            .base_url,
        "http://localhost"
    );

    sakka_db::operators::grant(&state.pool, user.id)
        .await
        .unwrap();
    std::fs::remove_file(tmp.path().join("sakka.toml")).unwrap();
    std::fs::create_dir(tmp.path().join("sakka.toml")).unwrap();
    let mixed = serde_json::Map::from_iter([
        ("registration_open".to_string(), serde_json::json!(true)),
        (
            "base_url".to_string(),
            serde_json::json!("https://example.test"),
        ),
    ]);
    let failed = super::patch_instance_settings(
        headers,
        axum::extract::State(state.clone()),
        axum::Extension(user),
        axum::Json(mixed),
    )
    .await
    .unwrap_err();
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        !sakka_db::settings::registration_open(&state.pool)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn empty_instance_patch_preserves_its_existing_success_behavior() {
    let (_tmp, state, user, headers) = direct_admin(false).await;
    let response = super::patch_instance_settings(
        headers,
        axum::extract::State(state.clone()),
        axum::Extension(user),
        axum::Json(serde_json::Map::new()),
    )
    .await
    .unwrap();
    assert_eq!(
        response.0.settings.values["registration_open"],
        serde_json::json!(false)
    );
}
