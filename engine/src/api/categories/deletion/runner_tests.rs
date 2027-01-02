//! Background category deletion runner integration tests.

use super::step::{self, BatchLimits};
use super::{run_deletions_to_end, run_once};
use crate::api::rbac_http_test::{
    create_test_user, make_state_on, seed_post_with_file, seed_space,
};
use crate::serve::AppState;
use axum::body::Body;
#[cfg(feature = "sqlite")]
use axum::extract::connect_info::ConnectInfo;
use axum::http::{Request, StatusCode};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::category_deletions::Deletion;
use sakka_db::post_documents::{self, CreateDocumentRequest, PostDocumentState};
#[cfg(feature = "sqlite")]
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tower::ServiceExt;

mod mirror_tests;

const BATCH_LIMITS: BatchLimits = BatchLimits {
    posts: 2,
    journal_bytes: 2 * 1024 * 1024,
    records: 2,
    time: Duration::from_secs(3600),
};

async fn setup(
    tmp: &TempDir,
    published: bool,
    posts: usize,
) -> (Arc<AppState>, i64, String, PostDocumentState) {
    let (state, owner, token, first) =
        super::super::record_tests::fixture_with_slug(tmp, published, "entry").await;
    step::set_test_limits(&state.project_dir, BATCH_LIMITS);
    for index in 0..posts {
        let slug = format!("post-{index}");
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            &slug,
            owner,
            false,
            "public",
        )
        .await;
    }
    (state, owner, token, first)
}

async fn setup_without_entry(tmp: &TempDir, posts: usize) -> (Arc<AppState>, i64, String) {
    let (state, owner, token, first) = setup(tmp, true, posts).await;
    trash_head(&state, owner, &first).await;
    (state, owner, token)
}

