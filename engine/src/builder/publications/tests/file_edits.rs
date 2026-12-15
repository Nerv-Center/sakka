//! Real file observations and public builds preserve outside edits and deletions.
//! All project files and output belong to temporary directories.
#![allow(
    clippy::unwrap_in_result,
    reason = "a broken fixture should panic, not return an error the code under test handles"
)]
use crate::builder::BuildQueue;
use crate::builder::publications::tests::posts;
use crate::builder::publications::{file_edits::record_changed_files, post_exports};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::post_documents::{self, PostDocumentState, PostState};
use sakka_db::publications::posts::enqueue_post;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tracing::instrument::WithSubscriber;

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(super) async fn fixture() -> (
    tempfile::TempDir,
    sakka_db::Pool,
    sakka_db::test_support::TestWriter,
    PostDocumentState,
) {
    let tmp = tempfile::TempDir::new().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"https://example.com\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    fs::create_dir_all(tmp.path().join("content/blog/misc")).unwrap();
    let (pool, actor, first) = posts::fixture(tmp.path()).await;
    sqlx::query("UPDATE spaces SET space_type='blog' WHERE slug='news'")
        .execute(&pool)
        .await
        .unwrap();
    (tmp, pool, actor, first)
}

pub(super) async fn build(project: &Path, pool: &sakka_db::Pool) {
    BuildQueue::new(project.into(), project.join("public"), pool.clone())
        .build()
        .await
        .unwrap();
}

