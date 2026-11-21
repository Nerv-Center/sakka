//! File opening and first-save persistence through the real database store.
//! Fixtures keep the indexed file separate from the edited draft.
use super::*;
use sakka_content::content::published_inputs::PublishedPostInput;

async fn fixture() -> (Pool, crate::test_support::TestWriter) {
    let (p, a) = crate::post_documents::tests::fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    (p, a)
}

fn location() -> PostLocation {
    PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "file".into(),
    }
}

async fn index(p: &Pool, a: &crate::test_support::TestWriter, raw: &str) {
    let (fm, _) = sakka_content::content::frontmatter::parse_frontmatter(raw).unwrap();
    let row = crate::posts::row_from_fm(
        "news",
        "articles",
        "file",
        &fm,
        std::path::Path::new(""),
        Some(a.user_id),
    );
    crate::posts::upsert(p, &row).await.unwrap();
}

async fn first_save(
    p: &Pool,
    a: &crate::test_support::TestWriter,
    raw: &str,
    request_id: &str,
    expected: &str,
    document: DocumentDraft,
) -> Result<PostDocumentState, DocumentError> {
    create_from_file(
        p,
        a.grant(),
        CreateFromFileRequest {
            draft_session_id: request_id.into(),
            location: location(),
            file_raw: raw.into(),
            expected_source_hash: expected.into(),
            request_id: request_id.into(),
            mode: SaveMode::default(),
            document,
        },
    )
    .await
}

async fn save(p: &Pool, a: &crate::test_support::TestWriter, raw: &str) -> PostDocumentState {
    let mut document = SourceEnvelope::parse(raw.into()).unwrap().draft();
    document.body = "Edited draft".into();
    first_save(
        p,
        a,
        raw,
        &uuid::Uuid::new_v4().to_string(),
        &storage::hash(raw.as_bytes()),
        document,
    )
    .await
    .unwrap()
}