pub(super) fn json_request(
    method: &str,
    uri: &str,
    token: &str,
    body: serde_json::Value,
) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn delete_category(state: &Arc<AppState>, token: &str, category: &str) {
    let response = crate::api::router(state.clone())
        .oneshot(json_request(
            "DELETE",
            &format!("/spaces/news/categories/{category}"),
            token,
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "{}",
        String::from_utf8_lossy(&body)
    );
}

async fn create_category(state: &Arc<AppState>, token: &str, name: &str) {
    let response = crate::api::router(state.clone())
        .oneshot(json_request(
            "POST",
            "/spaces/news/categories",
            token,
            serde_json::json!({"name": name}),
        ))
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

pub(super) async fn job(state: &Arc<AppState>, category: &str) -> Deletion {
    sqlx::query_as::<_, Deletion>(
        "SELECT * FROM category_deletions WHERE space='news' AND category=$1 ORDER BY id DESC LIMIT 1",
    )
    .bind(category)
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

pub(super) fn files(path: &std::path::Path) -> Vec<String> {
    let mut names = std::fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    (entry.path().extension().and_then(|ext| ext.to_str()) == Some("typ"))
                        .then(|| entry.file_name().to_string_lossy().into_owned())
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    names.sort_unstable();
    names
}

pub(super) fn content_dir(state: &AppState, space: &str, category: &str) -> std::path::PathBuf {
    state.project_dir.join("content").join(space).join(category)
}

async fn resume(state: &Arc<AppState>, category: &str, user_id: i64, username: &str) {
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    sakka_db::category_deletions::resume_in(
        &mut tx,
        "news",
        category,
        user_id,
        username,
        sakka_content::dates::now_seconds(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn trash_head(state: &AppState, owner: i64, head: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let operation = sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &head.post_id,
        &head.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    super::super::record_tests::finish_operation(state, &operation, None).await;
    let path = state
        .project_dir
        .join("content")
        .join(&head.location.space)
        .join(&head.location.category)
        .join(format!("{}.typ", head.location.slug));
    if path.exists() {
        std::fs::remove_file(path).unwrap();
    }
}

async fn trashed_head(state: &AppState, owner: i64, slug: &str) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let head = post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(format!(
                "---\ntitle='{}'\ndate='2026-11-13'\n---\nBody",
                slug
            ))
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
    super::super::record_tests::publish_record(state, owner, &head).await;
    trash_head(state, owner, &head).await;
    head
}

async fn assert_trashed_in_general(state: &AppState, head: &PostDocumentState) {
    let (category, deleted_at): (String, Option<i64>) =
        sqlx::query_as("SELECT category,deleted_at FROM post_document_heads WHERE post_id=$1")
            .bind(&head.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(category, "general");
    assert!(deleted_at.is_some());
    assert!(
        sakka_db::content_references::owned(
            &state.pool,
            "post",
            "news",
            "general",
            &head.location.slug,
            sakka_db::content_references::ReferenceState::Trashed,
        )
        .await
        .unwrap()
        .is_some()
    );
}

#[cfg(feature = "sqlite")]
async fn login(state: &Arc<AppState>, username: &str) -> StatusCode {
    let peer: SocketAddr = "127.0.0.1:41000".parse().unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/auth/login")
        .header("host", "localhost")
        .header("content-type", "application/json")
        .extension(ConnectInfo(peer))
        .extension(crate::api::origin_from("127.0.0.1").0)
        .body(Body::from(
            serde_json::json!({"username": username, "password": "test-password-xyz"}).to_string(),
        ))
        .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    if status != StatusCode::OK {
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        panic!(
            "sign-in returned {status}: {}",
            String::from_utf8_lossy(&body)
        );
    }
    status
}

#[tokio::test]
async fn a_running_delete_finishes_and_moves_every_post_once() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = setup(&tmp, true, 7).await;
    trash_head(&state, owner, &first).await;
    let second = trashed_head(&state, owner, "entry-2").await;
    let third = trashed_head(&state, owner, "entry-3").await;

    delete_category(&state, &token, "articles").await;
    run_deletions_to_end(&state).await;

    assert!(
        !sakka_db::categories::exists(&state.pool, "news", "articles")
            .await
            .unwrap()
    );
    assert!(!content_dir(&state, "news", "articles").exists());
    assert_eq!(files(&content_dir(&state, "news", "general")).len(), 7);
    assert_trashed_in_general(&state, &first).await;
    assert_trashed_in_general(&state, &second).await;
    assert_trashed_in_general(&state, &third).await;
    let finished = job(&state, "articles").await;
    assert_eq!(finished.state, "finished");
    assert_eq!(finished.moved_to_general, 7);
    let audits: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE action='category.delete'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(audits, 1);
}

#[tokio::test]
async fn another_write_runs_between_two_batches() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token) = setup_without_entry(&tmp, 40).await;
    delete_category(&state, &token, "articles").await;
    let runner = tokio::spawn(super::drive(
        state.clone(),
        Duration::ZERO,
        Duration::from_secs(2),
    ));
    for _ in 0..200 {
        if job(&state, "articles").await.moved_to_general >= 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(job(&state, "articles").await.moved_to_general >= 4);
    create_category(&state, &token, "Fresh").await;
    assert_eq!(job(&state, "articles").await.state, "running");
    runner.abort();
}

#[tokio::test]
async fn a_failed_batch_loses_and_repeats_nothing() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 7).await;
    delete_category(&state, &token, "articles").await;
    assert_eq!(files(&content_dir(&state, "news", "general")).len(), 2);
    crate::mutation_store::test_support::fail_file_commits(&state.pool).await;
    assert!(
        run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("server_error"));
    assert_eq!(stopped.moved_to_general, 2);
    assert_eq!(files(&content_dir(&state, "news", "articles")).len(), 5);
    assert_eq!(files(&content_dir(&state, "news", "general")).len(), 2);
    #[cfg(feature = "sqlite")]
    sqlx::query("DROP TRIGGER fs_http_commit_failure")
        .execute(&state.pool)
        .await
        .unwrap();
    #[cfg(feature = "postgres")]
    sqlx::query("DROP TRIGGER fs_http_commit_failure ON filesystem_mutation_outcomes")
        .execute(&state.pool)
        .await
        .unwrap();
    resume(&state, "articles", owner, "owner").await;
    run_deletions_to_end(&state).await;
    let names = files(&content_dir(&state, "news", "general"));
    assert_eq!(names.len(), 7);
    assert!(files(&content_dir(&state, "news", "articles")).is_empty());
    assert_eq!(
        names
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        7
    );
    assert_eq!(job(&state, "articles").await.moved_to_general, 7);
}

#[tokio::test]
async fn a_new_runner_continues_a_running_delete() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token) = setup_without_entry(&tmp, 7).await;
    delete_category(&state, &token, "articles").await;
    let second = make_state_on(tmp.path(), state.pool.clone(), state.firewall_pool.clone());
    run_deletions_to_end(&second).await;
    assert_eq!(job(&second, "articles").await.state, "finished");
    assert_eq!(files(&content_dir(&second, "news", "general")).len(), 7);
}

