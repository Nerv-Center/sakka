//! Adopted baselines keep their public source aligned with API file moves.
//! These workflows use temporary projects and real compiler-backed builds.
use crate::builder::publications::tests::file_edits;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::content::{
    frontmatter::parse_frontmatter, published_inputs::PublishedPostInput,
};
use sakka_db::post_documents::{self, PostDocumentState, PostLocation};
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn publishing_after_a_category_rename_writes_the_file_in_the_new_category() {
    let (tmp, pool, actor, first) = file_edits::fixture().await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&pool)
        .await
        .unwrap();
    file_edits::publish(tmp.path(), &pool, &actor, &first).await;
    let old_path = tmp.path().join("content/news/articles/entry.typ");
    let new_path = tmp.path().join("content/news/stories/entry.typ");
    assert!(old_path.is_file());
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, actor.user_id, 3600)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(
            crate::api::auth::hash_password("category-rename-test-token").unwrap(),
        ),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/spaces/news/categories/articles")
                .header("content-type", "application/json")
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::from(
                    serde_json::json!({"name":"Stories"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let moved = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    let mut document = moved.document.clone();
    document.body = "Edited and published after renaming the category".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &moved.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let op = sakka_db::publications::posts::enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    state.build_queue.build().await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&new_path).unwrap(),
        input.envelope.raw()
    );
    assert!(!old_path.exists());
    drop(state);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn publishing_a_moved_legacy_post_writes_its_file_at_the_new_address() {
    let (tmp, pool, actor, _) = file_edits::fixture().await;
    let from = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let raw = "---\ntitle='Legacy'\ndate='2026-10-27'\n---\nLegacy body";
    let old_path = tmp.path().join("content/news/articles/legacy.typ");
    let new_path = tmp.path().join("content/news/articles/moved.typ");
    std::fs::write(&old_path, raw).unwrap();
    let fm = parse_frontmatter(raw).unwrap().0;
    sakka_db::posts::upsert(
        &pool,
        &sakka_db::posts::row_from_fm(
            &from.space,
            &from.category,
            &from.slug,
            &fm,
            &old_path,
            Some(actor.user_id),
        ),
    )
    .await
    .unwrap();
    let post = sakka_db::test_support::insert_baseline_head(
        &pool,
        &from,
        raw,
        Some(actor.user_id),
        actor.user_id,
    )
    .await;
    let markers: (Option<i64>,Option<i64>) = sqlx::query_as("SELECT published_revision,legacy_baseline_revision FROM post_document_heads WHERE post_id=$1")
        .bind(&post).fetch_one(&pool).await.unwrap();
    assert_eq!(markers, (None, Some(1)));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM post_published_sources WHERE post_id=$1"
        )
        .bind(&post)
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&pool, &token, actor.user_id, 3600)
        .await
        .unwrap();
    let state = Arc::new(crate::serve::AppState {
        api_token_hash: Some(crate::api::auth::hash_password("record-move-test-token").unwrap()),
        ..crate::serve::test_app_state(tmp.path(), pool.clone()).await
    });
    let response = crate::api::router(state.clone()).oneshot(Request::builder()
        .method("PUT").uri(format!("/post-documents/{post}/location"))
        .header("content-type","application/json").header("cookie",format!("sakka_session={token}"))
        .body(Body::from(serde_json::json!({"expectedRevision":"1","category":"articles","slug":"moved"}).to_string())).unwrap()
    ).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert!(new_path.is_file());
    assert!(!old_path.exists());
    let moved = post_documents::get_document(&pool, &actor.reader(), &post)
        .await
        .unwrap();
    let mut document = moved.document.clone();
    document.body = "Edited and published after moving".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &post,
        &moved.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let operation = sakka_db::publications::posts::enqueue_post(
        &pool,
        actor.grant(),
        &post,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&operation.snapshot_json).unwrap();
    state.build_queue.build().await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&new_path).unwrap(),
        input.envelope.raw()
    );
    assert!(!old_path.exists());
    drop(state);
    sakka_db::test_support::cleanup(pool).await;
}

