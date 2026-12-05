//! The home Portal editor API: instance administrators only, private drafts
//! with revision checks, script rules, previews without private spaces and
//! publication of a saved revision.
use super::*;
use axum::{body::Body, http::Request};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn app() -> (tempfile::TempDir, Arc<AppState>, String) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Test'\nbase_url='http://localhost'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let pool = sakka_db::test_support::pool().await;
    for (slug, name, visibility) in [
        ("news", "News Desk", "public"),
        ("other", "Other Desk", "public"),
        ("quiet", "Quiet Room", "unlisted"),
        ("secret", "Hidden Vault", "private"),
    ] {
        sqlx::query(sakka_db::sq(
            "INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,$3)",
        ))
        .bind(slug)
        .bind(name)
        .bind(visibility)
        .execute(&pool)
        .await
        .unwrap();
        std::fs::create_dir_all(tmp.path().join("content").join(slug).join("general")).unwrap();
    }
    let state = Arc::new(AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool).await
    });
    let (_, token) = user(&state.pool, "admin", sakka_db::users::Role::Admin).await;
    (tmp, state, token)
}

async fn user(pool: &sakka_db::Pool, name: &str, role: sakka_db::users::Role) -> (i64, String) {
    let id = sakka_db::users::create(pool, name, "unused-test-hash", role)
        .await
        .unwrap();
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, id, 604800)
        .await
        .unwrap();
    (id, token)
}

async fn call(
    state: &Arc<AppState>,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("cookie", format!("sakka_session={token}"));
    }
    let response = crate::api::router(state.clone())
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 12 * 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(json!(String::from_utf8_lossy(&bytes))),
    )
}

/// Writes a post file; `fields` are extra frontmatter lines.
fn post(tmp: &tempfile::TempDir, space: &str, slug: &str, fields: &str) {
    std::fs::write(
        tmp.path()
            .join(format!("content/{space}/general/{slug}.typ")),
        format!("---\ntitle='{slug}'\ndate='2026-01-01'\n{fields}\n---\nArticle"),
    )
    .unwrap();
}

fn text_draft(body: &str) -> Value {
    json!({"document": {"version": 3, "sections": [
        {"id": "intro", "name": "Intro", "type": "text", "body": body}
    ]}})
}

fn script_draft(script: &str, body: &str) -> Value {
    json!({"document": {"version": 3, "script": script, "script_enabled": true, "sections": [
        {"id": "intro", "name": "Intro", "type": "text", "body": body}
    ]}})
}

fn allow_custom_js(tmp: &tempfile::TempDir, allowed: bool) {
    std::fs::write(
        tmp.path().join("sakka.toml"),
        format!(
            "title='Test'\nbase_url='http://localhost'\n[security]\nallow_custom_js = {allowed}\n"
        ),
    )
    .unwrap();
}

