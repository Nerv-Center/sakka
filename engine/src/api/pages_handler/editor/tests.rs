use super::*;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use tower::ServiceExt;

async fn app() -> (tempfile::TempDir, Arc<AppState>, String) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let pool = sakka_db::init_in_memory().await.unwrap();
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let hash = crate::api::auth::hash_password("password123").unwrap();
    let id = sakka_db::users::create(&state.pool, "admin1", &hash, sakka_db::users::Role::Admin)
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, id, 604800)
        .await
        .unwrap();
    (tmp, state, token)
}

fn request(method: &str, uri: &str, token: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("cookie", format!("sakka_session={token}"))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn editor_save_is_private_and_stale_requests_fail() {
    let (_tmp, state, token) = app().await;
    let app = crate::api::router(state.clone());
    let response = app
        .clone()
        .oneshot(request(
            "POST",
            "/admin/pages",
            &token,
            serde_json::json!({"slug":"game","title":"Game","template":"game-release"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .clone()
        .oneshot(request(
            "GET",
            "/admin/pages/game/editor",
            &token,
            serde_json::Value::Null,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let state_json = json(response).await;
    let mut draft = state_json["draft"].clone();
    draft["title"] = "Draft title".into();
    draft["in_nav"] = true.into();
    let save = serde_json::json!({"draft":draft,"expected_revision":0});
    let response = app
        .clone()
        .oneshot(request(
            "PUT",
            "/admin/pages/game/editor",
            &token,
            save.clone(),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["revision"], 1);
    assert!(
        sakka_db::pages::list_full(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
    let response = app
        .clone()
        .oneshot(request("PUT", "/admin/pages/game/editor", &token, save))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let response = app
        .clone()
        .oneshot(request(
            "POST",
            "/admin/pages/game/publish",
            &token,
            serde_json::json!({"expected_revision":0}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let response = app.clone().oneshot(request("PUT","/admin/pages/game",&token,serde_json::json!({"title":"Bypass","mode":"block","body":[],"layout":"default","in_nav":true}))).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn invalid_css_and_new_scripts_cannot_bypass_save_or_preview() {
    let (_tmp, state, token) = app().await;
    sakka_db::page_drafts::create(
        &state.pool,
        "game",
        &initial_draft("Game", "blank-sections"),
        "blank-sections",
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let mut draft = initial_draft("Game", "blank-sections");
    draft.document.css = "& + body {color:red}".into();
    for (method, path, body) in [
        (
            "PUT",
            "/admin/pages/game/editor",
            serde_json::json!({"draft":draft,"expected_revision":0}),
        ),
        (
            "POST",
            "/admin/pages/game/preview",
            serde_json::json!({"draft":draft}),
        ),
    ] {
        let response = app
            .clone()
            .oneshot(request(method, path, &token, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    let mut draft = initial_draft("Game", "blank-sections");
    draft.document.script = Some("script1".into());
    draft.document.script_enabled = true;
    let response = app
        .oneshot(request(
            "PUT",
            "/admin/pages/game/editor",
            &token,
            serde_json::json!({"draft":draft,"expected_revision":0}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        sakka_db::page_drafts::get(&state.pool, "game")
            .await
            .unwrap()
            .unwrap()
            .revision,
        0
    );
}

#[tokio::test]
async fn editor_routes_are_admin_only() {
    let (_tmp, state, _token) = app().await;
    let app = crate::api::router(state);
    for (method, path) in [
        ("GET", "/admin/pages/editor/catalog"),
        ("GET", "/admin/pages/game/editor"),
        ("PUT", "/admin/pages/game/editor"),
        ("POST", "/admin/pages/game/publish"),
        ("POST", "/admin/pages/game/preview"),
    ] {
        let response = app
            .clone()
            .oneshot(request(method, path, "", serde_json::json!({})))
            .await
            .unwrap();
        assert!(
            matches!(
                response.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            ),
            "{path}: {}",
            response.status()
        );
    }
}

#[tokio::test]
async fn failed_publish_restores_snapshot_and_retains_draft() {
    // No themes are installed, so the actual atomic build fails after the
    // candidate was promoted. The current published snapshot must be restored.
    let (_tmp, state, token) = app().await;
    sakka_db::page_drafts::create(
        &state.pool,
        "game",
        &initial_draft("Draft", "blank-sections"),
        "blank-sections",
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let response = app
        .oneshot(request(
            "POST",
            "/admin/pages/game/publish",
            &token,
            serde_json::json!({"expected_revision":0}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let current = sakka_db::page_drafts::get(&state.pool, "game")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(current.draft.title, "Draft");
    assert_eq!(current.revision, 0);
    assert_eq!(current.published_revision, None);
    assert!(
        sakka_db::pages::list_full(&state.pool)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn publish_response_keeps_its_revision_when_another_tab_saves_during_build() {
    let (tmp, state, token) = app().await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    // The bounded hook marks the actual renderer boundary, after its DB inputs
    // were loaded. It gives the other tab time to save without synthetic mocks.
    #[cfg(windows)]
    let hook = "powershell -NoProfile -Command \"Set-Content -LiteralPath publish-started -Value 1; Start-Sleep -Seconds 1\"";
    #[cfg(not(windows))]
    let hook = "touch publish-started; sleep 1";
    std::fs::write(
        tmp.path().join("sakka.toml"),
        format!(
            "title = \"Test\"\nbase_url = \"http://localhost\"\n[hooks]\npre_build = [{}]\n",
            toml::Value::String(hook.into())
        ),
    )
    .unwrap();
    sakka_db::page_drafts::create(
        &state.pool,
        "game",
        &initial_draft("Published title", "blank-sections"),
        "blank-sections",
    )
    .await
    .unwrap();
    let app = crate::api::router(state.clone());
    let publication = tokio::spawn(async move {
        app.oneshot(request(
            "POST",
            "/admin/pages/game/publish",
            &token,
            serde_json::json!({"expected_revision":0}),
        ))
        .await
        .unwrap()
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !tmp.path().join("publish-started").exists() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("build reaches pre-build hook");
    sakka_db::page_drafts::save_state(
        &state.pool,
        "game",
        &initial_draft("Other tab", "blank-sections"),
        0,
    )
    .await
    .unwrap()
    .unwrap();
    let response = publication.await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let result = json(response).await;
    assert_eq!(result["revision"], 0);
    assert_eq!(result["published_revision"], 0);
    assert_eq!(result["draft"]["title"], "Published title");
    assert_eq!(
        sakka_db::page_drafts::get(&state.pool, "game")
            .await
            .unwrap()
            .unwrap()
            .revision,
        1
    );
    assert!(
        sakka_db::page_drafts::save_state(
            &state.pool,
            "game",
            &initial_draft("Old tab overwrite", "blank-sections"),
            0
        )
        .await
        .unwrap()
        .is_none()
    );
    assert_eq!(
        sakka_db::pages::list_full(&state.pool).await.unwrap()[0].title,
        "Published title"
    );
}