/// Publishes `first` and takes it off the site again, with a build that fails.
async fn withdrawn(
    project: &std::path::Path,
    pool: &sakka_db::Pool,
    actor: &sakka_db::test_support::TestWriter,
    first: &PostDocumentState,
    makes_private: bool,
) -> PostDocumentState {
    file_edits::publish(project, pool, actor, first).await;
    assert_eq!(file_edits::page(project, "entry").await.0, StatusCode::OK);
    let operation = withdraw(pool, actor, &first.post_id, makes_private).await;
    sakka_db::publications::terminal(pool, &operation, "failed", "test")
        .await
        .unwrap();
    post_documents::get_document(pool, &actor.reader(), &first.post_id)
        .await
        .unwrap()
}

/// Queues the withdrawal of a public post and returns its operation.
async fn withdraw(
    pool: &sakka_db::Pool,
    actor: &sakka_db::test_support::TestWriter,
    post: &str,
    makes_private: bool,
) -> String {
    let request = uuid::Uuid::new_v4().to_string();
    if makes_private {
        let head = save_private(pool, actor, post).await;
        sakka_db::publications::posts::enqueue_post(
            pool,
            actor.grant(),
            post,
            &head.draft_revision,
            &request,
        )
        .await
    } else {
        let head = post_documents::get_document(pool, &actor.reader(), post)
            .await
            .unwrap();
        sakka_db::publications::posts::enqueue_unpublish(
            pool,
            actor.grant(),
            post,
            head.live_version.unwrap(),
            &request,
        )
        .await
    }
    .unwrap()
    .id
}

/// The post with a working draft that only people with a grant would read.
async fn save_private(
    pool: &sakka_db::Pool,
    actor: &sakka_db::test_support::TestWriter,
    post: &str,
) -> PostDocumentState {
    let head = post_documents::get_document(pool, &actor.reader(), post)
        .await
        .unwrap();
    let mut private = head.document.clone();
    private.metadata.visibility = "private".into();
    post_documents::save_document(
        pool,
        actor.grant(),
        post,
        &head.draft_revision,
        private,
        None,
    )
    .await
    .unwrap()
}

async fn send(
    pool: &sakka_db::Pool,
    state: &Arc<crate::serve::AppState>,
    user: i64,
    uri: &str,
    body: serde_json::Value,
) {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(pool, &token, user, 3600)
        .await
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(uri)
                .header("content-type", "application/json")
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
}

/// What the index says of the only post: its category, whether it is a draft and
/// its visibility.
async fn indexed(pool: &sakka_db::Pool) -> (String, bool, String) {
    let rows: Vec<(String, bool, String)> =
        sqlx::query_as("SELECT category,draft,visibility FROM posts")
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 1);
    rows.into_iter().next().unwrap()
}

