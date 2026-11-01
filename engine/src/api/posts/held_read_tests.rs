//! Post reads wait for the source file without holding the runtime thread.

use super::*;
use crate::api::posts::tests::{create_public_space_in_db, make_state};
use crate::test_fifo::assert_reads_off_runtime;

const SOURCE: &[u8] = b"---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n";

async fn held_post(space: &str) -> (tempfile::TempDir, Arc<AppState>, std::path::PathBuf) {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, space).await;
    let dir = tmp.path().join("content").join(space).join("general");
    std::fs::create_dir_all(&dir).unwrap();
    (tmp, state, dir.join("held.typ"))
}

#[tokio::test]
async fn listing_reads_post_sources_off_the_runtime_thread() {
    let (_tmp, state, source) = held_post("held-list").await;
    let path = Path(("held-list".to_string(), "general".to_string()));
    let posts =
        assert_reads_off_runtime(&source, SOURCE, list(State(state), path, HeaderMap::new()))
            .await
            .unwrap();
    assert_eq!(posts[0].title, "Held");
}

#[tokio::test]
async fn single_post_reads_its_source_off_the_runtime_thread() {
    let (_tmp, state, source) = held_post("held-one").await;
    let path = Path((
        "held-one".to_string(),
        "general".to_string(),
        "held".to_string(),
    ));
    let request = get_one(
        State(state),
        path,
        HeaderMap::new(),
        Query(PostAccessQuery::default()),
    );
    let post = assert_reads_off_runtime(&source, SOURCE, request)
        .await
        .unwrap();
    assert_eq!(post.info.title, "Held");
}

/// A writer owning `held` in a public space, with a session for the final write.
async fn held_writer(space: &str) -> (tempfile::TempDir, Arc<AppState>, AuthUser, HeaderMap) {
    use crate::api::posts::tests::{create_post_in_db, create_post_on_disk};
    let tmp = tempfile::TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    create_public_space_in_db(&state.pool, space).await;
    let id = sakka_db::users::create(
        &state.pool,
        "held-writer",
        "hash",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    sakka_db::permissions::set(&state.pool, id, space, "author")
        .await
        .unwrap();
    create_post_on_disk(tmp.path(), space, "general", "held");
    create_post_in_db(&state.pool, space, "general", "held", id).await;
    let user = AuthUser {
        id,
        username: "held-writer".into(),
        role: "user".into(),
    };
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, id, 3600)
        .await
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    (tmp, state, user, headers)
}

fn held_source(tmp: &tempfile::TempDir, space: &str) -> std::path::PathBuf {
    tmp.path()
        .join("content")
        .join(space)
        .join("general/held.typ")
}

fn held_path(space: &str) -> Path<(String, String, String)> {
    Path((space.to_string(), "general".to_string(), "held".to_string()))
}

#[tokio::test]
async fn update_reads_the_source_off_the_runtime_thread() {
    let (tmp, state, user, headers) = held_writer("held-update").await;
    let body = Json(UpdatePost {
        title: Some("Updated".into()),
        ..Default::default()
    });
    let request = update(
        State(state),
        Extension(user),
        held_path("held-update"),
        headers,
        body,
    );
    let post = assert_reads_off_runtime(&held_source(&tmp, "held-update"), SOURCE, request)
        .await
        .unwrap();
    assert_eq!(post.title, "Updated");
}

#[tokio::test]
async fn trash_reads_the_source_off_the_runtime_thread() {
    let (tmp, state, user, headers) = held_writer("held-trash").await;
    let request = delete(
        State(state),
        Extension(user),
        held_path("held-trash"),
        headers,
    );
    let deleted = assert_reads_off_runtime(&held_source(&tmp, "held-trash"), SOURCE, request)
        .await
        .unwrap();
    assert_eq!(deleted.deleted, "held");
    assert!(!held_source(&tmp, "held-trash").exists());
    assert!(
        tmp.path()
            .join(".trash/held-trash/general/held.typ")
            .is_file()
    );
}

#[tokio::test]
async fn move_reads_the_source_off_the_runtime_thread() {
    let (tmp, state, user, headers) = held_writer("held-move").await;
    std::fs::create_dir_all(tmp.path().join("content/held-move/archive")).unwrap();
    let body = Json(MovePost {
        target_space: "held-move".into(),
        target_category: "archive".into(),
    });
    let request = move_post(
        State(state),
        Extension(user),
        held_path("held-move"),
        headers,
        body,
    );
    let _moved = assert_reads_off_runtime(&held_source(&tmp, "held-move"), SOURCE, request)
        .await
        .unwrap();
    assert!(
        tmp.path()
            .join("content/held-move/archive/held.typ")
            .is_file()
    );
}
