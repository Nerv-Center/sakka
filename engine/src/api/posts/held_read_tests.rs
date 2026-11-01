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
