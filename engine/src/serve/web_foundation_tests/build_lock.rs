//! A writer and the reader behind it must finish while a build is paused.

use super::*;
use crate::api::auth::credential_race_tests::install;
use crate::mutation_store::gate_observe::counts;
use sakka_db::test_support::HANG_LIMIT;
use std::time::Duration;
use tokio::time::timeout;

async fn assert_admin_progress(flow: &'static str) {
    let (state, token, user_id, tmp) = fixture().await;
    let project = tmp.path();
    std::fs::write(
        project.join("sakka.toml"),
        "title='Test'\nbase_url='https://site.example'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(project).unwrap();
    sqlx::query("INSERT INTO spaces(slug, name, space_type) VALUES ('news', 'News', 'blog')")
        .execute(&state.pool)
        .await
        .unwrap();
    let dir = project.join("content/news/articles");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("entry.typ"),
        "---\ntitle='Article'\ndate='2026-01-01'\n---\n= Cold compile",
    )
    .unwrap();

    let other = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &other, user_id, 604800)
        .await
        .unwrap();
    let queue = state.build_queue.clone();
    let app = crate::api::router(state);
    let (started, resume) = install(flow, &project.to_string_lossy());
    let building = tokio::spawn(async move { queue.build().await });
    timeout(HANG_LIMIT, started).await.unwrap().unwrap();

    let held = counts(project).shared_held;
    let origin = "https://site.example";
    let progress = timeout(Duration::from_secs(1), async {
        let logout = tokio::spawn(app.clone().oneshot(cookie_request(
            Method::POST,
            "/auth/logout",
            &token,
            origin,
        )));
        // A read that overtakes the writer can succeed even on the old builder.
        while !logout.is_finished() {
            let gates = counts(project);
            if gates.exclusive_waiting > 0 || gates.exclusive_held > 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
        let other_me = app
            .clone()
            .oneshot(cookie_request(Method::GET, "/auth/me", &other, origin))
            .await
            .unwrap();
        let logout = logout.await.unwrap().unwrap();
        let logged_out_me = app
            .oneshot(cookie_request(Method::GET, "/auth/me", &token, origin))
            .await
            .unwrap();
        (logout.status(), other_me.status(), logged_out_me.status())
    })
    .await;
    resume.send(()).unwrap();
    timeout(HANG_LIMIT, building)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(held, 0, "source guard retained during {flow}");
    assert_eq!(
        progress.unwrap_or_else(|_| panic!("requests stalled while paused at {flow}")),
        (
            StatusCode::NO_CONTENT,
            StatusCode::OK,
            StatusCode::UNAUTHORIZED
        ),
    );
}

#[tokio::test]
async fn build_lock_compile_allows_writer_and_reader() {
    assert_admin_progress("build-compile").await;
}

#[tokio::test]
async fn build_lock_cards() {
    assert_admin_progress("build-cards").await;
}

#[tokio::test]
async fn build_lock_compression() {
    assert_admin_progress("build-compress").await;
}