/// The last exports name the old address, so the public text at the new one is
/// known only from the live copy.
#[tokio::test]
async fn a_withdrawn_post_stays_hidden_when_its_category_is_renamed() {
    for makes_private in [false, true] {
        let (tmp, pool, actor, first) = file_edits::fixture().await;
        sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
            .execute(&pool)
            .await
            .unwrap();
        withdrawn(tmp.path(), &pool, &actor, &first, makes_private).await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
        // The rename requests a build; the publication below comes before it.
        let builds = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
        send(
            &pool,
            &state,
            actor.user_id,
            "/spaces/news/categories/articles",
            serde_json::json!({"name":"Stories"}),
        )
        .await;
        let head = save_private(&pool, &actor, &first.post_id).await;
        sakka_db::publications::posts::enqueue_post(
            &pool,
            actor.grant(),
            &first.post_id,
            &head.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
        drop(builds);
        file_edits::build(tmp.path(), &pool).await;
        file_edits::build(tmp.path(), &pool).await;
        state.build_queue.idle().await;

        assert_eq!(
            indexed(&pool).await,
            ("stories".into(), false, "private".into()),
            "private: {makes_private}"
        );
        let file = tmp.path().join("content/news/stories/entry.typ");
        let (fm, _) = parse_frontmatter(&std::fs::read_to_string(file).unwrap()).unwrap();
        assert!(!sakka_db::publications::posts::publicly_readable(&fm));
        drop(state);
        sakka_db::test_support::cleanup(pool).await;
    }
}

/// The file has text that no build exported, as after a quick edit whose build
/// failed.
#[tokio::test]
async fn a_private_version_replaces_public_text_that_was_never_exported() {
    let (tmp, pool, actor, first) = file_edits::fixture().await;
    file_edits::publish(tmp.path(), &pool, &actor, &first).await;
    let file = file_edits::path(tmp.path());
    let quick = std::fs::read_to_string(&file)
        .unwrap()
        .replace("Body A", "Quick edit");
    let recorded = post_documents::record_file_edit(&pool, &first.location, &quick, None)
        .await
        .unwrap();
    assert!(matches!(
        recorded,
        post_documents::FileEditOutcome::Recorded { .. }
    ));
    std::fs::write(&file, &quick).unwrap();
    let operation = withdraw(&pool, &actor, &first.post_id, false).await;
    sakka_db::publications::terminal(&pool, &operation, "failed", "test")
        .await
        .unwrap();

    let head = save_private(&pool, &actor, &first.post_id).await;
    file_edits::publish(tmp.path(), &pool, &actor, &head).await;
    file_edits::build(tmp.path(), &pool).await;
    assert_eq!(
        indexed(&pool).await,
        ("articles".into(), false, "private".into())
    );
    let (fm, _) = parse_frontmatter(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert!(!sakka_db::publications::posts::publicly_readable(&fm));
    assert_ne!(
        file_edits::page(tmp.path(), "entry").await.0,
        StatusCode::OK
    );
    sakka_db::test_support::cleanup(pool).await;
}

/// Only a publication brings the post back, and it replaces the edited file.
#[tokio::test]
async fn an_outside_edit_does_not_bring_a_withdrawn_post_back() {
    for makes_private in [false, true] {
        for edited_while_queued in [false, true] {
            let case = format!("private: {makes_private}, queued: {edited_while_queued}");
            let (tmp, pool, actor, first) = file_edits::fixture().await;
            file_edits::publish(tmp.path(), &pool, &actor, &first).await;
            let file = file_edits::path(tmp.path());
            let edited = std::fs::read_to_string(&file)
                .unwrap()
                .replace("Body A", "Edited outside");
            let operation = withdraw(&pool, &actor, &first.post_id, makes_private).await;
            if edited_while_queued {
                std::fs::write(&file, &edited).unwrap();
                crate::builder::publications::file_edits::record_changed_files(&pool, tmp.path())
                    .await
                    .unwrap();
            }
            sakka_db::publications::terminal(&pool, &operation, "failed", "test")
                .await
                .unwrap();
            std::fs::write(&file, &edited).unwrap();
            for _ in 0..3 {
                file_edits::build(tmp.path(), &pool).await;
                assert!(indexed(&pool).await.1, "{case}");
                assert_ne!(
                    file_edits::page(tmp.path(), "entry").await.0,
                    StatusCode::OK,
                    "{case}"
                );
            }
            let kept: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM post_document_versions WHERE origin='file' AND draft=TRUE AND raw_post LIKE '%Edited outside%'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(kept, 1, "{case}");

            // The build has removed the file; it is saved on the server again.
            for body in ["Edited outside", "Edited again"] {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, edited.replace("Edited outside", body)).unwrap();
                for _ in 0..2 {
                    file_edits::build(tmp.path(), &pool).await;
                    assert!(indexed(&pool).await.1, "{case}: {body}");
                    assert_ne!(
                        file_edits::page(tmp.path(), "entry").await.0,
                        StatusCode::OK,
                        "{case}: {body}"
                    );
                }
            }

            let head = save_private(&pool, &actor, &first.post_id).await;
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            file_edits::publish(tmp.path(), &pool, &actor, &head).await;
            file_edits::build(tmp.path(), &pool).await;
            assert_eq!(
                indexed(&pool).await,
                ("articles".into(), false, "private".into()),
                "{case}"
            );
            sakka_db::test_support::cleanup(pool).await;
        }
    }
}

/// Only a publication that somebody asks for makes it public.
#[tokio::test]
async fn the_file_of_a_restored_post_that_was_off_the_site_does_not_bring_it_back() {
    let (tmp, pool, actor, first) = file_edits::fixture().await;
    let head = withdrawn(tmp.path(), &pool, &actor, &first, false).await;
    let file = file_edits::path(tmp.path());
    let raw = std::fs::read_to_string(&file).unwrap();
    let revision = &head.draft_revision;
    sakka_db::publications::posts::enqueue_post_removal(
        &pool,
        actor.grant(),
        &first.post_id,
        revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    file_edits::build(tmp.path(), &pool).await;
    assert!(!file.exists());
    let (_, operation) =
        post_documents::restore_revision(&pool, actor.grant(), &first.post_id, revision, revision)
            .await
            .unwrap();
    assert!(operation.is_none(), "{operation:?}");

    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, raw).unwrap();
    for _ in 0..2 {
        file_edits::build(tmp.path(), &pool).await;
        assert!(!file.exists());
        assert!(indexed(&pool).await.1);
        assert_ne!(
            file_edits::page(tmp.path(), "entry").await.0,
            StatusCode::OK
        );
    }
    sakka_db::test_support::cleanup(pool).await;
}

/// The person publishes at once, before a build has removed the edited file.
#[tokio::test]
async fn a_private_version_replaces_an_outside_edit_of_a_withdrawn_post() {
    let (tmp, pool, actor, first) = file_edits::fixture().await;
    withdrawn(tmp.path(), &pool, &actor, &first, false).await;
    let file = file_edits::path(tmp.path());
    let edited = std::fs::read_to_string(&file)
        .unwrap()
        .replace("Body A", "Edited outside");
    std::fs::write(&file, &edited).unwrap();
    let head = save_private(&pool, &actor, &first.post_id).await;
    file_edits::publish(tmp.path(), &pool, &actor, &head).await;
    file_edits::build(tmp.path(), &pool).await;
    assert_eq!(
        indexed(&pool).await,
        ("articles".into(), false, "private".into())
    );
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("Edited outside")
    );
    sakka_db::test_support::cleanup(pool).await;
}

