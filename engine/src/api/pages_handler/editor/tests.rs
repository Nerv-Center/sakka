use super::*;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use tower::ServiceExt;
mod sidebars;

#[tokio::test]
async fn publish_acknowledges_request_while_another_build_holds_writer() {
    let (tmp, state, token) = app().await;
    sakka_db::page_drafts::create(
        &state.pool,
        "queued-page",
        &initial_draft("Queued page", "blank-sections"),
        "blank-sections",
    )
    .await
    .unwrap();
    let generation =
        crate::publication::BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    let app = crate::api::router(state.clone()).layer(
        tower_http::timeout::TimeoutLayer::with_status_code(
            StatusCode::GATEWAY_TIMEOUT,
            std::time::Duration::from_secs(1),
        ),
    );
    let response = app
        .oneshot(request(
            "POST",
            "/admin/pages/queued-page/publish",
            &token,
            serde_json::json!({"expected_revision": 0}),
        ))
        .await
        .unwrap();
    // Release before asserting so even a failed assertion cannot strand the
    // detached publisher behind this test's cross-process writer lock.
    drop(generation);
    assert_eq!(
        response.status(),
        StatusCode::ACCEPTED,
        "publication must acknowledge before the build finishes, not return 504"
    );
}

async fn app() -> (tempfile::TempDir, Arc<AppState>, String) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let hash = crate::api::auth::hash_password("password123").unwrap();
    let id = sakka_db::users::create(&state.pool, "admin1", &hash, sakka_db::users::Role::Admin)
        .await
        .unwrap();
    sakka_db::operators::grant(&state.pool, id).await.unwrap();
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

async fn queue_clock(state: &AppState) -> i64 {
    sqlx::query_scalar("SELECT last_created_at FROM publication_queue_state WHERE id=1")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

/// A write that takes the publication queue moves its clock. The next build
/// shows a block page as it is saved, but a section page only once published.
#[tokio::test]
async fn only_page_writes_that_change_the_site_take_the_publication_queue() {
    let (_tmp, state, token) = app().await;
    let app = crate::api::router(state.clone());
    let draft = initial_draft("Sections", "blank-sections");
    for (method, uri, body, takes_queue) in [
        (
            "POST",
            "/admin/pages",
            serde_json::json!({"slug":"sections","title":"Sections","template":"blank-sections"}),
            false,
        ),
        (
            "PUT",
            "/admin/pages/sections/editor",
            serde_json::json!({"draft":draft,"expected_revision":0}),
            false,
        ),
        (
            "POST",
            "/admin/pages",
            serde_json::json!({"slug":"block","title":"Block","template":"blank-block"}),
            true,
        ),
        (
            "PUT",
            "/admin/pages/block",
            serde_json::json!({
                "title":"Block","mode":"block","body":[],"layout":"default","in_nav":true
            }),
            true,
        ),
    ] {
        let before = queue_clock(&state).await;
        let response = app
            .clone()
            .oneshot(request(method, uri, &token, body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{method} {uri}");
        assert_eq!(
            queue_clock(&state).await != before,
            takes_queue,
            "{method} {uri}"
        );
    }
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
async fn nested_scripts_cannot_bypass_save_or_preview_policy() {
    let (_tmp, state, token) = app().await;
    let empty = initial_draft("Game", "blank-sections");
    sakka_db::page_drafts::create(&state.pool, "game", &empty, "blank-sections")
        .await
        .unwrap();
    let app = crate::api::router(state.clone());
    let mut draft = empty;
    draft.document.sections = serde_json::from_value(serde_json::json!([
        {"id":"tabs","name":"Tabs","type":"tabs","tabs":[{"id":"first","label":"First","sections":[
            {"id":"child","name":"Child","type":"text","script":"new-script","script_enabled":true}
        ]}]}
    ]))
    .unwrap();
    for (method, path) in [
        ("PUT", "/admin/pages/game/editor"),
        ("POST", "/admin/pages/game/preview"),
    ] {
        let response = app
            .clone()
            .oneshot(request(
                method,
                path,
                &token,
                serde_json::json!({"draft":draft,"expected_revision":0}),
            ))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "{method} must inspect nested script attachments"
        );
    }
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
        ("GET", "/admin/publications/missing"),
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
async fn failed_publish_retains_snapshot_and_draft() {
    // No themes are installed, so the real build fails. The request is still
    // accepted promptly and its terminal result must preserve public state.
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
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let operation = json(response).await;
    let finished = finish_publication(&state, operation["id"].as_str().unwrap()).await;
    assert_eq!(finished.status, "failed");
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
    // Hold the real renderer boundary until the other tab has saved. A fixed
    // sleep can finish before that write and depends on shell startup latency.
    let hook = format!(
        "\"{}\" --build-hook publish-started publish-release",
        crate::compiler_process::tests::support::probe_path().display()
    );
    std::fs::write(
        tmp.path().join("sakka.toml"),
        format!(
            "title = \"Test\"\nbase_url = \"http://localhost\"\n[hooks]\npre_build = [{}]\n",
            toml::Value::String(hook)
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
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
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
    std::fs::write(tmp.path().join("publish-release"), "release").unwrap();
    let response = publication.await.unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let result = json(response).await;
    assert_eq!(result["revision"], 0);
    let finished = finish_publication(&state, result["id"].as_str().unwrap()).await;
    assert_eq!(finished.status, "succeeded");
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

async fn finish_publication(state: &AppState, id: &str) -> sakka_db::publications::Operation {
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
        loop {
            let op = sakka_db::publications::get(&state.pool, id)
                .await
                .unwrap()
                .unwrap();
            if !matches!(op.status.as_str(), "queued" | "building") {
                return op;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("publication finishes")
}