#[tokio::test]
async fn losing_write_access_between_batches_stops_the_delete() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 7).await;
    delete_category(&state, &token, "articles").await;
    sakka_db::permissions::delete(&state.pool, owner, "news")
        .await
        .unwrap();
    assert!(
        run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("lost_access"));
    assert_eq!(stopped.stop_detail.as_deref(), Some("owner"));
    assert_eq!(files(&content_dir(&state, "news", "general")).len(), 2);
}

#[tokio::test]
async fn disabling_the_account_between_batches_stops_the_delete() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 7).await;
    let (_, admin) =
        create_test_user(&state.pool, "access-admin", sakka_db::users::Role::Admin).await;
    delete_category(&state, &token, "articles").await;
    let mut request = json_request(
        "PATCH",
        &format!("/admin/users/{owner}/access"),
        &admin,
        serde_json::json!({"disabled": true}),
    );
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            40000,
        ))));
    let answer = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert!(answer.status().is_success(), "{}", answer.status());

    let now = sakka_content::dates::now_seconds();
    assert!(run_once(&state, now).await.unwrap());
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("lost_access"));
    assert_eq!(stopped.stop_detail.as_deref(), Some("owner"));
    assert_eq!(files(&content_dir(&state, "news", "general")).len(), 2);
}

#[tokio::test]
async fn a_deleted_account_stops_the_delete_with_its_name() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 7).await;
    delete_category(&state, &token, "articles").await;
    sakka_db::users::delete(&state.pool, owner).await.unwrap();
    assert!(
        run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("lost_access"));
    assert_eq!(stopped.stop_detail.as_deref(), Some("owner"));
}

#[tokio::test]
async fn resume_by_another_editor_runs_as_that_editor() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 7).await;
    delete_category(&state, &token, "articles").await;
    sakka_db::permissions::delete(&state.pool, owner, "news")
        .await
        .unwrap();
    assert!(
        run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
    let (second, _) = create_test_user(&state.pool, "second", sakka_db::users::Role::User).await;
    sakka_db::permissions::set(&state.pool, second, "news", "author")
        .await
        .unwrap();
    resume(&state, "articles", second, "second").await;
    run_deletions_to_end(&state).await;
    assert_eq!(job(&state, "articles").await.state, "finished");
    let (count, username): (i64, Option<String>) = sqlx::query_as(
        "SELECT COUNT(*),MAX(username) FROM audit_log WHERE action='category.delete'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(username.as_deref(), Some("second"));
}

#[tokio::test]
async fn a_publishing_post_makes_the_delete_wait_then_stop() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = setup(&tmp, false, 5).await;
    // No build starts while this lives, so the publication keeps waiting.
    let _builds = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
    delete_category(&state, &token, "articles").await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(run_once(&state, 1000).await.unwrap());
    let waiting = job(&state, "articles").await;
    assert_eq!(waiting.state, "running");
    assert_eq!(waiting.waiting_since, Some(1000));
    assert_eq!(waiting.moved_to_general, 2);
    assert!(!run_once(&state, 1005).await.unwrap());
    assert!(run_once(&state, 1300).await.unwrap());
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("publishing"));
}