/// The move removes the file with the public text, so the next build finds no
/// file and records the live copy as a draft. It writes no file, also for a post
/// that was made private, until somebody publishes the post.
#[tokio::test]
async fn the_build_after_a_withdrawn_post_moved_keeps_it_hidden_without_a_file() {
    for makes_private in [false, true] {
        let (tmp, pool, actor, first) = file_edits::fixture().await;
        let head = withdrawn(tmp.path(), &pool, &actor, &first, makes_private).await;
        let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool.clone()).await);
        send(
            &pool,
            &state,
            actor.user_id,
            &format!("/post-documents/{}/location", first.post_id),
            serde_json::json!({
                "expectedRevision": head.draft_revision,
                "category": "articles",
                "slug": "moved",
            }),
        )
        .await;
        state.build_queue.idle().await;
        file_edits::build(tmp.path(), &pool).await;

        let file = |slug: &str| tmp.path().join(format!("content/news/articles/{slug}.typ"));
        for slug in ["entry", "moved"] {
            assert!(!file(slug).exists(), "private: {makes_private} {slug}");
            let (served, _) = file_edits::page(tmp.path(), slug).await;
            assert_ne!(served, StatusCode::OK, "private: {makes_private} {slug}");
        }
        let hidden: Vec<(String, bool)> = sqlx::query_as("SELECT slug,draft FROM posts")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(hidden, [("moved".into(), true)], "private: {makes_private}");

        let head = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
            .await
            .unwrap();
        file_edits::publish(tmp.path(), &pool, &actor, &head).await;
        assert!(!file("entry").exists(), "private: {makes_private}");
        let raw = std::fs::read_to_string(file("moved")).unwrap();
        let (published, _) = parse_frontmatter(&raw).unwrap();
        let (served, _) = file_edits::page(tmp.path(), "moved").await;
        assert_eq!(
            sakka_db::publications::posts::publicly_readable(&published),
            !makes_private
        );
        assert_eq!(served == StatusCode::OK, !makes_private);
        drop(state);
        sakka_db::test_support::cleanup(pool).await;
    }
}
