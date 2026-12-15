//! Router regression for an import body completed after administrator demotion.

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

struct HeldBody {
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
    started: std::sync::Arc<tokio::sync::Notify>,
}

impl tokio_stream::Stream for HeldBody {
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
async fn held_import_cannot_change_kv_or_toml_after_admin_demotion() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    let actor = sakka_db::users::create(
        &pool,
        "held-import-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "standing-import-admin",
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
        "held-import-token",
        &sakka_auth::sha256_hex(&token),
        "user",
        None,
    )
    .await
    .unwrap();
    let standing_session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &standing_session, standing, 3600)
        .await
        .unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Import Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = std::sync::Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("separate-global-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let app = crate::api::router(state.clone());

    let (body_tx, body_rx) = tokio::sync::mpsc::channel(2);
    let started = std::sync::Arc::new(tokio::sync::Notify::new());
    body_tx.send(Ok(Bytes::from_static(b"{"))).await.unwrap();
    let held = Request::builder()
        .method(Method::POST)
        .uri("/admin/settings/import")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from_stream(HeldBody {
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
        .expect("import request reached body extraction");

    let demote = Request::builder()
        .method(Method::PATCH)
        .uri(format!("/admin/users/{actor}/role"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={standing_session}"))
        .body(Body::from(r#"{"role":"user"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(demote).await.unwrap().status(),
        StatusCode::OK
    );
    assert!(
        sakka_db::test_support::api_token_by_hash(&pool, &sakka_auth::sha256_hex(&token))
            .await
            .unwrap()
            .is_none()
    );
    body_tx
        .send(Ok(Bytes::from_static(
            br#""version":2,"settings":{"registration_open":"true"},"infra":{"base_url":"https://planted.example"},"extra":{}}"#,
        )))
        .await
        .unwrap();
    drop(body_tx);

    let response = in_flight.await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    eprintln!(
        "held settings import: {status}: {}",
        String::from_utf8_lossy(&body)
    );
    assert!(matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ));
    assert!(!sakka_db::settings::registration_open(&pool).await.unwrap());
    assert_eq!(
        sakka_content::config::SiteConfig::load(&state.project_dir)
            .unwrap()
            .base_url,
        "http://localhost"
    );
}

#[tokio::test]
async fn rejected_import_never_writes_a_valid_kv_or_toml_sibling() {
    use super::tests_support::{admin_auth, admin_state, import_headers};
    use std::collections::HashMap;

    let tmp = tempfile::TempDir::new().unwrap();
    let state = admin_state(tmp.path()).await;
    for settings in [
        HashMap::from([
            ("registration_open".to_string(), "true".to_string()),
            (
                "security.abuseipdb_key".to_string(),
                "CTF{imported-secret}".to_string(),
            ),
        ]),
        HashMap::from([("registration_open".to_string(), "not-a-boolean".to_string())]),
    ] {
        let error = super::import_settings(
            import_headers(&state).await,
            axum::extract::State(state.clone()),
            axum::Extension(admin_auth()),
            axum::Json(super::SettingsImport {
                version: 2,
                settings,
                infra: HashMap::from([(
                    "base_url".to_string(),
                    "https://planted.example".to_string(),
                )]),
                extra: HashMap::new(),
                home: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.status(), StatusCode::BAD_REQUEST);
        assert!(
            !sakka_db::settings::registration_open(&state.pool)
                .await
                .unwrap()
        );
        assert_eq!(
            sakka_content::config::SiteConfig::load(&state.project_dir)
                .unwrap()
                .base_url,
            "http://localhost"
        );
        assert!(
            sakka_db::settings::get(&state.pool, "security.abuseipdb_key")
                .await
                .unwrap()
                .is_none()
        );
    }
}