/// A publication can wait without a build, for example when the worker could
/// not open the output. A delete that waits for it starts one.
#[tokio::test]
async fn a_delete_that_waits_for_a_publication_requests_its_build() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = setup(&tmp, false, 5).await;
    delete_category(&state, &token, "articles").await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert!(run_once(&state, 1000).await.unwrap());
    assert_eq!(job(&state, "articles").await.waiting_since, Some(1000));

    state.build_queue.idle().await;
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(waiting, 0);
    run_deletions_to_end(&state).await;
    assert_eq!(job(&state, "articles").await.state, "finished");
}

#[tokio::test]
async fn a_post_created_mid_delete_is_moved() {
    let tmp = TempDir::new().unwrap();
    let (state, _, token) = setup_without_entry(&tmp, 5).await;
    delete_category(&state, &token, "articles").await;
    seed_post_with_file(
        &state.pool,
        &state.project_dir,
        "news",
        "articles",
        "late",
        sqlx::query_scalar("SELECT id FROM users WHERE username='owner'")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        false,
        "public",
    )
    .await;
    run_deletions_to_end(&state).await;
    assert!(
        content_dir(&state, "news", "general")
            .join("late.typ")
            .exists()
    );
    assert_eq!(job(&state, "articles").await.moved_to_general, 6);
}

#[tokio::test]
async fn a_late_post_with_a_moved_slug_stops_the_delete() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 5).await;
    delete_category(&state, &token, "articles").await;
    let moved = files(&content_dir(&state, "news", "general"))
        .into_iter()
        .next()
        .expect("the first batch moved a post")
        .strip_suffix(".typ")
        .unwrap()
        .to_owned();
    seed_post_with_file(
        &state.pool,
        &state.project_dir,
        "news",
        "articles",
        &moved,
        owner,
        false,
        "public",
    )
    .await;
    for _ in 0..10 {
        assert!(
            run_once(&state, sakka_content::dates::now_seconds())
                .await
                .unwrap()
        );
        if job(&state, "articles").await.state == "stopped" {
            break;
        }
    }
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("address_in_use"));
    assert_eq!(stopped.stop_detail.as_deref(), Some(moved.as_str()));
    std::fs::rename(
        content_dir(&state, "news", "articles").join(format!("{moved}.typ")),
        content_dir(&state, "news", "articles").join("post-late.typ"),
    )
    .unwrap();
    sqlx::query(
        "UPDATE posts SET slug='post-late'
         WHERE space='news' AND category='articles' AND slug=$1",
    )
    .bind(&moved)
    .execute(&state.pool)
    .await
    .unwrap();
    resume(&state, "articles", owner, "owner").await;
    run_deletions_to_end(&state).await;
    assert!(
        content_dir(&state, "news", "general")
            .join("post-late.typ")
            .exists()
    );
}

#[tokio::test]
async fn two_deletes_in_one_space_both_finish() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = setup_without_entry(&tmp, 5).await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','other','Other')")
        .execute(&state.pool)
        .await
        .unwrap();
    for index in 0..5 {
        let slug = format!("other-{index}");
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "other",
            &slug,
            owner,
            false,
            "public",
        )
        .await;
    }
    delete_category(&state, &token, "articles").await;
    delete_category(&state, &token, "other").await;
    run_deletions_to_end(&state).await;
    assert_eq!(job(&state, "articles").await.state, "finished");
    assert_eq!(job(&state, "other").await.state, "finished");
    assert_eq!(files(&content_dir(&state, "news", "general")).len(), 10);
}

