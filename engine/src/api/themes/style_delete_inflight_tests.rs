//! Card and section style deletion across credential revocation.

use super::*;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

const THEME: &str = "held-styles";

fn source_toml() -> String {
    "name = 'Held Styles'\n\
     # >>> sakka-card:ctf\n# card marker\n# <<< sakka-card:ctf\n\
     # >>> sakka-section:ctf\n# section marker\n# <<< sakka-section:ctf\n"
        .into()
}

fn source_css() -> String {
    "/* >>> sakka-card:ctf */\n.ctf-card { color: red; }\n/* <<< sakka-card:ctf */\n\
     /* >>> sakka-section:ctf */\n.ctf-section { color: blue; }\n/* <<< sakka-section:ctf */\n"
        .into()
}

async fn fixture() -> (tempfile::TempDir, Arc<AppState>, i64, String) {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    let actor = sakka_db::users::create(
        &state.pool,
        "held-style-operator",
        "synthetic-old-hash",
        sakka_db::users::Role::Admin,
    )
    .await
    .unwrap();
    sakka_db::operators::grant(&state.pool, actor)
        .await
        .unwrap();
    let session = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &session, actor, 3600)
        .await
        .unwrap();
    let theme = tmp.path().join("themes").join(THEME);
    std::fs::create_dir_all(theme.join("static")).unwrap();
    std::fs::write(theme.join("theme.toml"), source_toml()).unwrap();
    std::fs::write(theme.join("static/style.css"), source_css()).unwrap();
    (tmp, state, actor, session)
}

fn delete_request(kind: &str, session: &str) -> Request<Body> {
    Request::builder()
        .method(Method::DELETE)
        .uri(format!("/themes/{THEME}/{kind}/ctf"))
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::empty())
        .unwrap()
}

async fn assert_stale_delete_denied(kind: &str) {
    let (tmp, state, actor, session) = fixture().await;
    sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        format!("sakka_session={session}").parse().unwrap(),
    );
    let auth_user = AuthUser {
        id: actor,
        username: "held-style-operator".into(),
        role: "admin".into(),
    };
    let result = if kind == "cards" {
        delete_card(
            State(state.clone()),
            Extension(auth_user),
            headers,
            Path((THEME.into(), "ctf".into())),
        )
        .await
    } else {
        delete_section(
            State(state.clone()),
            Extension(auth_user),
            headers,
            Path((THEME.into(), "ctf".into())),
        )
        .await
    };
    assert_eq!(result.unwrap_err().status(), StatusCode::UNAUTHORIZED);
    let css =
        std::fs::read_to_string(tmp.path().join("themes/held-styles/static/style.css")).unwrap();
    assert!(css.contains(&format!("sakka-{}:ctf", &kind[..kind.len() - 1])));
}

#[tokio::test]
async fn stale_card_delete_cannot_remove_style() {
    assert_stale_delete_denied("cards").await;
}

#[tokio::test]
async fn stale_section_delete_cannot_remove_style() {
    assert_stale_delete_denied("sections").await;
}

#[cfg(unix)]
async fn assert_held_delete_denied(kind: &str) {
    use std::io::Write;

    let (tmp, state, actor, session) = fixture().await;
    let toml = tmp.path().join("themes/held-styles/theme.toml");
    std::fs::remove_file(&toml).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&toml)
            .status()
            .unwrap()
            .success()
    );
    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let mut pipe = std::fs::OpenOptions::new().write(true).open(toml).unwrap();
        opened_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        pipe.write_all(source_toml().as_bytes()).unwrap();
    });
    let app = crate::api::router(state.clone());
    let held = tokio::spawn({
        let app = app.clone();
        let kind = kind.to_string();
        let session = session.clone();
        async move { app.oneshot(delete_request(&kind, &session)).await.unwrap() }
    });
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        tokio::task::spawn_blocking(move || opened_rx.recv().unwrap()),
    )
    .await
    .expect("style delete reached the theme TOML FIFO")
    .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, actor, "synthetic-new-hash")
        .await
        .unwrap();
    let fresh_status = app
        .clone()
        .oneshot(delete_request(kind, &session))
        .await
        .unwrap()
        .status();
    release_tx.send(()).unwrap();
    let held_status = held.await.unwrap().status();
    writer.join().unwrap();
    assert!(matches!(
        fresh_status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    ));
    assert_eq!(held_status, StatusCode::UNAUTHORIZED);
    let css =
        std::fs::read_to_string(tmp.path().join("themes/held-styles/static/style.css")).unwrap();
    assert!(css.contains(&format!("sakka-{}:ctf", &kind[..kind.len() - 1])));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_card_delete_cannot_finish_after_password_change() {
    assert_held_delete_denied("cards").await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn held_section_delete_cannot_finish_after_password_change() {
    assert_held_delete_denied("sections").await;
}

#[tokio::test]
async fn current_operator_can_delete_both_style_kinds() {
    for kind in ["cards", "sections"] {
        let (tmp, state, _, session) = fixture().await;
        let app = crate::api::router(state);
        assert_eq!(
            app.oneshot(delete_request(kind, &session))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        let css = std::fs::read_to_string(tmp.path().join("themes/held-styles/static/style.css"))
            .unwrap();
        assert!(!css.contains(&format!("sakka-{}:ctf", &kind[..kind.len() - 1])));
    }
}
