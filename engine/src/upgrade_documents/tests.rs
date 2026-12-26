//! The startup file upgrade on temporary projects with old-shaped records.
use super::*;
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{
    self, CreateDocumentRequest, PostDocumentState, SaveKind, SaveMode,
};
use sakka_db::test_support::TestWriter;
use std::collections::BTreeSet;
use std::path::PathBuf;

const RAW: &str = "---\ntitle = \"Entry\"\ndate = \"2026-10-27\"\n---\nBody A\n";

async fn project() -> (tempfile::TempDir, sakka_db::Pool, TestWriter) {
    let tmp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("content/news/articles")).unwrap();
    let pool = sakka_db::test_support::pool().await;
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
    (tmp, pool, actor)
}

fn location(slug: &str) -> PostLocation {
    PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: slug.into(),
    }
}

fn path(tmp: &tempfile::TempDir, slug: &str) -> PathBuf {
    tmp.path().join(format!("content/news/articles/{slug}.typ"))
}

async fn create(
    pool: &sakka_db::Pool,
    actor: &TestWriter,
    slug: &str,
    raw: &str,
) -> PostDocumentState {
    post_documents::create_document(
        pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: SaveMode {
                kind: SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "articles".into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(raw.into()).unwrap().draft(),
        },
    )
    .await
    .unwrap()
}