#[tokio::test]
async fn deleting_the_space_ends_its_delete_quietly() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&state.pool)
        .await
        .unwrap();
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::permissions::set(&state.pool, owner, "news", "author")
        .await
        .unwrap();
    step::set_test_limits(&state.project_dir, BATCH_LIMITS);
    for index in 0..5 {
        let slug = format!("post-{index}");
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            &slug,
            owner,
            false,
            "public",
        )
        .await;
    }
    delete_category(&state, &token, "articles").await;
    sakka_db::spaces::delete(&state.pool, "news").await.unwrap();
    assert!(
        !run_once(&state, sakka_content::dates::now_seconds())
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_trash_collision_stops_the_delete() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = setup(&tmp, true, 5).await;
    trash_head(&state, owner, &first).await;
    seed_post_with_file(
        &state.pool,
        &state.project_dir,
        "news",
        "general",
        "entry",
        owner,
        false,
        "public",
    )
    .await;
    delete_category(&state, &token, "articles").await;
    run_deletions_to_end(&state).await;
    let stopped = job(&state, "articles").await;
    assert_eq!(stopped.state, "stopped");
    assert_eq!(stopped.stop_reason.as_deref(), Some("address_in_use"));
    assert_eq!(stopped.stop_detail.as_deref(), Some("entry"));
}

#[tokio::test]
async fn child_process_takes_the_project_lock() {
    let Ok(dir) = std::env::var("SAKKA_TEST_LOCK_DIR") else {
        return;
    };
    let started = Instant::now();
    let lease = crate::project_lock::source(Path::new(&dir)).expect("the project lock");
    eprintln!("lock after {:?}", started.elapsed());
    drop(lease);
}

#[tokio::test]
async fn another_process_takes_the_project_lock_while_a_delete_runs() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, token) = setup_without_entry(&tmp, 2_000).await;
    step::set_test_limits(&state.project_dir, BatchLimits::DEFAULT);
    delete_category(&state, &token, "articles").await;
    let runner = tokio::spawn(super::drive(
        state.clone(),
        Duration::from_millis(200),
        Duration::from_secs(2),
    ));
    assert_eq!(job(&state, "articles").await.state, "running");

    let module = module_path!()
        .split_once("::")
        .map_or(module_path!(), |(_, path)| path);
    let test = format!("{module}::child_process_takes_the_project_lock");
    let output = tokio::time::timeout(
        Duration::from_secs(60),
        tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([test.as_str(), "--exact", "--test-threads=1", "--nocapture"])
            .env("SAKKA_TEST_LOCK_DIR", &state.project_dir)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "child stdout and stderr:\n{stdout}{stderr}"
    );
    eprintln!("{stderr}");
    assert_eq!(job(&state, "articles").await.state, "running");
    runner.abort();
}

#[cfg(feature = "sqlite")]
#[tokio::test]
async fn sign_in_succeeds_while_a_delete_runs() {
    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let firewall_pool = sakka_db::test_support::firewall_pool().await;
    let state = make_state_on(tmp.path(), pool, firewall_pool);
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&state.pool)
        .await
        .unwrap();
    let (owner, _) = create_test_user(&state.pool, "owner", sakka_db::users::Role::Admin).await;
    sakka_db::permissions::set(&state.pool, owner, "news", "author")
        .await
        .unwrap();
    step::set_test_limits(
        &state.project_dir,
        BatchLimits {
            posts: 50,
            journal_bytes: 2 * 1024 * 1024,
            records: 50,
            // Bounds how long one batch keeps a sign-in waiting for the database.
            time: BatchLimits::DEFAULT.time,
        },
    );
    for index in 0..3_000 {
        let slug = format!("post-{index}");
        seed_post_with_file(
            &state.pool,
            &state.project_dir,
            "news",
            "articles",
            &slug,
            owner,
            false,
            "public",
        )
        .await;
    }
    let token = create_test_user(&state.pool, "requester", sakka_db::users::Role::Admin)
        .await
        .1;
    sakka_db::permissions::set(
        &state.pool,
        sqlx::query_scalar("SELECT id FROM users WHERE username='requester'")
            .fetch_one(&state.pool)
            .await
            .unwrap(),
        "news",
        "author",
    )
    .await
    .unwrap();
    delete_category(&state, &token, "articles").await;
    let runner = tokio::spawn(super::drive(
        state.clone(),
        Duration::from_millis(500),
        Duration::from_secs(2),
    ));
    for _ in 0..20 {
        assert_eq!(login(&state, "owner").await, StatusCode::OK);
    }
    assert_eq!(job(&state, "articles").await.state, "running");
    runner.abort();
}
