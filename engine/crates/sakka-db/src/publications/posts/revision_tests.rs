//! Committed public post inputs invalidate activation; private edits remain independent.
use super::*;

#[tokio::test]
async fn post_public_revision_changes_on_promotion_and_retirement_but_not_private_work() {
    let (p, a, first) = fixture().await;
    let initial = counter(&p).await;
    post_documents::create_document(
        &p,
        a.grant(),
        request(first.document.clone(), "another-private"),
    )
    .await
    .unwrap();
    assert_eq!(
        counter(&p).await,
        initial,
        "Creating a private post must not invalidate a public build"
    );
    let second = save_b(&p, &a, &first).await;
    assert_eq!(
        counter(&p).await,
        initial,
        "Saving private B must not invalidate public A"
    );
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(
        counter(&p).await,
        initial,
        "Admission alone does not publish captured A"
    );
    accepts(&p, initial).await;
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    crate::publications::start(&p, &op.id, "revision-guard-a")
        .await
        .unwrap();
    let overlay = list_published_inputs(&p, Some(&input)).await.unwrap();
    receipt(&p, "revision-guard-a", &overlay).await;
    crate::post_exports::finish(&p, "revision-guard-a")
        .await
        .unwrap();
    crate::publications::succeed(&p, &op.id).await.unwrap();
    let promoted = counter(&p).await;
    assert!(
        promoted > initial,
        "Promoting captured A must invalidate a build that captured the old public inputs"
    );
    assert!(crate::build_revision::guard(&p, initial).await.is_err());
    let mut third = second.document.clone();
    third.body = "Private C".into();
    let _third = post_documents::save_document(
        &p,
        a.grant(),
        &first.post_id,
        &second.draft_revision,
        third,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        counter(&p).await,
        promoted,
        "Saving private C must preserve the public generation guard"
    );
    crate::test_support::move_record(
        &p,
        &first.post_id,
        &PostLocation {
            slug: "public-move".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    let moved = counter(&p).await;
    assert!(
        moved > promoted,
        "Moving a published record must advance the public build revision"
    );
    assert!(crate::build_revision::guard(&p, promoted).await.is_err());
    accepts(&p, moved).await;
    retire_public_post(&p, &first.post_id).await.unwrap();
    let retired = counter(&p).await;
    assert!(
        retired > moved,
        "Retiring public A must invalidate the old public generation"
    );
    assert!(crate::build_revision::guard(&p, moved).await.is_err());
    assert!(
        list_published_inputs(&p, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    sqlx::query(crate::sq(
        "DELETE FROM post_public_retirements WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    let restored = counter(&p).await;
    assert!(
        restored > retired,
        "Removing retirement restores a public input and must invalidate the guard"
    );
    let mut tx = crate::begin_write(&p).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_published_sources SET generation=$1 WHERE post_id=$2",
    ))
    .bind("changed-public-receipt")
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    let updated: i64 = sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert!(
        updated > restored,
        "Public source updates must advance the revision"
    );
    sqlx::query(crate::sq(
        "DELETE FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    let deleted: i64 = sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert!(
        deleted > updated,
        "Public source deletion must advance the revision"
    );
    drop(tx);
    assert_eq!(
        counter(&p).await,
        restored,
        "Rolled-back public writes do not invalidate committed inputs"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn a_draft_row_save_does_not_invalidate_a_public_build() {
    let (p, a, first) = fixture().await;
    let initial = counter(&p).await;
    let created =
        post_documents::create_document(&p, a.grant(), request(first.document, "private-revision"))
            .await
            .unwrap();
    assert_eq!(
        counter(&p).await,
        initial,
        "Creating a draft row must preserve the public revision"
    );
    let mut document = created.document.clone();
    document.metadata.title = "Private update".into();
    post_documents::save_document(&p, a.grant(), &created.post_id, "1", document, None)
        .await
        .unwrap();
    assert_eq!(
        counter(&p).await,
        initial,
        "Saving a draft row must preserve the public revision"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn publishing_a_never_published_post_invalidates_the_public_build() {
    let (p, a, first) = fixture().await;
    let row: bool = sqlx::query_scalar("SELECT draft FROM posts WHERE slug='article'")
        .fetch_one(&p)
        .await
        .unwrap();
    assert!(row);
    let initial = counter(&p).await;
    crate::publications::posts::tests::public_output_tests::publish(
        &p,
        &a,
        &first.post_id,
        "1",
        "draft-public-revision",
    )
    .await;
    let row: bool = sqlx::query_scalar("SELECT draft FROM posts WHERE slug='article'")
        .fetch_one(&p)
        .await
        .unwrap();
    assert!(!row);
    assert!(counter(&p).await > initial);
    cleanup(p).await;
}

async fn counter(pool: &Pool) -> i64 {
    crate::build_revision::read(pool).await.unwrap()
}
async fn accepts(pool: &Pool, revision: i64) {
    crate::build_revision::guard(pool, revision)
        .await
        .unwrap()
        .rollback()
        .await
        .unwrap();
}

#[tokio::test]
async fn post_index_revision_triggers_only_follow_public_rows() {
    let p = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    for (statement, advances) in [
        (
            "INSERT INTO posts(space,category,slug,title,date,draft,file_mtime) VALUES('news','articles','a','A','2026-10-27',TRUE,0),('news','articles','b','B','2026-10-27',TRUE,0)",
            false,
        ),
        (
            "UPDATE posts SET title='Draft update' WHERE space='news'",
            false,
        ),
        ("UPDATE posts SET draft=FALSE WHERE slug='a'", true),
        (
            "UPDATE posts SET title='Mixed update' WHERE space='news'",
            true,
        ),
        ("UPDATE posts SET draft=TRUE WHERE slug='a'", true),
        ("DELETE FROM posts WHERE slug='a'", false),
        (
            "INSERT INTO posts(space,category,slug,title,date,draft,file_mtime) VALUES('news','articles','c','C','2026-10-27',FALSE,0)",
            true,
        ),
        ("DELETE FROM posts WHERE slug='c'", true),
        ("DELETE FROM posts WHERE slug='b'", false),
        ("UPDATE posts SET draft=FALSE WHERE slug='missing'", false),
    ] {
        let before = counter(&p).await;
        sqlx::query(crate::sq(statement)).execute(&p).await.unwrap();
        let after = counter(&p).await;
        assert_eq!(after > before, advances, "{statement}");
    }
    cleanup(p).await;
}
#[tokio::test]
async fn post_public_revision_tracks_baselines_and_first_file_saves() {
    let (p, a, first) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let initial = counter(&p).await;
    let private_location = PostLocation {
        slug: "private-legacy".into(),
        ..first.location.clone()
    };
    crate::test_support::post_from_file(&p, a.grant(), &private_location, RAW)
        .await
        .unwrap();
    let captured_file = counter(&p).await;
    assert!(
        captured_file > initial,
        "Recording a file as a live source invalidates build inputs"
    );
    let public_location = PostLocation {
        slug: "public-legacy".into(),
        ..first.location
    };
    let raw = RAW
        .replace("draft = true\r\n", "")
        .replace("publish_at = \"2030-01-01T12:00:00Z\"\r\n", "");
    let post_id =
        crate::test_support::insert_baseline_head(&p, &public_location, &raw, None, a.user_id)
            .await;
    let adopted = crate::post_documents::get_document(&p, &a.reader(), &post_id)
        .await
        .unwrap();
    let captured = counter(&p).await;
    assert!(
        captured > captured_file,
        "Capturing an eligible public baseline must invalidate in-flight public builds"
    );
    assert!(crate::build_revision::guard(&p, initial).await.is_err());
    let mut draft = adopted.document.clone();
    draft.body = "Unpublished legacy edit".into();
    post_documents::save_document(
        &p,
        a.grant(),
        &adopted.post_id,
        &adopted.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        counter(&p).await,
        captured,
        "A private edit must not republish the legacy baseline"
    );
    let mut tx = crate::begin_write(&p).await.unwrap();
    sqlx::query(crate::sq("UPDATE post_document_heads SET legacy_baseline_revision=legacy_baseline_revision,legacy_baseline_hash=legacy_baseline_hash WHERE post_id=$1")).bind(&adopted.post_id).execute(&mut **tx).await.unwrap();
    let unchanged: i64 = sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert_eq!(
        unchanged, captured,
        "An unchanged baseline pointer is not a public change"
    );
    sqlx::query(crate::sq("UPDATE post_document_heads SET legacy_baseline_revision=NULL,legacy_baseline_hash=NULL WHERE post_id=$1")).bind(&adopted.post_id).execute(&mut **tx).await.unwrap();
    let removed: i64 = sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert!(
        removed > unchanged,
        "Removing an eligible baseline must invalidate the guard"
    );
    sqlx::query(crate::sq("UPDATE post_document_heads SET legacy_baseline_revision=1,legacy_baseline_hash=(SELECT source_hash FROM post_document_revisions WHERE post_id=$1 AND revision=1) WHERE post_id=$2")).bind(&adopted.post_id).bind(&adopted.post_id).execute(&mut **tx).await.unwrap();
    let restored: i64 = sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert!(
        restored > removed,
        "Restoring a baseline pointer must invalidate the guard"
    );
    sqlx::query(crate::sq(
        "DELETE FROM post_route_reservations WHERE post_id=$1",
    ))
    .bind(&adopted.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM post_document_draft_slots WHERE post_id=$1",
    ))
    .bind(&adopted.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM post_document_revisions WHERE post_id=$1",
    ))
    .bind(&adopted.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "DELETE FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&adopted.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    let deleted: i64 = sqlx::query_scalar("SELECT revision FROM public_build_state WHERE id=1")
        .fetch_one(&mut **tx)
        .await
        .unwrap();
    assert!(
        deleted > restored,
        "Deleting a public baseline head must invalidate the guard"
    );
    drop(tx);
    assert_eq!(counter(&p).await, captured);
    accepts(&p, captured).await;
    cleanup(p).await;
}
