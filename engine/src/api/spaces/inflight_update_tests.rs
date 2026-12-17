//! Space updates in flight: a space administrator removed after handler
//! admission cannot finish a write, and an update dropped after its save
//! still starts the full mirror of the Git remote it saved.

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
/// The space of every full mirror started, in order.
static MIRRORED: Mutex<Vec<String>> = Mutex::new(Vec::new());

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
    MIRRORED.lock().unwrap().push(slug.to_owned());
}

fn mirror_calls(slug: &str) -> usize {
    MIRRORED
        .lock()
        .unwrap()
        .iter()
        .filter(|mirrored| *mirrored == slug)
        .count()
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
    let mirrors = mirror_calls("held-legacy-space");
    eprintln!(
        "stored visibility={}, theme={theme:?}, remote={:?}, mirror calls={mirrors}",
        saved.visibility, saved.git_remote
    );
    *pause_slot().lock().unwrap() = None;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(saved.visibility.as_str(), "private");
    assert_eq!(theme.as_deref(), Some("old-theme"));
    assert_eq!(saved.git_remote, None);
    assert_eq!(mirrors, 0);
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

/// A space update that sets a Git remote and is dropped after its save still
/// starts the space's full mirror. The save committed the remote, and later
/// commits mirror only the files they change, so a mirror skipped here never
/// happens.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_update_that_sets_a_git_remote_still_mirrors_the_space() {
    const SPACE: &str = "dropped-mirror-space";
    let temporary = tempfile::TempDir::new().unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query(sakka_db::sq(
        "INSERT INTO spaces (slug, name, visibility) VALUES ($1, $1, 'public')",
    ))
    .bind(SPACE)
    .execute(&pool)
    .await
    .unwrap();
    sakka_db::git_remotes::insert(
        &pool,
        &sakka_db::git_remotes::GitRemoteRow {
            codename: "dropped-mirror-remote".into(),
            remote_url: "file:///nonexistent/sakka-dropped-mirror".into(),
            auth_method: "none".into(),
            username: String::new(),
            token: String::new(),
            created_at: 1,
            updated_at: 1,
        },
    )
    .await
    .unwrap();
    let id = sakka_db::users::create(
        &pool,
        "dropped-mirror-admin",
        "hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    let admin = crate::api::auth::AuthUser {
        id,
        username: "dropped-mirror-admin".into(),
        role: "admin".into(),
    };
    std::fs::write(
        temporary.path().join("sakka.toml"),
        "title = \"Dropped Mirror\"\nbase_url = \"http://localhost\"\n",
    )
    .unwrap();
    let state = Arc::new(crate::serve::test_app_state(temporary.path(), pool).await);
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("space-update-saved", &admin.username);
    let request = tokio::spawn(super::update(
        axum::extract::State(state),
        axum::Extension(admin),
        axum::extract::Path(SPACE.into()),
        axum::Json(
            serde_json::from_value(serde_json::json!({"git_remote": "dropped-mirror-remote"}))
                .unwrap(),
        ),
    ));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .expect("the update must reach its save")
        .unwrap();
    request.abort();
    assert!(request.await.is_err_and(|error| error.is_cancelled()));
    // A pause that ran in the request went with it; the mirror check below
    // is what fails then.
    let _ = resume.send(());

    let deadline = tokio::time::Instant::now() + sakka_db::test_support::HANG_LIMIT;
    while mirror_calls(SPACE) == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "an update dropped after saving a Git remote never mirrored the space"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}