async fn publish(
    pool: &sakka_db::Pool,
    actor: &TestWriter,
    state: &PostDocumentState,
    generation: &str,
    exported: bool,
) {
    let op = sakka_db::publications::posts::enqueue_post(
        pool,
        actor.grant(),
        &state.post_id,
        &state.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    sakka_db::publications::start(pool, &op.id, generation)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(pool, Some(&input))
        .await
        .unwrap();
    let ids = if exported {
        BTreeSet::from([state.post_id.clone()])
    } else {
        BTreeSet::new()
    };
    let mut tx = sakka_db::begin_write(pool).await.unwrap();
    sakka_db::post_exports::record_in(&mut tx, generation, &overlay, &ids)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(pool, generation)
        .await
        .unwrap();
    sakka_db::publications::succeed(pool, &op.id).await.unwrap();
}

async fn live_raw(pool: &sakka_db::Pool, post: &str) -> String {
    sqlx::query_scalar(sakka_db::sq("SELECT v.raw_post FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND v.version=h.live_version WHERE v.post_id=$1"))
        .bind(post).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn an_untouched_adopted_post_becomes_a_file_post_again() {
    let (tmp, pool, actor) = project().await;
    let post = sakka_db::test_support::insert_baseline_head(
        &pool,
        &location("entry"),
        RAW,
        Some(actor.user_id),
        actor.user_id,
    )
    .await;
    std::fs::write(path(&tmp, "entry"), RAW).unwrap();
    post_documents::upgrade_documents(&pool).await.unwrap();
    let report = upgrade_files(&pool, tmp.path()).await;
    assert_eq!(report.released, [location("entry")]);
    assert!(report.written.is_empty());
    assert!(report.recorded.is_empty());
    assert!(report.skipped.is_empty());
    for table in [
        "post_document_heads",
        "post_document_revisions",
        "post_document_versions",
        "post_published_sources",
        "post_route_reservations",
        "post_document_draft_slots",
    ] {
        let count: i64 = sqlx::query_scalar(sakka_db::sq(&format!(
            "SELECT COUNT(*) FROM {table} WHERE post_id=$1"
        )))
        .bind(&post)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    let mut conn = pool.acquire().await.unwrap();
    assert!(
        sakka_db::posts::managed_at_in(&mut conn, "news", "articles", "entry")
            .await
            .unwrap()
            .is_none()
    );
    drop(conn);
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM posts WHERE space='news' AND category='articles' AND slug='entry'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
    assert_eq!(std::fs::read_to_string(path(&tmp, "entry")).unwrap(), RAW);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_published_private_post_gets_its_file_written() {
    let (tmp, pool, actor) = project().await;
    let state = create(
        &pool,
        &actor,
        "private",
        &RAW.replace("date =", "visibility = \"private\"\ndate ="),
    )
    .await;
    publish(&pool, &actor, &state, "generation-a", false).await;
    let report = upgrade_files(&pool, tmp.path()).await;
    assert_eq!(report.written, [location("private")]);
    assert_eq!(
        std::fs::read_to_string(path(&tmp, "private")).unwrap(),
        live_raw(&pool, &state.post_id).await
    );
    assert!(report.recorded.is_empty());
    assert!(report.skipped.is_empty());
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_missing_file_of_an_exported_post_is_left_for_the_build() {
    let (tmp, pool, actor) = project().await;
    let state = create(&pool, &actor, "entry", RAW).await;
    publish(&pool, &actor, &state, "generation-a", true).await;
    let report = upgrade_files(&pool, tmp.path()).await;
    assert!(report.written.is_empty());
    assert!(!path(&tmp, "entry").exists());
    assert_eq!(
        crate::builder::publications::file_edits::record_changed_files(&pool, tmp.path())
            .await
            .unwrap(),
        1
    );
    let removed: bool = sqlx::query_scalar(sakka_db::sq(
        "SELECT file_removed FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(removed);
    let origin: String = sqlx::query_scalar(sakka_db::sq(
        "SELECT origin FROM post_document_versions WHERE post_id=$1 ORDER BY version DESC LIMIT 1",
    ))
    .bind(&state.post_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(origin, "unpublish");
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_stale_file_of_an_unexported_post_is_rewritten_from_the_live_copy() {
    let (tmp, pool, actor) = project().await;
    let first = create(&pool, &actor, "entry", RAW).await;
    let document = SourceEnvelope::parse(RAW.replace("Body A", "Body B"))
        .unwrap()
        .draft();
    let state =
        post_documents::save_document(&pool, actor.grant(), &first.post_id, "1", document, None)
            .await
            .unwrap();
    assert_eq!(state.draft_revision, "2");
    publish(&pool, &actor, &state, "generation-a", false).await;
    let old: String = sqlx::query_scalar(sakka_db::sq(
        "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    ))
    .bind(&state.post_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    std::fs::write(path(&tmp, "entry"), old).unwrap();
    let report = upgrade_files(&pool, tmp.path()).await;
    assert_eq!(report.written, [location("entry")]);
    assert_eq!(
        std::fs::read_to_string(path(&tmp, "entry")).unwrap(),
        live_raw(&pool, &state.post_id).await
    );
    let versions: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT COUNT(*) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(&state.post_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(versions, 1);
    assert!(report.recorded.is_empty());
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_second_start_keeps_an_outside_revert_of_an_exported_post() {
    let (tmp, pool, actor) = project().await;
    let first = create(&pool, &actor, "entry", RAW).await;
    let document = SourceEnvelope::parse(RAW.replace("Body A", "Body B"))
        .unwrap()
        .draft();
    let state =
        post_documents::save_document(&pool, actor.grant(), &first.post_id, "1", document, None)
            .await
            .unwrap();
    publish(&pool, &actor, &state, "generation-a", true).await;
    let old: String = sqlx::query_scalar(sakka_db::sq(
        "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    ))
    .bind(&state.post_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    std::fs::write(path(&tmp, "entry"), &old).unwrap();
    let report = upgrade_files(&pool, tmp.path()).await;
    assert!(report.written.is_empty());
    assert!(report.recorded.is_empty());
    assert_eq!(std::fs::read_to_string(path(&tmp, "entry")).unwrap(), old);
    assert_eq!(
        crate::builder::publications::file_edits::record_changed_files(&pool, tmp.path())
            .await
            .unwrap(),
        1
    );
    assert_eq!(live_raw(&pool, &state.post_id).await, old);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_start_during_a_publication_keeps_the_published_file() {
    let (tmp, pool, actor) = project().await;
    let first = create(&pool, &actor, "entry", RAW).await;
    publish(&pool, &actor, &first, "generation-a", false).await;
    let live = live_raw(&pool, &first.post_id).await;
    let updated = RAW.replace("Body A", "Body B");
    let document = SourceEnvelope::parse(updated.clone()).unwrap().draft();
    let state =
        post_documents::save_document(&pool, actor.grant(), &first.post_id, "1", document, None)
            .await
            .unwrap();
    assert_eq!(state.draft_revision, "2");
    let op = sakka_db::publications::posts::enqueue_post(
        &pool,
        actor.grant(),
        &state.post_id,
        &state.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    sakka_db::publications::start(&pool, &op.id, "generation-b")
        .await
        .unwrap();
    std::fs::write(path(&tmp, "entry"), &updated).unwrap();
    let report = upgrade_files(&pool, tmp.path()).await;
    assert!(report.written.is_empty());
    assert!(report.recorded.is_empty());
    assert_eq!(
        std::fs::read_to_string(path(&tmp, "entry")).unwrap(),
        updated
    );
    assert_eq!(live_raw(&pool, &state.post_id).await, live);
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_file_edited_after_adoption_is_recorded_as_a_new_version() {
    let (tmp, pool, actor) = project().await;
    let post = sakka_db::test_support::insert_baseline_head(
        &pool,
        &location("entry"),
        RAW,
        Some(actor.user_id),
        actor.user_id,
    )
    .await;
    let edited = RAW.replace("Body A", "Body edited on disk");
    std::fs::write(path(&tmp, "entry"), &edited).unwrap();
    post_documents::upgrade_documents(&pool).await.unwrap();
    let report = upgrade_files(&pool, tmp.path()).await;
    assert_eq!(report.recorded, [location("entry")]);
    assert!(report.released.is_empty());
    assert!(report.written.is_empty());
    let live: Option<i64> = sqlx::query_scalar(sakka_db::sq(
        "SELECT live_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(live, Some(2));
    let versions: Vec<(i64, String, String)> = sqlx::query_as(sakka_db::sq("SELECT version,origin,raw_post FROM post_document_versions WHERE post_id=$1 ORDER BY version"))
        .bind(&post).fetch_all(&pool).await.unwrap();
    assert_eq!(versions[0].1, "legacy");
    assert_eq!(versions[1], (2, "file".into(), edited));
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn unsupported_blog_files_are_listed_and_startup_continues() {
    let (tmp, pool, _) = project().await;
    std::fs::write(
        path(&tmp, "broken"),
        "---\ntitle = \"Broken\"\nno closing\n",
    )
    .unwrap();
    std::fs::write(path(&tmp, "fine"), RAW).unwrap();
    let report = upgrade_files(&pool, tmp.path()).await;
    assert_eq!(
        report.unsupported,
        [(
            "content/news/articles/broken.typ".into(),
            "This post's settings block does not end with a line of exactly ---".into()
        )]
    );
    assert!(report.skipped.is_empty());
    sakka_db::test_support::cleanup(pool).await;
}