pub(super) async fn publish(
    project: &Path,
    pool: &sakka_db::Pool,
    actor: &sakka_db::test_support::TestWriter,
    state: &PostDocumentState,
) {
    enqueue_post(
        pool,
        actor.grant(),
        &state.post_id,
        &state.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    build(project, pool).await;
}

pub(super) fn path(project: &Path) -> PathBuf {
    project.join("content/news/articles/entry.typ")
}

fn edit(path: &Path, body: &str) -> String {
    let source = SourceEnvelope::parse(fs::read_to_string(path).unwrap()).unwrap();
    let mut draft = source.draft();
    draft.body = body.into();
    let raw = source.apply(&draft).unwrap().raw().to_owned();
    fs::write(path, &raw).unwrap();
    raw
}

pub(super) async fn page(project: &Path, slug: &str) -> (StatusCode, String) {
    let response = crate::publication::serve(
        project.join("public"),
        Request::builder()
            .uri(format!("/blogs/news/articles/{slug}/index.html"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn version_rows(
    pool: &sakka_db::Pool,
    post: &str,
) -> Vec<(i64, String, String, Option<i64>)> {
    sqlx::query_as(sakka_db::sq("SELECT version,raw_post,origin,published_by FROM post_document_versions WHERE post_id=$1 ORDER BY version"))
        .bind(post).fetch_all(pool).await.unwrap()
}

async fn publish_without_render(
    project: &Path,
    pool: &sakka_db::Pool,
    actor: &sakka_db::test_support::TestWriter,
    state: &PostDocumentState,
) {
    let (op, overlay) = posts::captured(pool, actor, state).await;
    let generation = uuid::Uuid::new_v4().to_string();
    sakka_db::publications::start(pool, &op.id, &generation)
        .await
        .unwrap();
    let exported = overlay
        .posts
        .iter()
        .map(|input| input.post_id.clone())
        .collect();
    let prepared = post_exports::plan(pool, project, Arc::new(overlay.clone()), &exported)
        .await
        .unwrap();
    post_exports::finalize_plan(project, prepared).unwrap();
    posts::record(pool, &generation, &overlay).await;
    sakka_db::post_exports::finish(pool, &generation)
        .await
        .unwrap();
    sakka_db::publications::succeed(pool, &op.id).await.unwrap();
}

#[tokio::test]
async fn an_unchanged_file_skips_the_publication_queue_lock() {
    let tmp = tempfile::TempDir::new().unwrap();
    let project_path = tmp.path();
    fs::create_dir_all(project_path.join("content/news/articles")).unwrap();
    let pool = sakka_db::test_support::concurrent_pool(project_path).await;
    sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('news','News','blog')")
        .execute(&pool)
        .await
        .unwrap();
    let user = sakka_db::users::create(&pool, "writer", "test", sakka_db::users::Role::User)
        .await
        .unwrap();
    sakka_db::permissions::set(&pool, user, "news", "author")
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(&pool, user).await;
    let first = post_documents::create_document(
        &pool,
        actor.grant(),
        post_documents::CreateDocumentRequest {
            mode: Default::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("entry".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-10-27'\n---\nBody A".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
    publish_without_render(project_path, &pool, &actor, &first).await;
    assert_eq!(
        fs::read_to_string(path(project_path)).unwrap(),
        version_rows(&pool, &first.post_id).await[0].1
    );
    let held = sakka_db::test_support::hold_publication_queue(&pool).await;
    let counted = tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        record_changed_files(&pool, project_path),
    )
    .await;
    assert!(
        matches!(counted, Ok(Ok(0))),
        "unchanged file reconciliation timed out or failed: {counted:?}"
    );
    drop(held);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_file_holding_an_unfinished_export_is_unchanged() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    let before = version_rows(&pool, &first.post_id).await.len();
    assert_eq!(before, 1);
    let mut document = first.document.clone();
    document.body = "Pending export text".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let (op, overlay) = posts::captured(&pool, &actor, &saved).await;
    let captured = overlay
        .posts
        .iter()
        .find(|input| input.post_id == first.post_id)
        .unwrap();
    let generation = uuid::Uuid::new_v4().to_string();
    sakka_db::publications::start(&pool, &op.id, &generation)
        .await
        .unwrap();
    posts::record(&pool, &generation, &overlay).await;
    sakka_db::publications::terminal(&pool, &op.id, "failed", "test")
        .await
        .unwrap();
    let finalized: bool = sqlx::query_scalar(sakka_db::sq(
        "SELECT finalized FROM post_export_generations WHERE generation=$1",
    ))
    .bind(&generation)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!finalized);
    assert_eq!(
        sakka_db::publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );
    fs::write(path(tmp.path()), captured.envelope.raw()).unwrap();
    assert_eq!(record_changed_files(&pool, tmp.path()).await.unwrap(), 0);
    assert_eq!(version_rows(&pool, &first.post_id).await.len(), before);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn an_outside_edit_while_a_publish_is_queued_keeps_the_publish() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    let mut document = first.document.clone();
    document.metadata.visibility = "private".into();
    document.body = "Editor text".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let op = enqueue_post(
        &pool,
        actor.grant(),
        &first.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    edit(&path(tmp.path()), "Outside text");
    build(tmp.path(), &pool).await;
    build(tmp.path(), &pool).await;
    let versions = version_rows(&pool, &first.post_id).await;
    let newest = versions.last().unwrap();
    assert_eq!(fs::read_to_string(path(tmp.path())).unwrap(), newest.1);
    assert!(newest.1.contains("Editor text"));
    assert!(
        versions[..versions.len() - 1]
            .iter()
            .any(|version| version.1.contains("Outside text") && version.2 == "file")
    );
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        sakka_db::publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn an_oversized_file_does_not_fail_the_export() {
    let (tmp, pool, actor, first) = fixture().await;
    publish_without_render(tmp.path(), &pool, &actor, &first).await;
    let mut document = first.document.clone();
    document.body = "Second published text".into();
    let second = post_documents::create_document(
        &pool,
        actor.grant(),
        post_documents::CreateDocumentRequest {
            mode: Default::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("second".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document,
        },
    )
    .await
    .unwrap();
    publish_without_render(tmp.path(), &pool, &actor, &second).await;
    let mut document = second.document.clone();
    document.body = "Second exported text".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &second.post_id,
        &second.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let (_, overlay) = posts::captured(&pool, &actor, &saved).await;
    let oversized = "a".repeat(8 * 1024 * 1024 + 1);
    fs::write(path(tmp.path()), &oversized).unwrap();
    assert_eq!(record_changed_files(&pool, tmp.path()).await.unwrap(), 0);
    assert_eq!(version_rows(&pool, &first.post_id).await.len(), 1);
    let exported = overlay
        .posts
        .iter()
        .map(|input| input.post_id.clone())
        .collect();
    let prepared = post_exports::plan(&pool, tmp.path(), Arc::new(overlay), &exported).await;
    assert!(
        prepared.is_ok(),
        "{}",
        prepared
            .as_ref()
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default()
    );
    post_exports::finalize_plan(tmp.path(), prepared.unwrap()).unwrap();
    assert_eq!(fs::read_to_string(path(tmp.path())).unwrap(), oversized);
    assert!(
        fs::read_to_string(tmp.path().join("content/news/articles/second.typ"))
            .unwrap()
            .contains("Second exported text")
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_disk_edit_goes_live_on_the_next_build() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    edit(&path(tmp.path()), "OutsideVisible");
    build(tmp.path(), &pool).await;
    let (status, text) = page(tmp.path(), "entry").await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("OutsideVisible"));
    assert_eq!(version_rows(&pool, &first.post_id).await.len(), 2);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_deleted_file_unpublishes_the_post() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    let slots = post_documents::list_slots(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    let versions = version_rows(&pool, &first.post_id).await;
    fs::remove_file(path(tmp.path())).unwrap();
    build(tmp.path(), &pool).await;
    let state = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(state.status.state, PostState::Draft);
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::NOT_FOUND);
    assert!(!path(tmp.path()).exists());
    assert_eq!(
        post_documents::list_slots(&pool, &actor.reader(), &first.post_id)
            .await
            .unwrap(),
        slots
    );
    let rows = version_rows(&pool, &first.post_id).await;
    assert_eq!(&rows[..versions.len()], versions.as_slice());
    assert_eq!(rows.last().unwrap().2, "unpublish");
    assert_eq!(rows.last().unwrap().3, None);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_restored_file_republishes_the_post() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    let raw = fs::read_to_string(path(tmp.path())).unwrap();
    fs::remove_file(path(tmp.path())).unwrap();
    build(tmp.path(), &pool).await;
    assert!(!path(tmp.path()).exists());
    fs::write(path(tmp.path()), &raw).unwrap();
    build(tmp.path(), &pool).await;
    let state = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(state.status.state, PostState::Published);
    assert!(
        post_documents::removed_file_ids(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        version_rows(&pool, &first.post_id).await.last().unwrap().2,
        "file"
    );
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::OK);
    assert!(page(tmp.path(), "entry").await.1.contains("Body A"));
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_renamed_file_leaves_the_old_post_unpublished_with_its_draft() {
    let (tmp, pool, actor, first) = fixture().await;
    let mut document = first.document.clone();
    document.body = "Published text".into();
    document.table_sources.clear();
    let first = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    publish(tmp.path(), &pool, &actor, &first).await;
    let mut d = first.document.clone();
    d.body = "Private unpublished work".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        d,
        None,
    )
    .await
    .unwrap();
    fs::rename(
        path(tmp.path()),
        tmp.path().join("content/news/articles/renamed.typ"),
    )
    .unwrap();
    // The watcher records file posts before it starts a build; the build does not.
    sakka_db::posts::sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();
    build(tmp.path(), &pool).await;
    let state = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(state.status.state, PostState::Draft);
    assert_eq!(state.document, saved.document);
    assert!(!path(tmp.path()).exists());
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::NOT_FOUND);
    assert_eq!(page(tmp.path(), "renamed").await.0, StatusCode::OK);
    let plain: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='renamed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plain, 1);
    let heads: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads WHERE slug='renamed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heads, 0);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_file_renamed_on_disk_becomes_a_plain_post_through_the_watcher() {
    let (tmp, pool, actor, first) = fixture().await;
    let mut document = first.document.clone();
    document.body = "Published text".into();
    document.table_sources.clear();
    let first = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    publish(tmp.path(), &pool, &actor, &first).await;
    let mut document = first.document.clone();
    document.body = "Private unpublished work".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    let old = path(tmp.path());
    let new = tmp.path().join("content/news/articles/renamed.typ");
    fs::rename(&old, &new).unwrap();
    crate::watcher::synchronize(&pool, tmp.path())
        .await
        .unwrap();
    build(tmp.path(), &pool).await;
    let plain: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='renamed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plain, 1);
    let state = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(state.status.state, PostState::Draft);
    assert_eq!(state.document, saved.document);
    assert!(!path(tmp.path()).exists());
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::NOT_FOUND);
    assert_eq!(page(tmp.path(), "renamed").await.0, StatusCode::OK);
    let heads: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads WHERE slug='renamed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(heads, 0);
    let reservations: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM post_route_reservations WHERE slug='renamed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reservations, 0);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn an_address_reserved_by_an_old_rename_is_released_by_the_next_build() {
    let (tmp, pool, actor, first) = fixture().await;
    // A renamed file is a plain file post, which cannot load a recorded post's table.
    let mut document = first.document.clone();
    document.body = "Published text".into();
    document.table_sources.clear();
    let first = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    publish(tmp.path(), &pool, &actor, &first).await;
    fs::rename(
        path(tmp.path()),
        tmp.path().join("content/news/articles/renamed.typ"),
    )
    .unwrap();
    sqlx::query(sakka_db::sq(
        "INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES('news','articles','renamed',$1,$2,$3)",
    ))
    .bind(&first.post_id)
    .bind(sakka_content::navigation::routes::portable_key("articles"))
    .bind(sakka_content::navigation::routes::portable_key("renamed"))
    .execute(&pool).await.unwrap();
    build(tmp.path(), &pool).await;
    let reservations: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM post_route_reservations WHERE space='news' AND category='articles' AND slug='renamed'",
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(reservations, 0);
    sakka_db::posts::sync_from_dir(&pool, &tmp.path().join("content"))
        .await
        .unwrap();
    let plain: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='renamed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plain, 1);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn build_skips_an_unparseable_changed_file_and_publishes_the_rest() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    let mut request = post_documents::CreateDocumentRequest {
        mode: Default::default(),
        space: "news".into(),
        category: "articles".into(),
        slug: Some("second".into()),
        title_slug: None,
        request_id: uuid::Uuid::new_v4().to_string(),
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        document: first.document.clone(),
    };
    request.document.body = "SecondInitial".into();
    let second = post_documents::create_document(&pool, actor.grant(), request)
        .await
        .unwrap();
    publish(tmp.path(), &pool, &actor, &second).await;
    fs::write(path(tmp.path()), "---\ntitle='Broken'").unwrap();
    let warnings = LogCapture::default();
    let writer = warnings.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .without_time()
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || writer.clone())
        .finish();
    assert_eq!(
        record_changed_files(&pool, tmp.path())
            .with_subscriber(subscriber)
            .await
            .unwrap(),
        0
    );
    let logged = String::from_utf8(warnings.0.lock().unwrap().clone()).unwrap();
    assert!(
        logged.contains("Post file skipped") && logged.contains("news") && logged.contains("entry")
    );
    let mut d = second.document.clone();
    d.body = "SecondUpdated".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &second.post_id,
        &second.draft_revision,
        d,
        None,
    )
    .await
    .unwrap();
    publish(tmp.path(), &pool, &actor, &saved).await;
    assert!(page(tmp.path(), "second").await.1.contains("SecondUpdated"));
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::OK);
    assert!(page(tmp.path(), "entry").await.1.contains("Body A"));
    assert_eq!(version_rows(&pool, &first.post_id).await.len(), 1);
    assert_eq!(
        fs::read_to_string(path(tmp.path())).unwrap(),
        "---\ntitle='Broken'"
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_file_changed_after_the_check_does_not_fail_the_export() {
    let (tmp, pool, actor, first) = fixture().await;
    let (_, overlay) = posts::captured(&pool, &actor, &first).await;
    fs::write(path(tmp.path()), "Outside change after observation").unwrap();
    let exported = overlay.posts.iter().map(|p| p.post_id.clone()).collect();
    let plan = post_exports::plan(&pool, tmp.path(), Arc::new(overlay), &exported).await;
    assert!(plan.is_ok());
    post_exports::finalize_plan(tmp.path(), plan.unwrap()).unwrap();
    assert_eq!(
        fs::read_to_string(path(tmp.path())).unwrap(),
        "Outside change after observation"
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn publishing_a_removed_post_from_the_editor_writes_its_file_again() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    fs::remove_file(path(tmp.path())).unwrap();
    build(tmp.path(), &pool).await;
    assert!(!path(tmp.path()).exists());
    let state = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    let mut d = state.document.clone();
    d.body = "PublishedAgain".into();
    let saved = post_documents::save_document(
        &pool,
        actor.grant(),
        &first.post_id,
        &state.draft_revision,
        d,
        None,
    )
    .await
    .unwrap();
    publish(tmp.path(), &pool, &actor, &saved).await;
    assert!(
        fs::read_to_string(path(tmp.path()))
            .unwrap()
            .contains("PublishedAgain")
    );
    assert!(
        post_documents::removed_file_ids(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    let (status, text) = page(tmp.path(), "entry").await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("PublishedAgain"));
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_missing_content_folder_records_nothing() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    fs::rename(tmp.path().join("content"), tmp.path().join("content-away")).unwrap();
    assert_eq!(record_changed_files(&pool, tmp.path()).await.unwrap(), 0);
    let rows = version_rows(&pool, &first.post_id).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].2, "editor");
    sakka_db::test_support::cleanup(pool).await;
}
