//! Category changes retain editor identities, public sources and Trash addresses.
//! Export receipts stand in for builds; these tests do not write content files.
use crate::content_references::{self as references, ReferenceState};
use crate::post_documents::{self, CreateDocumentRequest, DocumentError, PostDocumentState};
use crate::publications::posts::{
    enqueue_post, list_published_inputs, tests::public_output_tests::publish,
};
use crate::test_support::{TestWriter, cleanup};
use crate::{Pool, sq};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_content::navigation::routes::portable_key;

pub(super) async fn create(p: &Pool, a: &TestWriter, slug: &str) -> PostDocumentState {
    post_documents::create_document(
        p,
        a.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-11-13'\n---\nBody".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap()
}

pub(super) async fn fixture() -> (Pool, TestWriter, PostDocumentState) {
    let p = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News'),('other','Other')")
        .execute(&p)
        .await
        .unwrap();
    sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','articles','Articles')")
        .execute(&p)
        .await
        .unwrap();
    let a = crate::test_support::writer(
        &p,
        crate::users::create(&p, "author", "test", crate::users::Role::Admin)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(&p, a.user_id, "news", "author")
        .await
        .unwrap();
    let first = create(&p, &a, "entry").await;
    publish(&p, &a, &first.post_id, &first.draft_revision, "first").await;
    (p, a, first)
}

pub(super) async fn assert_head(p: &Pool, post: &str, category: &str) {
    let head: (String, String) = sqlx::query_as(sq(
        "SELECT category,category_key FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap();
    assert_eq!(head, (category.into(), portable_key(category)));
}

async fn rows(p: &Pool, category: &str) -> Vec<String> {
    sqlx::query_scalar(sq(
        "SELECT slug FROM posts WHERE space='news' AND category=$1 ORDER BY slug",
    ))
    .bind(category)
    .fetch_all(p)
    .await
    .unwrap()
}

async fn assert_unchanged(p: &Pool, first: &PostDocumentState) {
    assert!(
        crate::categories::exists(p, "news", "articles")
            .await
            .unwrap()
    );
    assert!(
        !crate::categories::exists(p, "news", "stories")
            .await
            .unwrap()
    );
    assert_head(p, &first.post_id, "articles").await;
    assert_eq!(rows(p, "articles").await, vec!["entry"]);
    assert!(rows(p, "stories").await.is_empty());
}

pub(super) async fn trash(p: &Pool, a: &TestWriter, first: &PostDocumentState) {
    let op = crate::publications::posts::enqueue_post_removal(
        p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    crate::publications::start(p, &op.id, &op.id).await.unwrap();
    let overlay = list_published_inputs(p, None).await.unwrap();
    let mut tx = p.begin().await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        &op.id,
        &overlay,
        &overlay.posts.iter().map(|i| i.post_id.clone()).collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(p, &op.id).await.unwrap();
    crate::publications::succeed(p, &op.id).await.unwrap();
    crate::post_exports::retain_active(p, Some(&op.id))
        .await
        .unwrap();
}

#[tokio::test]
async fn renaming_a_category_moves_its_drafts_and_live_copies() {
    let (p, a, first) = fixture().await;
    let draft = create(&p, &a, "draft").await;
    sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES('news','ARTICLES','entry',$1,'articles','entry'),('news','stories','held',$1,'stories','held')"))
        .bind(&first.post_id).execute(&p).await.unwrap();
    sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES('news','articles','held',$1,'articles','held')"))
        .bind(&draft.post_id).execute(&p).await.unwrap();
    sqlx::query(sq(
        "UPDATE post_document_heads SET address_follows_title=TRUE WHERE post_id=$1",
    ))
    .bind(&draft.post_id)
    .execute(&p)
    .await
    .unwrap();
    let raw = "---\ntitle='Legacy'\ndate='2026-11-13'\n---\nLegacy body";
    let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
        .unwrap()
        .0;
    crate::posts::upsert(
        &p,
        &crate::posts::row_from_fm(
            "news",
            "articles",
            "legacy",
            &fm,
            std::path::Path::new(""),
            Some(a.user_id),
        ),
    )
    .await
    .unwrap();

    let result = crate::categories::rename(&p, "news", "articles", "stories").await;
    assert!(result.is_ok(), "category rename failed: {result:?}");
    for post in [&first.post_id, &draft.post_id] {
        assert_head(&p, post, "stories").await;
    }
    let follows: bool = sqlx::query_scalar(sq(
        "SELECT address_follows_title FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&draft.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(follows, "category rename changed title-following behavior");
    let source: (String, String) = sqlx::query_as(sq(
        "SELECT category,input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(source.0, "stories");
    let input: PublishedPostInput = serde_json::from_str(&source.1).unwrap();
    assert_eq!(input.location.category, "stories");
    input.validate().unwrap();
    let inputs = list_published_inputs(&p, None).await.unwrap();
    assert_eq!(
        inputs
            .posts
            .iter()
            .find(|i| i.post_id == first.post_id)
            .unwrap()
            .location
            .category,
        "stories"
    );
    let reservations: Vec<(String, String)> = sqlx::query_as(sq(
        "SELECT category,slug FROM post_route_reservations WHERE post_id=$1 ORDER BY category,slug",
    ))
    .bind(&first.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(
        reservations,
        vec![
            ("stories".into(), "entry".into()),
            ("stories".into(), "held".into())
        ]
    );
    let retained: Vec<(String, String)> = sqlx::query_as(sq(
        "SELECT category,slug FROM post_route_reservations WHERE post_id=$1",
    ))
    .bind(&draft.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(retained, vec![("articles".into(), "held".into())]);
    assert_eq!(rows(&p, "stories").await, vec!["draft", "entry", "legacy"]);
    assert!(rows(&p, "articles").await.is_empty());
    let mut conn = p.acquire().await.unwrap();
    for slug in ["entry", "draft", "legacy"] {
        assert!(
            crate::posts::managed_at_in(&mut conn, "news", "articles", slug)
                .await
                .unwrap()
                .is_none()
        );
    }
    drop(conn);
    cleanup(p).await;
}

#[tokio::test]
async fn a_trashed_record_no_longer_freezes_its_category() {
    let (p, a, first) = fixture().await;
    trash(&p, &a, &first).await;
    let reference = references::owned(
        &p,
        "post",
        "news",
        "articles",
        "entry",
        ReferenceState::Trashed,
    )
    .await
    .unwrap()
    .unwrap();
    let result = crate::categories::rename(&p, "news", "articles", "stories").await;
    assert!(result.is_ok(), "trashed category rename failed: {result:?}");
    assert_head(&p, &first.post_id, "stories").await;
    let deleted: Option<i64> = sqlx::query_scalar(sq(
        "SELECT deleted_at FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(deleted.is_some());
    let moved = references::owned(
        &p,
        "post",
        "news",
        "stories",
        "entry",
        ReferenceState::Trashed,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(moved.key, reference.key);
    assert_eq!(moved.owner_key, reference.owner_key);
    assert!(
        references::owned(
            &p,
            "post",
            "news",
            "articles",
            "entry",
            ReferenceState::Trashed
        )
        .await
        .unwrap()
        .is_none()
    );
    post_documents::restore_revision(&p, a.grant(), &first.post_id, "1", "1")
        .await
        .unwrap();
    assert_eq!(rows(&p, "stories").await, vec!["entry"]);
    assert_eq!(
        references::owned(
            &p,
            "post",
            "news",
            "stories",
            "entry",
            ReferenceState::Active
        )
        .await
        .unwrap()
        .unwrap()
        .key,
        reference.key
    );
    cleanup(p).await;
}

#[tokio::test]
async fn category_changes_wait_while_a_post_is_publishing() {
    let (p, a, first) = fixture().await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    for building in [false, true] {
        if building {
            crate::publications::start(&p, &op.id, "building")
                .await
                .unwrap();
        }
        let error = crate::categories::rename(&p, "news", "articles", "stories")
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("A post in this category is being published. Try again in a moment."),
            "{error}"
        );
        let error = crate::posts::move_category_posts(&p, "news", "articles", "news", "stories")
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("A post in this category is being published. Try again in a moment."),
            "{error}"
        );
        assert_unchanged(&p, &first).await;
        let error = crate::categories::delete(&p, "news", "articles")
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("A post in this category is being published. Try again in a moment."),
            "{error}"
        );
    }
    cleanup(p).await;
}

#[tokio::test]
async fn renaming_a_category_moves_an_adopted_legacy_posts_public_copy() {
    let (p, a, _) = fixture().await;
    let from = crate::post_documents::PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let raw = "---\ntitle='Legacy'\ndate='2026-10-27'\n---\nLegacy body";
    let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
        .unwrap()
        .0;
    crate::posts::upsert(
        &p,
        &crate::posts::row_from_fm(
            "news",
            "articles",
            "legacy",
            &fm,
            std::path::Path::new(""),
            Some(a.user_id),
        ),
    )
    .await
    .unwrap();
    let post =
        crate::test_support::insert_baseline_head(&p, &from, raw, Some(a.user_id), a.user_id).await;
    let before: (Option<i64>, i64, String) = sqlx::query_as(sq("SELECT h.published_revision,r.revision,r.source_hash FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.post_id=$1"))
        .bind(&post).fetch_one(&p).await.unwrap();
    assert_eq!(before.0, None);
    let result = crate::categories::rename(&p, "news", "articles", "stories").await;
    assert!(result.is_ok(), "adopted category rename failed: {result:?}");
    let inputs = list_published_inputs(&p, None).await.unwrap();
    assert_eq!(
        inputs
            .posts
            .iter()
            .find(|i| i.post_id == post)
            .unwrap()
            .location
            .category,
        "stories"
    );
    assert!(
        !inputs
            .posts
            .iter()
            .any(|i| i.post_id == post && i.location.category == "articles")
    );
    let after: (i64, String, String) = sqlx::query_as(sq("SELECT r.revision,r.category,r.source_hash FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.post_id=$1"))
        .bind(&post).fetch_one(&p).await.unwrap();
    assert!(after.0 > before.1);
    assert_eq!(after.1, "stories");
    assert_eq!(after.2, before.2);
    cleanup(p).await;
}

#[tokio::test]
async fn renaming_onto_an_address_another_post_holds_is_refused() {
    let (p, a, first) = fixture().await;
    let other = create(&p, &a, "other").await;
    sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id,category_key,slug_key) VALUES('news','stories','entry',$1,'stories','entry')"))
        .bind(&other.post_id).execute(&p).await.unwrap();
    let error = crate::categories::rename(&p, "news", "articles", "stories")
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("A post already exists at one of the new addresses"),
        "{error}"
    );
    assert_head(&p, &first.post_id, "articles").await;
    assert_head(&p, &other.post_id, "articles").await;
    assert_eq!(rows(&p, "articles").await, vec!["entry", "other"]);
    assert!(rows(&p, "stories").await.is_empty());
    assert!(
        crate::categories::exists(&p, "news", "articles")
            .await
            .unwrap()
    );
    assert!(
        !crate::categories::exists(&p, "news", "stories")
            .await
            .unwrap()
    );
    cleanup(p).await;
}

#[tokio::test]
async fn moving_category_posts_to_another_space_refuses_records() {
    let (p, _, first) = fixture().await;
    let error = crate::posts::move_category_posts(&p, "news", "articles", "other", "general")
        .await
        .unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<DocumentError>(),
            Some(DocumentError::CrossSpaceMove)
        ),
        "wrong refusal: {error:?}"
    );
    assert_unchanged(&p, &first).await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE space='other'")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(count, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn renaming_a_category_leaves_the_reservation_of_a_post_that_moved_away() {
    let (p, a, _) = fixture().await;
    let first = create(&p, &a, "about").await;
    publish(&p, &a, &first.post_id, &first.draft_revision, "about-first").await;
    // An unfinished export still holds the former public address.
    let retained = list_published_inputs(&p, None).await.unwrap();
    let mut receipt = p.begin().await.unwrap();
    crate::post_exports::record_in(
        &mut receipt,
        "retained-about",
        &retained,
        &retained
            .posts
            .iter()
            .map(|input| input.post_id.clone())
            .collect(),
    )
    .await
    .unwrap();
    receipt.commit().await.unwrap();
    let mut tx = references::begin_write(&p).await.unwrap();
    let mut row = crate::posts::read_move_row_in(&mut tx, &first.location)
        .await
        .unwrap();
    row.slug = "about-us".into();
    crate::posts::relocate_in(&mut tx, "news", "articles", "about", &row)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    publish(&p, &a, &first.post_id, &first.draft_revision, "about-moved").await;
    let before: Vec<String> = sqlx::query_scalar(sq("SELECT slug FROM post_route_reservations WHERE post_id=$1 AND category='articles' ORDER BY slug"))
        .bind(&first.post_id).fetch_all(&p).await.unwrap();
    assert_eq!(before, vec!["about", "about-us"]);
    crate::categories::rename(&p, "news", "articles", "stories")
        .await
        .unwrap();
    let reservations: Vec<(String, String)> = sqlx::query_as(sq(
        "SELECT category,slug FROM post_route_reservations WHERE post_id=$1 ORDER BY category,slug",
    ))
    .bind(&first.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert_eq!(
        reservations,
        vec![
            ("articles".into(), "about".into()),
            ("stories".into(), "about-us".into())
        ],
        "a reservation followed a different address than its post"
    );
    assert_head(&p, &first.post_id, "stories").await;
    let source: (String, String) = sqlx::query_as(sq(
        "SELECT category,slug FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(source, ("stories".into(), "about-us".into()));
    cleanup(p).await;
}

/// The draft rows of a category are its posts that readers have no version of.
#[tokio::test]
async fn draft_slugs_are_the_unpublished_posts_of_the_category() {
    let (p, a, _published) = fixture().await;
    create(&p, &a, "unpublished").await;
    let mut conn = p.acquire().await.unwrap();
    let drafts = super::draft_slugs_in_category_in(&mut conn, "news", "articles")
        .await
        .unwrap();
    assert_eq!(
        drafts,
        std::collections::HashSet::from(["unpublished".to_owned()])
    );
    let elsewhere = super::draft_slugs_in_category_in(&mut conn, "news", "other")
        .await
        .unwrap();
    assert!(elsewhere.is_empty(), "{elsewhere:?}");
    drop(conn);
    cleanup(p).await;
}
