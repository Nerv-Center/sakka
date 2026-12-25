//! Record relocation preserves address-bound identity and publication inputs.
//! These database checks use export receipts without writing source files.
use crate::content_references::{self as references, ReferenceState};
use crate::post_documents::{
    self, CreateDocumentRequest, DocumentError, PostDocumentState, PostLocation,
};
use crate::posts::{PostRow, relocate_in};
use crate::publications::posts::{enqueue_post, tests::public_output_tests::publish};
use crate::test_support::{TestWriter, cleanup};
use crate::{Pool, sq};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_content::navigation::routes::portable_key;

async fn fixture() -> (Pool, TestWriter, PostDocumentState) {
    let p = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News'),('other','Other')")
        .execute(&p)
        .await
        .unwrap();
    let a = crate::test_support::writer(
        &p,
        crate::users::create(&p, "author", "test", crate::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    crate::permissions::set(&p, a.user_id, "news", "author")
        .await
        .unwrap();
    let first = post_documents::create_document(
        &p,
        a.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("entry".into()),
            title_slug: None,
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            request_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-11-13'\n---\nBody".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap();
    publish(&p, &a, &first.post_id, &first.draft_revision, "first").await;
    (p, a, first)
}

fn destination(first: &PostDocumentState) -> PostLocation {
    PostLocation {
        category: "features".into(),
        slug: "moved".into(),
        ..first.location.clone()
    }
}

async fn row_at(p: &Pool, at: &PostLocation) -> Option<PostRow> {
    sqlx::query_as(sq(
        "SELECT * FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&at.space)
    .bind(&at.category)
    .bind(&at.slug)
    .fetch_optional(p)
    .await
    .unwrap()
}

async fn relocate(p: &Pool, from: &PostLocation, to: &PostLocation) -> anyhow::Result<()> {
    let mut row = row_at(p, from).await.unwrap();
    row.space = to.space.clone();
    row.category = to.category.clone();
    row.slug = to.slug.clone();
    let mut tx = references::begin_write(p).await.unwrap();
    let result = relocate_in(&mut tx, &from.space, &from.category, &from.slug, &row).await;
    if result.is_ok() {
        tx.commit().await.unwrap();
    } else {
        tx.rollback().await.unwrap();
    }
    result
}

async fn source(p: &Pool, post: &str) -> (String, String, String, String) {
    sqlx::query_as(sq(
        "SELECT space,category,slug,input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap()
}

async fn share(p: &Pool, a: &TestWriter, at: &PostLocation) {
    sqlx::query(sq(
        "INSERT INTO post_shares(space_slug,category_slug,post_slug,user_id) VALUES($1,$2,$3,$4)",
    ))
    .bind(&at.space)
    .bind(&at.category)
    .bind(&at.slug)
    .bind(a.user_id)
    .execute(p)
    .await
    .unwrap();
}

async fn share_at(p: &Pool, at: &PostLocation) -> i64 {
    sqlx::query_scalar(sq("SELECT COUNT(*) FROM post_shares WHERE space_slug=$1 AND category_slug=$2 AND post_slug=$3"))
        .bind(&at.space).bind(&at.category).bind(&at.slug).fetch_one(p).await.unwrap()
}

#[tokio::test]
async fn moving_a_published_record_keeps_shares_contributors_children_and_references() {
    let (p, a, first) = fixture().await;
    let to = destination(&first);
    share(&p, &a, &first.location).await;
    sqlx::query(sq("INSERT INTO post_contributors(space,category,slug,identity,user_id,first_seen,last_seen) VALUES('news','articles','entry','author',$1,0,0)"))
        .bind(a.user_id).execute(&p).await.unwrap();
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime,parent_category,parent_slug) VALUES('news','articles','child','Child','2026-11-13',0,'articles','entry')")
        .execute(&p).await.unwrap();
    let mut tx = references::begin_write(&p).await.unwrap();
    references::ensure_owned(&mut tx, "post", "news", "articles", "entry")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let before = references::owned(
        &p,
        "post",
        "news",
        "articles",
        "entry",
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();

    let result = relocate(&p, &first.location, &to).await;
    assert!(result.is_ok(), "record relocation failed: {result:?}");
    assert_eq!(share_at(&p, &to).await, 1);
    let contributor: (String, String, String) =
        sqlx::query_as("SELECT space,category,slug FROM post_contributors WHERE identity='author'")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(
        contributor,
        (to.space.clone(), to.category.clone(), to.slug.clone())
    );
    let parent: (String, String) =
        sqlx::query_as("SELECT parent_category,parent_slug FROM posts WHERE slug='child'")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(parent, (to.category.clone(), to.slug.clone()));
    let after = references::owned(
        &p,
        "post",
        &to.space,
        &to.category,
        &to.slug,
        ReferenceState::Active,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(after.key, before.key);
    assert!(
        references::owned(
            &p,
            "post",
            "news",
            "articles",
            "entry",
            ReferenceState::Active
        )
        .await
        .unwrap()
        .is_none()
    );
    let head: (String,String,String,String,String,bool) = sqlx::query_as(sq("SELECT space,category,slug,category_key,slug_key,address_follows_title FROM post_document_heads WHERE post_id=$1"))
        .bind(&first.post_id).fetch_one(&p).await.unwrap();
    assert_eq!(
        head,
        (
            to.space.clone(),
            to.category.clone(),
            to.slug.clone(),
            portable_key(&to.category),
            portable_key(&to.slug),
            false
        )
    );
    let live = source(&p, &first.post_id).await;
    assert_eq!(
        (&live.0, &live.1, &live.2),
        (&to.space, &to.category, &to.slug)
    );
    let input: PublishedPostInput = serde_json::from_str(&live.3).unwrap();
    assert_eq!(input.location, to);
    input.validate().unwrap();
    let reservations: Vec<(String, String)> = sqlx::query_as(sq(
        "SELECT category,slug FROM post_route_reservations WHERE post_id=$1 ORDER BY category,slug",
    ))
    .bind(&first.post_id)
    .fetch_all(&p)
    .await
    .unwrap();
    assert!(reservations.contains(&(to.category.clone(), to.slug.clone())));
    assert!(reservations.contains(&(first.location.category.clone(), first.location.slug.clone())));
    assert!(row_at(&p, &first.location).await.is_none());
    assert!(row_at(&p, &to).await.is_some());
    cleanup(p).await;
}

#[tokio::test]
async fn relocating_onto_a_legacy_posts_row_is_address_in_use() {
    let (p, a, first) = fixture().await;
    let draft = post_documents::create_document(
        &p,
        a.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: "articles".into(),
            slug: Some("draft".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: first.document.clone(),
        },
    )
    .await
    .unwrap();
    assert!(draft.published_revision.is_none());
    assert!(draft.live_version.is_none());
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
    let snapshot = "SELECT category,slug,title,draft,CAST(tags AS TEXT),author_id,file_mtime,visibility FROM posts WHERE space='news' ORDER BY category,slug";
    let before: Vec<(
        String,
        String,
        String,
        bool,
        String,
        Option<i64>,
        i64,
        String,
    )> = sqlx::query_as(snapshot).fetch_all(&p).await.unwrap();
    let to = PostLocation {
        slug: "legacy".into(),
        ..draft.location.clone()
    };
    let error = relocate(&p, &draft.location, &to).await.unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<DocumentError>(),
            Some(DocumentError::AddressInUse)
        ),
        "wrong relocation refusal: {error:?}"
    );
    assert_eq!(
        post_documents::get_document(&p, &a.reader(), &draft.post_id)
            .await
            .unwrap(),
        draft
    );
    let after: Vec<(
        String,
        String,
        String,
        bool,
        String,
        Option<i64>,
        i64,
        String,
    )> = sqlx::query_as(snapshot).fetch_all(&p).await.unwrap();
    assert_eq!(after, before);
    cleanup(p).await;
}

#[tokio::test]
async fn moving_while_a_publication_is_building_is_refused() {
    let (p, a, first) = fixture().await;
    let before = source(&p, &first.post_id).await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    crate::publications::start(&p, &op.id, "building")
        .await
        .unwrap();
    let error = relocate(&p, &first.location, &destination(&first))
        .await
        .unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<DocumentError>(),
            Some(DocumentError::PublishingInProgress)
        ),
        "{error:?}"
    );
    assert_eq!(
        post_documents::get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .location,
        first.location
    );
    assert_eq!(source(&p, &first.post_id).await, before);
    assert!(row_at(&p, &first.location).await.is_some());
    assert!(row_at(&p, &destination(&first)).await.is_none());
    cleanup(p).await;
}

#[tokio::test]
async fn moving_a_record_to_another_space_is_refused() {
    let (p, a, first) = fixture().await;
    let to = PostLocation {
        space: "other".into(),
        ..destination(&first)
    };
    let error = relocate(&p, &first.location, &to).await.unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<DocumentError>(),
            Some(DocumentError::CrossSpaceMove)
        ),
        "{error:?}"
    );
    assert_eq!(
        post_documents::get_document(&p, &a.reader(), &first.post_id)
            .await
            .unwrap()
            .location,
        first.location
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_after_a_move_uses_the_new_address() {
    let (p, a, first) = fixture().await;
    let to = destination(&first);
    let result = relocate(&p, &first.location, &to).await;
    assert!(result.is_ok(), "record relocation failed: {result:?}");
    let current = post_documents::get_document(&p, &a.reader(), &first.post_id)
        .await
        .unwrap();
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &current.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    assert_eq!(input.location, to);
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_never_deletes_the_posts_row_of_another_address() {
    let (p, a, first) = fixture().await;
    let other = PostLocation {
        slug: "other".into(),
        ..first.location.clone()
    };
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('news','articles','other','Other','2026-11-13',0)")
        .execute(&p).await.unwrap();
    share(&p, &a, &other).await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "again")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    let mut tx = p.begin().await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        "again",
        &overlay,
        &std::collections::BTreeSet::from([first.post_id.clone()]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(&p, "again").await.unwrap();
    sqlx::query(sq(
        "UPDATE post_published_sources SET slug='other' WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    assert!(
        row_at(&p, &other).await.is_some(),
        "publication deleted the unrelated posts row"
    );
    assert_eq!(share_at(&p, &other).await, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_a_record_whose_row_was_left_at_its_old_address_moves_the_row() {
    let (p, a, first) = fixture().await;
    share(&p, &a, &first.location).await;
    let to = PostLocation {
        slug: "moved".into(),
        ..first.location.clone()
    };
    sqlx::query(sq(
        "UPDATE post_document_heads SET slug='moved',slug_key=$1 WHERE post_id=$2",
    ))
    .bind(portable_key("moved"))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    publish(&p, &a, &first.post_id, &first.draft_revision, "again").await;
    assert!(
        row_at(&p, &to).await.is_some(),
        "publication did not move the posts row to the head address"
    );
    assert!(row_at(&p, &first.location).await.is_none());
    assert_eq!(share_at(&p, &to).await, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn moving_an_adopted_legacy_post_moves_its_public_copy() {
    let (p, a, _) = fixture().await;
    let from = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let to = PostLocation {
        slug: "moved-legacy".into(),
        ..from.clone()
    };
    let raw = "---\ntitle='Legacy'\ndate='2026-10-27'\n---\nLegacy body";
    let fm = sakka_content::content::frontmatter::parse_frontmatter(raw)
        .unwrap()
        .0;
    crate::posts::upsert(
        &p,
        &crate::posts::row_from_fm(
            &from.space,
            &from.category,
            &from.slug,
            &fm,
            std::path::Path::new(""),
            Some(a.user_id),
        ),
    )
    .await
    .unwrap();
    let post =
        crate::test_support::insert_baseline_head(&p, &from, raw, Some(a.user_id), a.user_id).await;
    let baseline: (Option<i64>,Option<i64>,String) = sqlx::query_as(sq(
        "SELECT h.published_revision,h.legacy_baseline_revision,r.source_hash FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.post_id=$1",
    )).bind(&post).fetch_one(&p).await.unwrap();
    assert_eq!((baseline.0, baseline.1), (None, Some(1)));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(sq(
            "SELECT COUNT(*) FROM post_published_sources WHERE post_id=$1"
        ))
        .bind(&post)
        .fetch_one(&p)
        .await
        .unwrap(),
        0
    );

    relocate(&p, &from, &to).await.unwrap();
    let inputs = crate::publications::posts::list_published_inputs(&p, None)
        .await
        .unwrap();
    let input = inputs
        .posts
        .iter()
        .find(|input| input.post_id == post)
        .unwrap();
    assert_eq!(
        input.location, to,
        "baseline public copy stayed at the old address"
    );
    assert!(
        !inputs
            .posts
            .iter()
            .any(|input| input.post_id == post && input.location == from)
    );
    let moved: (i64,String,String,String,String) = sqlx::query_as(sq(
        "SELECT r.revision,r.space,r.category,r.slug,r.source_hash FROM post_document_heads h JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision WHERE h.post_id=$1",
    )).bind(&post).fetch_one(&p).await.unwrap();
    assert!(moved.0 > baseline.1.unwrap());
    assert_eq!(
        (moved.1, moved.2, moved.3),
        (to.space.clone(), to.category.clone(), to.slug.clone())
    );
    assert_eq!(moved.4, baseline.2);
    let original: String = sqlx::query_scalar(sq(
        "SELECT slug FROM post_document_revisions WHERE post_id=$1 AND revision=1",
    ))
    .bind(&post)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(original, from.slug);
    let reservations: Vec<String> = sqlx::query_scalar(sq(
        "SELECT slug FROM post_route_reservations WHERE post_id=$1",
    ))
    .bind(&post)
    .fetch_all(&p)
    .await
    .unwrap();
    assert!(reservations.contains(&to.slug));
    assert!(reservations.contains(&from.slug));
    let current = post_documents::get_document(&p, &a.reader(), &post)
        .await
        .unwrap();
    assert_eq!(current.draft_revision, "1");
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_never_moves_the_posts_row_of_another_address() {
    let (p, a, first) = fixture().await;
    let other = PostLocation {
        slug: "other".into(),
        ..first.location.clone()
    };
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('news','articles','other','Other','2026-11-13',0)")
        .execute(&p).await.unwrap();
    share(&p, &a, &other).await;
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "again")
        .await
        .unwrap();
    let overlay = crate::publications::posts::list_published_inputs(&p, Some(&input))
        .await
        .unwrap();
    let mut tx = p.begin().await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        "again",
        &overlay,
        &std::collections::BTreeSet::from([first.post_id.clone()]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    crate::post_exports::finish(&p, "again").await.unwrap();
    sqlx::query(sq(
        "DELETE FROM posts WHERE space=$1 AND category=$2 AND slug=$3",
    ))
    .bind(&first.location.space)
    .bind(&first.location.category)
    .bind(&first.location.slug)
    .execute(&p)
    .await
    .unwrap();
    assert!(row_at(&p, &first.location).await.is_none());
    sqlx::query(sq(
        "UPDATE post_published_sources SET slug='other' WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();

    let result = crate::publications::succeed(&p, &op.id).await;
    assert!(
        result.is_ok(),
        "publication at an empty index address must succeed: {result:?}"
    );
    let untouched = row_at(&p, &other).await;
    assert!(
        untouched.is_some(),
        "publication moved the unrelated posts row"
    );
    assert_eq!(untouched.unwrap().title, "Other");
    assert_eq!(share_at(&p, &other).await, 1);
    assert_eq!(share_at(&p, &first.location).await, 0);
    assert_eq!(
        row_at(&p, &first.location).await.unwrap().author_id,
        Some(a.user_id)
    );
    cleanup(p).await;
}

async fn withdrawn_file(p: &Pool, at: &PostLocation, raw: &str) -> Option<bool> {
    let mut tx = references::begin_write(p).await.unwrap();
    crate::posts::read_withdrawn_file_in(&mut tx, at, raw)
        .await
        .unwrap()
}

async fn withdraw(p: &Pool, a: &TestWriter, first: &PostDocumentState) {
    let live = post_documents::get_document(p, &a.reader(), &first.post_id)
        .await
        .unwrap()
        .live_version;
    crate::publications::posts::enqueue_unpublish(
        p,
        a.grant(),
        &first.post_id,
        live.unwrap(),
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
}

/// The file of a post that was taken off the site holds its live text, the text
/// of an export, or what somebody else wrote.
#[tokio::test]
async fn only_text_of_the_site_is_the_file_of_a_withdrawn_post() {
    let (p, a, first) = fixture().await;
    let exported: PublishedPostInput =
        serde_json::from_str(&source(&p, &first.post_id).await.3).unwrap();
    let edited = exported.envelope.raw().replace("Body", "Edited");
    let outside = exported.envelope.raw().replace("Body", "Of somebody else");
    crate::post_documents::record_file_edit(&p, &first.location, &edited, None)
        .await
        .unwrap();
    for raw in [exported.envelope.raw(), edited.as_str(), outside.as_str()] {
        assert_eq!(withdrawn_file(&p, &first.location, raw).await, None);
    }

    withdraw(&p, &a, &first).await;
    for (raw, expected) in [
        (exported.envelope.raw(), true),
        (edited.as_str(), true),
        (outside.as_str(), false),
        ("", false),
    ] {
        assert_eq!(
            withdrawn_file(&p, &first.location, raw).await,
            Some(expected),
            "{raw}"
        );
    }
    let elsewhere = destination(&first);
    assert_eq!(withdrawn_file(&p, &elsewhere, &edited).await, None);
    cleanup(p).await;
}

/// Its file was put back after a build had recorded the removal, so the site may
/// show it again.
#[tokio::test]
async fn a_post_whose_file_was_removed_outside_the_editor_is_not_withdrawn() {
    let (p, _, first) = fixture().await;
    let live: PublishedPostInput =
        serde_json::from_str(&source(&p, &first.post_id).await.3).unwrap();
    crate::post_documents::record_file_removal(&p, &first.location)
        .await
        .unwrap();
    let mut tx = references::begin_write(&p).await.unwrap();
    let expects = crate::posts::read_move_expects_file_in(&mut tx, &first.location).await;
    assert_eq!(expects.unwrap(), Some(false));
    drop(tx);
    let raw = live.envelope.raw();
    assert_eq!(withdrawn_file(&p, &first.location, raw).await, None);
    cleanup(p).await;
}

/// A post taken over from a file has no live version until it is published.
#[tokio::test]
async fn the_text_a_withdrawn_post_was_taken_over_with_is_text_of_the_site() {
    let (p, a, _) = fixture().await;
    let at = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let raw = "---\ntitle='Legacy'\ndate='2026-10-27'\n---\nLegacy body";
    let post =
        crate::test_support::insert_baseline_head(&p, &at, raw, Some(a.user_id), a.user_id).await;
    assert_eq!(withdrawn_file(&p, &at, raw).await, None);
    let first = post_documents::get_document(&p, &a.reader(), &post)
        .await
        .unwrap();
    let mut private = first.document.clone();
    private.metadata.visibility = "private".into();
    let saved =
        post_documents::save_document(&p, a.grant(), &post, &first.draft_revision, private, None)
            .await
            .unwrap();
    enqueue_post(
        &p,
        a.grant(),
        &post,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn_file(&p, &at, raw).await, Some(true));
    assert_eq!(withdrawn_file(&p, &at, "changed").await, Some(false));
    cleanup(p).await;
}

/// The live copy is the draft form of the text, which the file keeps.
#[tokio::test]
async fn a_recorded_outside_edit_is_the_file_of_a_withdrawn_post() {
    let (p, a, first) = fixture().await;
    let exported: PublishedPostInput =
        serde_json::from_str(&source(&p, &first.post_id).await.3).unwrap();
    let edited = exported.envelope.raw().replace("Body", "Edited outside");
    withdraw(&p, &a, &first).await;
    let at = &first.location;
    assert_eq!(withdrawn_file(&p, at, &edited).await, Some(false));
    crate::post_documents::record_file_edit(&p, at, &edited, None)
        .await
        .unwrap();
    assert_eq!(withdrawn_file(&p, at, &edited).await, Some(true));
    let other = edited.replace("Edited outside", "Of somebody else");
    assert_eq!(withdrawn_file(&p, at, &other).await, Some(false));
    cleanup(p).await;
}