async fn published(p: &Pool, id: &str) -> PublishedPostInput {
    let json: Option<String> = sqlx::query_scalar(crate::sq(
        "SELECT input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(id)
    .fetch_optional(p)
    .await
    .unwrap();
    assert!(json.is_some(), "the file must have a published source");
    serde_json::from_str(&json.unwrap()).unwrap()
}

#[tokio::test]
async fn opening_a_file_post_creates_nothing() {
    let (p, a) = fixture().await;
    index(&p, &a, RAW).await;
    assert!(
        find_by_location(&p, &a.reader(), &location())
            .await
            .unwrap()
            .is_none()
    );
    let selected = select_source(&p, &a.reader(), &location()).await.unwrap();
    match selected {
        SourceSelection::Legacy(guard) => guard.finish().await.unwrap(),
        _ => panic!("expected file"),
    }
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(heads, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_records_the_file_as_the_live_copy_for_every_visibility() {
    for visibility in ["public", "unlisted", "private"] {
        let (p, a) = fixture().await;
        let raw = RAW.replace(
            "custom = 17",
            &format!("visibility = \"{visibility}\"\ncustom = 17"),
        );
        index(&p, &a, &raw).await;
        let state = save(&p, &a, &raw).await;
        assert_eq!(state.published_revision.as_deref(), Some("1"));
        assert_eq!(state.draft_revision, "2");
        assert_eq!(state.document.body, "Edited draft");
        assert!(state.status.draft_differs);
        assert_eq!(published(&p, &state.post_id).await.envelope.raw(), raw);
        let version: (String, String, bool, Option<i64>, Option<String>) = sqlx::query_as(crate::sq("SELECT origin,raw_post,draft,published_by,note FROM post_document_versions WHERE post_id=$1 AND version=1")).bind(&state.post_id).fetch_one(&p).await.unwrap();
        assert_eq!(version, ("legacy".into(), raw, false, None, None));
        let head: (Option<i64>, Option<String>, Option<i64>, Option<i64>, bool) = sqlx::query_as(crate::sq("SELECT legacy_baseline_revision,legacy_baseline_hash,live_version,base_version,address_follows_title FROM post_document_heads WHERE post_id=$1")).bind(&state.post_id).fetch_one(&p).await.unwrap();
        assert_eq!(head, (None, None, Some(1), Some(1), false));
        let reserved: i64 = sqlx::query_scalar(crate::sq(
            "SELECT COUNT(*) FROM post_route_reservations WHERE post_id=$1",
        ))
        .bind(&state.post_id)
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(reserved, 1);
        cleanup(p).await;
    }
}

#[tokio::test]
async fn first_save_refuses_when_the_file_changed_since_open() {
    let (p, a) = fixture().await;
    let result = first_save(
        &p,
        &a,
        RAW,
        &uuid::Uuid::new_v4().to_string(),
        "different",
        request().document,
    )
    .await;
    assert!(matches!(result, Err(DocumentError::FileChanged)));
    assert_eq!(count(&p).await, 0);
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(heads, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_of_a_private_post_keeps_it_readable_to_its_readers() {
    let (p, a) = fixture().await;
    let raw = RAW.replace("custom = 17", "visibility = \"private\"\ncustom = 17");
    index(&p, &a, &raw).await;
    let before = format!("{:?}", crate::posts::list_all(&p, 10, 0).await.unwrap());
    let state = save(&p, &a, &raw).await;
    assert_eq!(
        format!("{:?}", crate::posts::list_all(&p, 10, 0).await.unwrap()),
        before
    );
    assert_eq!(published(&p, &state.post_id).await.envelope.raw(), raw);
    cleanup(p).await;
}

#[tokio::test]
async fn a_second_first_save_with_the_same_request_returns_the_same_record() {
    let (p, a) = fixture().await;
    let id = uuid::Uuid::new_v4().to_string();
    let expected = storage::hash(RAW.as_bytes());
    let mut document = request().document;
    document.body = "First edit".into();
    let first = first_save(&p, &a, RAW, &id, &expected, document.clone())
        .await
        .unwrap();
    let mut later = first.document.clone();
    later.body = "Later edit".into();
    save_document(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        later,
        None,
    )
    .await
    .unwrap();
    let repeated = first_save(&p, &a, RAW, &id, &expected, document)
        .await
        .unwrap();
    assert_eq!(repeated, first);
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_keeps_a_draft_file_off_the_public_site() {
    let (p, a) = fixture().await;
    let raw = RAW.replace("custom = 17", "draft = true\ncustom = 17");
    index(&p, &a, &raw).await;
    let state = save(&p, &a, &raw).await;
    let input = published(&p, &state.post_id).await;
    assert_eq!(input.envelope.raw(), raw);
    assert!(input.envelope.metadata().draft);
    let draft: bool = sqlx::query_scalar(crate::sq(
        "SELECT draft FROM post_document_versions WHERE post_id=$1 AND version=1",
    ))
    .bind(&state.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(draft);
    assert_eq!(state.status.state, PostState::Draft);
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_keeps_the_date_of_a_future_dated_file() {
    let (p, a) = fixture().await;
    let due = sakka_content::dates::utc_rfc3339(
        sakka_content::dates::now() + jiff::SignedDuration::from_hours(24),
    );
    let raw = RAW.replace(
        "custom = 17",
        &format!("publish_at = \"{due}\"\ncustom = 17"),
    );
    index(&p, &a, &raw).await;
    let state = save(&p, &a, &raw).await;
    let schedules: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_schedules")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(schedules, 0);
    assert_eq!(state.status.state, PostState::Scheduled);
    let publish_at: Option<String> = sqlx::query_scalar(
        "SELECT publish_at FROM posts WHERE space='news' AND category='articles' AND slug='file'",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(publish_at.as_deref(), Some(due.as_str()));
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_of_a_file_without_a_posts_row_writes_one() {
    let (p, a) = fixture().await;
    let state = save(&p, &a, RAW).await;
    let rows = crate::posts::list_all(&p, 10, 0).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Original");
    assert_eq!(state.live_version, Some(1));
    cleanup(p).await;
}

#[tokio::test]
async fn a_first_save_after_another_first_save_conflicts() {
    let (p, a) = fixture().await;
    save(&p, &a, RAW).await;
    let result = first_save(
        &p,
        &a,
        RAW,
        &uuid::Uuid::new_v4().to_string(),
        &storage::hash(RAW.as_bytes()),
        request().document,
    )
    .await;
    assert!(matches!(result, Err(DocumentError::Conflict)));
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_with_an_unchanged_document_keeps_revision_one() {
    let (p, a) = fixture().await;
    let state = first_save(
        &p,
        &a,
        RAW,
        &uuid::Uuid::new_v4().to_string(),
        &storage::hash(RAW.as_bytes()),
        request().document,
    )
    .await
    .unwrap();
    assert_eq!(state.draft_revision, "1");
    assert_eq!(count(&p).await, 1);
    assert!(!state.status.draft_differs);
    let slot: i64 = sqlx::query_scalar(crate::sq(
        "SELECT revision FROM post_document_draft_slots WHERE post_id=$1 AND slot=1",
    ))
    .bind(&state.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(slot, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn a_replayed_first_save_with_a_different_request_hash_conflicts() {
    let (p, a) = fixture().await;
    let id = uuid::Uuid::new_v4().to_string();
    let expected = source_hash(RAW);
    let document = request().document;
    first_save(&p, &a, RAW, &id, &expected, document.clone())
        .await
        .unwrap();
    let mut changed = document;
    changed.body = "Different request".into();
    assert!(matches!(
        first_save(&p, &a, RAW, &id, &expected, changed).await,
        Err(DocumentError::Conflict)
    ));
    assert_eq!(count(&p).await, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn first_save_keeps_the_indexed_owner_and_attributes_the_capture_to_the_actor() {
    let (p, a) = fixture().await;
    let owner = crate::users::create(&p, "file-author", "test", crate::users::Role::User)
        .await
        .unwrap();
    index(&p, &a, RAW).await;
    sqlx::query(crate::sq("UPDATE posts SET author_id=$1"))
        .bind(owner)
        .execute(&p)
        .await
        .unwrap();
    let state = save(&p, &a, RAW).await;
    let attribution: (Option<i64>, i64) = sqlx::query_as(crate::sq("SELECT h.owner_id,r.created_by FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=1 WHERE h.post_id=$1"))
        .bind(&state.post_id).fetch_one(&p).await.unwrap();
    assert_ne!(owner, a.user_id);
    assert_eq!(attribution, (Some(owner), a.user_id));
    cleanup(p).await;
}