/// Reads the stored preview a preview response's token names.
async fn preview_html(state: &Arc<AppState>, preview: &Value) -> String {
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/preview/html/{}",
                    preview["token"].as_str().unwrap()
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    String::from_utf8(
        axum::body::to_bytes(response.into_body(), 12 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap()
}

async fn finish(state: &AppState, id: &str) -> sakka_db::publications::Operation {
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        loop {
            let op = sakka_db::publications::get(&state.pool, id)
                .await
                .unwrap()
                .unwrap();
            if !matches!(op.status.as_str(), "queued" | "building") {
                return op;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("publication finishes")
}

/// The `index.html` of the active published snapshot.
fn home_html(tmp: &tempfile::TempDir) -> String {
    let snapshot = crate::publication::Snapshot::open(&tmp.path().join("public")).unwrap();
    std::fs::read_to_string(snapshot.path().join("index.html")).unwrap()
}

async fn set_sections(state: &AppState, value: &str) {
    sakka_db::settings::set(&state.pool, sakka_db::settings::HOME_SECTIONS, value)
        .await
        .unwrap();
}

#[tokio::test]
async fn home_portal_routes_refuse_anonymous_callers_and_members() {
    let (tmp, state, token) = app().await;
    let (_, member) = user(&state.pool, "member", sakka_db::users::Role::User).await;
    let routes = [
        ("GET", "/admin/home/portal/editor"),
        ("PUT", "/admin/home/portal/editor"),
        ("GET", "/admin/home/portal/catalog"),
        ("POST", "/admin/home/portal/preview"),
        ("POST", "/admin/home/portal/publish"),
        ("GET", "/admin/home/portal/publications/unknown"),
    ];
    for (method, path) in routes {
        let body = json!({"draft": text_draft("Denied"), "expected_revision": 0});
        let (status, response) = call(&state, None, method, path, body.clone()).await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}: {response}"
        );
        let (status, response) = call(&state, Some(&member), method, path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {response}");
    }
    for path in ["/admin/home/portal/editor", "/admin/home/portal/catalog"] {
        let (status, response) = call(&state, Some(&token), "GET", path, json!(null)).await;
        assert_eq!(status, StatusCode::OK, "{path}: {response}");
    }
    assert!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .is_none()
    );
    let _ = tmp;
}

#[tokio::test]
async fn home_portal_get_does_not_migrate_and_saves_use_revisions() {
    let (tmp, state, token) = app().await;
    let (status, initial) = call(
        &state,
        Some(&token),
        "GET",
        "/admin/home/portal/editor",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    assert_eq!(initial["revision"], 0);
    assert!(initial["published_revision"].is_null());
    assert!(initial["publication"].is_null());
    assert_eq!(initial["public_url"], "http://localhost/");
    assert_eq!(
        initial["draft"]["document"],
        serde_json::to_value(
            sakka_db::home_portal::legacy_document(&state.pool)
                .await
                .unwrap()
        )
        .unwrap()
    );
    assert!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .is_none()
    );

    let (status, first) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("First"), "expected_revision": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["revision"], 1);
    assert!(first["published_revision"].is_null());

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("First"), "expected_revision": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");

    let (status, second) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("Second"), "expected_revision": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["revision"], 2);

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("Stale"), "expected_revision": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": {"document": {"version": 3, "theme": "vanilla-base", "sections": [{"id": "intro", "name": "Intro", "type": "text", "body": "Themed"}]}}, "expected_revision": 2}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    assert!(
        sakka_db::home_portal::published(&state.pool)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .unwrap()
            .revision,
        2
    );
    let _ = tmp;
}

