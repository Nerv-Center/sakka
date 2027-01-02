//! Post reads wait for the source file without holding the runtime thread.

use super::*;
use crate::api::posts::tests::{create_public_space_in_db, make_state};
use crate::test_fifo::assert_reads_off_runtime;

const SOURCE: &[u8] = b"---\ntitle = \"Held\"\ndate = \"2026-01-01\"\n---\n= Held\n";

fn stored_title(answer: SaveAnswer) -> String {
    match answer {
        SaveAnswer::Stored(post) => post.info.title,
        SaveAnswer::Changed => panic!("the post was not stored"),
    }
}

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
    let posts = assert_reads_off_runtime(
        &source,
        SOURCE,
        list(
            State(state),
            path,
            HeaderMap::new(),
            crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
        ),
    )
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
    let request = read_one(
        State(state),
        path,
        HeaderMap::new(),
        crate::api::RequestOrigin(crate::api::origin_from("127.0.0.1").0),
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
    assert_eq!(stored_title(post), "Updated");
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

/// Post writes check the space mirror's history head without holding the
/// runtime thread. libgit2 opens the mirror's config when it opens it.
#[cfg(target_os = "linux")]
mod mirror_heads {
    use super::*;
    use crate::test_fifo::assert_opens_off_runtime;

    /// Commit `space`'s `held` post to a `fixture` mirror and point the space at
    /// it. Returns the mirror's config, which libgit2 reads on every open.
    async fn mirror_space(
        tmp: &tempfile::TempDir,
        state: &AppState,
        space: &str,
    ) -> std::path::PathBuf {
        let source = format!("content/{space}/general/held.typ");
        sakka_git::commit_to_codename(tmp.path(), "fixture", &[source.as_str()], "Seed").unwrap();
        sqlx::query(sakka_db::sq(
            "UPDATE spaces SET git_remote = 'fixture' WHERE slug = $1",
        ))
        .bind(space)
        .execute(&state.pool)
        .await
        .unwrap();
        tmp.path().join(".repos/fixture/.git/config")
    }

    async fn history_start(state: &AppState, space: &str, slug: &str) -> Option<String> {
        sakka_db::posts::history_start_oid(&state.pool, space, "general", slug)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn create_checks_the_mirror_head_off_the_runtime_thread() {
        let (tmp, state, user, headers) = held_writer("held-head-create").await;
        let config = mirror_space(&tmp, &state, "held-head-create").await;
        let body = serde_json::json!({ "title": "Made", "slug": "made", "body": "= Made\n" });
        let request = create(
            State(state.clone()),
            Extension(user),
            Path(("held-head-create".to_string(), "general".to_string())),
            headers,
            Json(serde_json::from_value(body).unwrap()),
        );
        let post = assert_opens_off_runtime(&config, request).await.unwrap();
        assert_eq!(post.title, "Made");
        assert!(
            history_start(&state, "held-head-create", "made")
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn update_checks_the_mirror_head_off_the_runtime_thread() {
        let (tmp, state, user, headers) = held_writer("held-head-update").await;
        let config = mirror_space(&tmp, &state, "held-head-update").await;
        let body = Json(UpdatePost {
            title: Some("Updated".into()),
            ..Default::default()
        });
        let path = held_path("held-head-update");
        let request = update(State(state.clone()), Extension(user), path, headers, body);
        let post = assert_opens_off_runtime(&config, request).await.unwrap();
        assert_eq!(stored_title(post), "Updated");
        assert!(
            history_start(&state, "held-head-update", "held")
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn move_checks_the_mirror_head_off_the_runtime_thread() {
        let (tmp, state, user, headers) = held_writer("held-head-move").await;
        let config = mirror_space(&tmp, &state, "held-head-move").await;
        std::fs::create_dir_all(tmp.path().join("content/held-head-move/archive")).unwrap();
        let body = Json(MovePost {
            target_space: "held-head-move".into(),
            target_category: "archive".into(),
        });
        let path = held_path("held-head-move");
        let request = move_post(State(state.clone()), Extension(user), path, headers, body);
        // The source removal can open Git after the move has answered. Keep
        // servicing the config FIFO until that worker has finished too.
        let commits = state.commit_queue.clone();
        let _moved = assert_opens_off_runtime(&config, async move {
            let result = request.await;
            commits.commit("Drain Git queue".into()).await;
            result
        })
        .await
        .unwrap();
        let start =
            sakka_db::posts::history_start_oid(&state.pool, "held-head-move", "archive", "held")
                .await
                .unwrap();
        assert!(start.is_some());
    }
}
