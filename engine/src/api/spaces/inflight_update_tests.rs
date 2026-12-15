//! A space administrator removed after handler admission cannot finish a write.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use tokio::sync::Notify;
use tower::ServiceExt;

struct PauseHook {
    slug: String,
    reached: Arc<Notify>,
    resume: Arc<Notify>,
}

static PAUSE: OnceLock<Mutex<Option<PauseHook>>> = OnceLock::new();
static MIRROR_CALLS: AtomicUsize = AtomicUsize::new(0);

fn pause_slot() -> &'static Mutex<Option<PauseHook>> {
    PAUSE.get_or_init(|| Mutex::new(None))
}

pub(super) async fn pause_after_auth(slug: &str) {
    let pair = pause_slot()
        .lock()
        .unwrap()
        .as_ref()
        .filter(|hook| hook.slug == slug)
        .map(|hook| (hook.reached.clone(), hook.resume.clone()));
    if let Some((reached, resume)) = pair {
        reached.notify_one();
        resume.notified().await;
    }
}

pub(super) fn record_mirror(slug: &str) {
    if slug == "held-legacy-space" {
        MIRROR_CALLS.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn removed_admin_cannot_finish_legacy_update_or_start_mirror() {
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug,name,visibility) \
         VALUES ('held-legacy-space','CTF{held_legacy_private_space}','private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    sakka_db::theme_assignments::set(&pool, "space.held-legacy-space", "old-theme")
        .await
        .unwrap();
    sakka_db::git_remotes::insert(
        &pool,
        &sakka_db::git_remotes::GitRemoteRow {
            codename: "local-proof".into(),
            remote_url: "file:///nonexistent/sakka-held-proof".into(),
            auth_method: "none".into(),
            username: String::new(),
            token: String::new(),
            created_at: 1,
            updated_at: 1,
        },
    )
    .await
    .unwrap();
    let actor = sakka_db::users::create(
        &pool,
        "held-legacy-actor",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let standing = sakka_db::users::create(
        &pool,
        "held-legacy-standing",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&pool, actor, "held-legacy-space", "space-admin")
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, standing, "held-legacy-space", "space-admin")
        .await
        .unwrap();
    let actor_token = sakka_auth::generate_token();
    sakka_db::api_tokens::create(
        &pool,
        actor,
        "held-legacy-token",
        &sakka_auth::sha256_hex(&actor_token),
        "user",
        None,
    )
    .await
    .unwrap();
    let actor_session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &actor_session, actor, 3600)
        .await
        .unwrap();
    let standing_session = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &standing_session, standing, 3600)
        .await
        .unwrap();
    std::fs::write(
        temporary.path().join("sakka.toml"),
        "title = \"Held Legacy Update\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("test-global-token").unwrap()),
        ..crate::serve::test_app_state(temporary.path(), pool.clone()).await
    });
    let app = crate::api::router(state);
    assert!(
        sakka_db::spaces::get(&pool, "held-legacy-space")
            .await
            .unwrap()
            .is_some()
    );
    let actor_read = Request::builder()
        .uri("/spaces/held-legacy-space")
        .header(header::COOKIE, format!("sakka_session={actor_session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(actor_read).await.unwrap().status(),
        StatusCode::OK
    );
    let reached = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    *pause_slot().lock().unwrap() = Some(PauseHook {
        slug: "held-legacy-space".into(),
        reached: reached.clone(),
        resume: resume.clone(),
    });
    MIRROR_CALLS.store(0, Ordering::SeqCst);

    let held_request = Request::builder()
        .method(Method::PUT)
        .uri("/spaces/held-legacy-space")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {actor_token}"))
        .body(Body::from(
            r#"{"visibility":"public","theme":"new-theme","git_remote":"local-proof"}"#,
        ))
        .unwrap();
    let held = tokio::spawn({
        let app = app.clone();
        async move { app.oneshot(held_request).await.unwrap() }
    });
    if tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reached.notified())
        .await
        .is_err()
    {
        if held.is_finished() {
            let response = held.await.unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            panic!(
                "legacy update exited before pause: {status}: {}",
                String::from_utf8_lossy(&body)
            );
        }
        panic!("legacy update did not reach post-admission pause");
    }
    let removal = Request::builder()
        .method(Method::DELETE)
        .uri(format!(
            "/admin/spaces/held-legacy-space/permissions/{actor}"
        ))
        .header(header::COOKIE, format!("sakka_session={standing_session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(removal).await.unwrap().status(),
        StatusCode::OK
    );
    let fresh = Request::builder()
        .uri("/spaces/held-legacy-space")
        .header(header::COOKIE, format!("sakka_session={actor_session}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(fresh).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    resume.notify_one();
    let response = held.await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    eprintln!(
        "held legacy PUT: {status}: {}",
        String::from_utf8_lossy(&body)
    );
    let saved = sakka_db::spaces::get(&pool, "held-legacy-space")
        .await
        .unwrap()
        .unwrap();
    let theme = sakka_db::theme_assignments::get(&pool, "space.held-legacy-space")
        .await
        .unwrap();
    let mirror_calls = MIRROR_CALLS.load(Ordering::SeqCst);
    eprintln!(
        "stored visibility={}, theme={theme:?}, remote={:?}, mirror calls={mirror_calls}",
        saved.visibility, saved.git_remote
    );
    *pause_slot().lock().unwrap() = None;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(saved.visibility.as_str(), "private");
    assert_eq!(theme.as_deref(), Some("old-theme"));
    assert_eq!(saved.git_remote, None);
    assert_eq!(mirror_calls, 0);
    let anonymous = Request::builder()
        .uri("/spaces/held-legacy-space")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(anonymous).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );

    let authorized = Request::builder()
        .method(Method::PUT)
        .uri("/spaces/held-legacy-space")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={standing_session}"))
        .body(Body::from(
            r#"{"name":"Authorized update","theme":"new-theme"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.oneshot(authorized).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        sakka_db::spaces::get(&pool, "held-legacy-space")
            .await
            .unwrap()
            .unwrap()
            .name,
        "Authorized update"
    );
    assert_eq!(
        sakka_db::theme_assignments::get(&pool, "space.held-legacy-space")
            .await
            .unwrap()
            .as_deref(),
        Some("new-theme")
    );
}