#[tokio::test]
async fn a_saved_home_draft_leaves_the_site_and_publish_rewrites_it() {
    let (tmp, state, token) = app().await;
    set_sections(
        &state,
        r#"[{"type":"text","title":"Published","body":"Published text"}]"#,
    )
    .await;
    assert!(
        sakka_db::home_portal::migrate_home_sections(&state.pool)
            .await
            .unwrap()
            .is_some()
    );
    state.build_queue.build().await.unwrap();
    let html_one = home_html(&tmp);
    assert!(html_one.contains("Published text"));

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("Draft text"), "expected_revision": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["revision"], 2);
    state.build_queue.build().await.unwrap();
    let html_two = home_html(&tmp);
    assert!(html_two.contains("Published text"));
    assert!(!html_two.contains("Draft text"));

    let (status, response) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/publish",
        json!({"expected_revision": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");

    let (status, response) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/publish",
        json!({"expected_revision": 2, "request_id": "home-publish"}),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    assert_eq!(response["revision"], 2);
    let id = response["id"].as_str().unwrap();
    let operation = finish(&state, id).await;
    assert_eq!(operation.status, "succeeded");

    let (status, publication) = call(
        &state,
        Some(&token),
        "GET",
        &format!("/admin/home/portal/publications/{id}"),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{publication}");
    assert_eq!(publication["status"], "succeeded");
    let html_three = home_html(&tmp);
    assert!(html_three.contains("Draft text"));
    assert!(!html_three.contains("Published text"));

    let (status, editor) = call(
        &state,
        Some(&token),
        "GET",
        "/admin/home/portal/editor",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{editor}");
    assert_eq!(editor["published_revision"], 2);
    assert_eq!(editor["revision"], 2);
}

#[tokio::test]
async fn home_portal_scripts_need_an_administrator_and_custom_javascript() {
    let (tmp, state, token) = app().await;
    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": script_draft("home-script", "One"), "expected_revision": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
    assert!(
        response
            .to_string()
            .contains("Only instance administrators may attach or enable scripts")
    );
    assert!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .is_none()
    );

    let (status, response) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/preview",
        json!({"draft": text_draft("Test"), "test_scripts": true}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
    assert!(response.to_string().contains(
        "Script testing requires an instance administrator and enabled custom JavaScript"
    ));

    allow_custom_js(&tmp, true);
    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": script_draft("home-script", "One"), "expected_revision": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["revision"], 1);

    let (status, response) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/preview",
        json!({"draft": text_draft("Test"), "test_scripts": true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert!(response["token"].is_string());

    allow_custom_js(&tmp, false);
    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": script_draft("home-script", "Two"), "expected_revision": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["revision"], 2);

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": script_draft("other-script", "Three"), "expected_revision": 2}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
    assert_eq!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .unwrap()
            .revision,
        2
    );
}

#[tokio::test]
async fn home_portal_preview_renders_the_draft_without_private_spaces() {
    let (tmp, state, token) = app().await;
    post(&tmp, "news", "visible", "");
    post(&tmp, "secret", "hidden", "");
    let mut document =
        serde_json::to_value(sakka_content::home_portal::default_document()).unwrap();
    document["sections"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "note", "name": "Note", "type": "text", "body": "Preview draft"}));
    let (status, body) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/preview",
        json!({"draft": {"document": document}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let html = preview_html(&state, &body).await;
    assert!(html.contains("Preview draft"));
    assert!(html.contains("id=\"home-portal\""));
    assert!(html.contains("News Desk"));
    assert!(!html.contains("Hidden Vault"));
    assert!(!html.contains("Quiet Room"));
    assert!(!html.contains("sakka-fab.js"));
    assert!(
        sakka_db::home_portal::get(&state.pool)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn home_portal_catalog_offers_listed_spaces_and_public_posts() {
    let (tmp, state, token) = app().await;
    for (space, slug, fields) in [
        ("news", "visible", ""),
        ("news", "draft", "draft=true"),
        ("news", "private", "visibility='private'"),
        ("other", "public", "byline='Writer'"),
        ("quiet", "whisper", ""),
        ("secret", "hidden", ""),
    ] {
        post(&tmp, space, slug, fields);
    }
    let (status, catalog) = call(
        &state,
        Some(&token),
        "GET",
        "/admin/home/portal/catalog",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{catalog}");
    let spaces: std::collections::BTreeSet<_> = catalog["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|space| space["slug"].as_str().unwrap())
        .collect();
    assert_eq!(spaces, std::collections::BTreeSet::from(["news", "other"]));
    let categories = catalog["categories"].as_array().unwrap();
    assert!(
        categories
            .iter()
            .all(|category| matches!(category["space"].as_str(), Some("news" | "other")))
    );
    assert!(
        categories
            .iter()
            .any(|category| category["space"] == "news")
    );
    assert!(
        categories
            .iter()
            .any(|category| category["space"] == "other")
    );
    let posts: std::collections::BTreeSet<_> = catalog["posts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|post| post["slug"].as_str().unwrap())
        .collect();
    assert_eq!(
        posts,
        std::collections::BTreeSet::from(["visible", "public"])
    );
    assert_eq!(
        catalog["bylines"],
        json!([{"space": "other", "name": "Writer"}])
    );
    assert_eq!(catalog["theme"], "vanilla-base");
    assert_eq!(catalog["name"], "Test");
    assert!(catalog["styles"].get("vanilla-base").is_some());
    assert_eq!(catalog["allow_custom_js"], false);
    assert_eq!(catalog["snippets"], json!([]));
    let posts_type = catalog["types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ty| ty["name"] == "posts")
        .unwrap();
    let allocation = posts_type["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["name"] == "allocation")
        .unwrap();
    assert_eq!(allocation["default"], "independent");
}

#[tokio::test]
async fn home_portal_publication_status_refuses_other_resources() {
    let (_tmp, state, token) = app().await;
    let space = serde_json::from_value(json!({
        "document":{"version":2,"sections":[{"id":"copy","name":"Copy","type":"text","body":"Space draft"}]}
    }))
    .unwrap();
    sakka_db::test_support::space_write(&state.pool, "news")
        .await
        .save_portal(&space, 0)
        .await
        .unwrap();
    let other = sakka_db::test_support::space_write(&state.pool, "news")
        .await
        .enqueue_portal_publication(1, "space-request")
        .await
        .unwrap()
        .unwrap();

    let (status, response) = call(
        &state,
        Some(&token),
        "GET",
        &format!("/admin/home/portal/publications/{}", other.id),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{response}");
    let (status, response) = call(
        &state,
        Some(&token),
        "GET",
        "/admin/home/portal/publications/missing",
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{response}");

    sakka_db::home_portal::migrate_home_sections(&state.pool)
        .await
        .unwrap();
    let mut writer = sakka_db::test_support::rule_writer(&state.pool).await;
    let home = writer
        .enqueue_home_portal_publication(1, "home-request")
        .await
        .unwrap()
        .unwrap();
    writer.commit().await.unwrap();
    let (status, response) = call(
        &state,
        Some(&token),
        "GET",
        &format!("/admin/home/portal/publications/{}", home.id),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["id"], home.id);
}

#[tokio::test]
async fn home_portal_publish_rejects_a_malformed_request_id() {
    let (_tmp, state, token) = app().await;
    let (status, response) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/publish",
        json!({"expected_revision": 0, "request_id": "bad id!"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");
    assert!(
        response
            .to_string()
            .contains("Invalid publication request ID"),
        "{response}"
    );
}

#[tokio::test]
async fn home_portal_preview_refuses_a_caller_who_is_no_longer_an_administrator() {
    let (_tmp, state, _admin_token) = app().await;
    let (user_id, session) = user(&state.pool, "demoted", sakka_db::users::Role::User).await;
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let body: super::preview::PreviewRequest = serde_json::from_value(json!({
        "draft": text_draft("x")
    }))
    .unwrap();
    let result = super::preview::preview(
        State(state),
        Extension(AuthUser {
            id: user_id,
            username: "demoted".into(),
            role: "admin".into(),
        }),
        headers,
        Json(body),
    )
    .await;
    assert!(result.is_err(), "preview accepted a demoted caller");
    let Err(error) = result else {
        unreachable!("checked above");
    };
    assert_eq!(error.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn home_portal_save_with_a_stale_revision_is_refused_before_the_script_check() {
    let (tmp, state, token) = app().await;
    allow_custom_js(&tmp, true);
    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({
            "draft": script_draft("home-script", "One"),
            "expected_revision": 0
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["revision"], 1);

    allow_custom_js(&tmp, false);
    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("Two"), "expected_revision": 1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["revision"], 2);

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({
            "draft": script_draft("home-script", "Three"),
            "expected_revision": 2
        }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");

    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({
            "draft": script_draft("home-script", "Three"),
            "expected_revision": 1
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
}

#[tokio::test]
async fn home_portal_preview_uses_the_homepage_theme_and_falls_back_to_the_site_theme() {
    let (tmp, state, token) = app().await;
    let marked = tmp.path().join("themes/marked");
    crate::commands::copy_dir_recursive(&tmp.path().join("themes/vanilla-base"), &marked).unwrap();
    let base = marked.join("base.html");
    let html = std::fs::read_to_string(&base).unwrap();
    std::fs::write(
        &base,
        html.replacen("<head>", "<head>\n    <!-- marked-home-theme -->", 1),
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Test'\nbase_url='http://localhost'\nhomepage_theme='marked'\n",
    )
    .unwrap();

    let (status, body) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/preview",
        json!({"draft": text_draft("Marked")}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        preview_html(&state, &body)
            .await
            .contains("marked-home-theme")
    );

    std::fs::remove_dir_all(&marked).unwrap();
    let (status, body) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/preview",
        json!({"draft": text_draft("Fallback")}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        !preview_html(&state, &body)
            .await
            .contains("marked-home-theme")
    );
}

#[tokio::test]
async fn home_portal_preview_refuses_a_draft_that_adds_a_script_without_custom_javascript() {
    let (tmp, state, token) = app().await;
    allow_custom_js(&tmp, false);
    let (status, response) = call(
        &state,
        Some(&token),
        "PUT",
        "/admin/home/portal/editor",
        json!({"draft": text_draft("Stored"), "expected_revision": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let (status, response) = call(
        &state,
        Some(&token),
        "POST",
        "/admin/home/portal/preview",
        json!({"draft": script_draft("preview-script", "Preview")}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response}");
}
