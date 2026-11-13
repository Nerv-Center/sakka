//! Outside source changes update published history without losing private drafts.
//! These checks use database captures, not real project files.
use super::*;
use crate::publications::posts::{enqueue_post, tests::public_output_tests::publish};
use sakka_content::content::published_inputs::PublishedPostInput;

async fn published(p: &Pool, a: &crate::test_support::TestWriter) -> PostDocumentState {
    let first = create_document(p, a.grant(), request()).await.unwrap();
    publish(p, a, &first.post_id, "1", "version-1").await;
    get_document(p, &a.reader(), &first.post_id).await.unwrap()
}

async fn live(p: &Pool, post: &str) -> PublishedPostInput {
    let json: String = sqlx::query_scalar(crate::sq(
        "SELECT input_json FROM post_published_sources WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap();
    serde_json::from_str(&json).unwrap()
}

async fn versions(p: &Pool, post: &str) -> i64 {
    sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM post_document_versions WHERE post_id=$1",
    ))
    .bind(post)
    .fetch_one(p)
    .await
    .unwrap()
}

fn changed(input: &PublishedPostInput, body: &str) -> String {
    let mut draft = input.envelope.draft();
    draft.body = body.into();
    input.envelope.apply(&draft).unwrap().raw().into()
}

#[tokio::test]
async fn a_changed_file_becomes_a_new_live_version() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let old = live(&p, &first.post_id).await;
    let raw = changed(&old, "Changed on disk");
    assert_eq!(
        record_file_edit(&p, &old.location, &raw, None)
            .await
            .unwrap(),
        FileEditOutcome::Recorded {
            version: 2,
            draft_followed: true
        }
    );
    let row: (String, String, Option<i64>) = sqlx::query_as(crate::sq(
        "SELECT raw_post,origin,published_by FROM post_document_versions WHERE post_id=$1 AND version=2",
    )).bind(&first.post_id).fetch_one(&p).await.unwrap();
    assert_eq!(row, (raw.clone(), "file".into(), None));
    assert_eq!(live(&p, &first.post_id).await.envelope.raw(), raw);
    cleanup(p).await;
}

#[tokio::test]
async fn the_draft_follows_when_it_had_no_unpublished_changes() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    // Exercise the uncached hash used by older heads.
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_publish_hash=NULL WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    assert!(matches!(
        record_file_edit(
            &p,
            &input.location,
            &changed(&input, "New text"),
            Some(a.user_id)
        )
        .await
        .unwrap(),
        FileEditOutcome::Recorded {
            draft_followed: true,
            ..
        }
    ));
    let state = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(state.document.body, "New text");
    assert!(!state.status.draft_differs);
    assert!(!state.status.live_changed);
    let base: Option<i64> = sqlx::query_scalar(crate::sq(
        "SELECT base_version FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(base, Some(2));
    cleanup(p).await;
}

#[tokio::test]
async fn an_unpublished_draft_is_kept_and_marked_changed() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    let mut draft = first.document.clone();
    draft.body = "Private work".into();
    let saved = save_document(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(
        record_file_edit(&p, &input.location, &changed(&input, "Outside text"), None)
            .await
            .unwrap(),
        FileEditOutcome::Recorded {
            draft_followed: false,
            ..
        }
    ));
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.document, saved.document);
    assert_eq!(after.draft_revision, saved.draft_revision);
    assert!(after.status.live_changed);
    cleanup(p).await;
}

#[tokio::test]
async fn our_own_export_is_not_recorded() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    assert_eq!(
        record_file_edit(&p, &input.location, input.envelope.raw(), None)
            .await
            .unwrap(),
        FileEditOutcome::Unchanged
    );
    assert_eq!(versions(&p, &first.post_id).await, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn an_unparseable_file_is_ignored() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    assert!(matches!(
        record_file_edit(&p, &input.location, "---\ntitle='Broken'", None)
            .await
            .unwrap(),
        FileEditOutcome::Ignored(_)
    ));
    assert_eq!(versions(&p, &first.post_id).await, 1);
    assert_eq!(live(&p, &first.post_id).await, input);
    cleanup(p).await;
}

#[tokio::test]
async fn making_a_file_private_withdraws_the_public_copy() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    let revision = crate::build_revision::read(&p).await.unwrap();
    let mut gate = crate::build_revision::guard(&p, revision).await.unwrap();
    crate::build_revision::mark_published_in(&mut gate, revision)
        .await
        .unwrap();
    gate.commit().await.unwrap();
    assert!(crate::build_revision::public_pages_ready(&p).await.unwrap());
    let mut d = input.envelope.draft();
    d.metadata.visibility = "private".into();
    let raw = input.envelope.apply(&d).unwrap();
    assert!(matches!(
        record_file_edit(&p, &input.location, raw.raw(), None)
            .await
            .unwrap(),
        FileEditOutcome::Recorded { .. }
    ));
    assert!(!crate::build_revision::public_pages_ready(&p).await.unwrap());
    let retirements: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_public_retirements")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(retirements, 0);
    let visibility: String =
        sqlx::query_scalar("SELECT visibility FROM posts WHERE space='news' AND slug='original'")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(visibility, "private");
    cleanup(p).await;
}

#[tokio::test]
async fn a_missing_file_unpublishes_once() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    assert_eq!(
        record_file_removal(&p, &input.location).await.unwrap(),
        FileEditOutcome::Removed { version: 2 }
    );
    let removed: bool = sqlx::query_scalar(crate::sq(
        "SELECT file_removed FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert!(removed);
    let state = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(state.draft_revision, first.draft_revision);
    assert_eq!(state.status.state, PostState::Draft);
    let row: (String, bool, Option<i64>) = sqlx::query_as(crate::sq("SELECT origin,draft,published_by FROM post_document_versions WHERE post_id=$1 AND version=2")).bind(&first.post_id).fetch_one(&p).await.unwrap();
    assert_eq!(row, ("unpublish".into(), true, None));
    assert_eq!(
        record_file_removal(&p, &input.location).await.unwrap(),
        FileEditOutcome::Unchanged
    );
    assert_eq!(versions(&p, &first.post_id).await, 2);
    assert!(live_locations(&p).await.unwrap().contains(&input.location));
    assert!(removed_file_ids(&p).await.unwrap().contains(&first.post_id));
    cleanup(p).await;
}

#[tokio::test]
async fn a_file_edit_of_a_moved_draft_leaves_the_draft_alone() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    let moved = move_document(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        PostLocation {
            slug: "moved".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    let raw = changed(&input, "Edited at published address");
    assert!(matches!(
        record_file_edit(&p, &input.location, &raw, None)
            .await
            .unwrap(),
        FileEditOutcome::Recorded {
            draft_followed: false,
            ..
        }
    ));
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.location, moved.location);
    assert_eq!(after.draft_revision, moved.draft_revision);
    assert_eq!(after.document, moved.document);
    assert_eq!(
        record_file_edit(&p, &moved.location, &raw, None)
            .await
            .unwrap(),
        FileEditOutcome::NoRecord
    );
    cleanup(p).await;
}

#[tokio::test]
async fn a_file_with_new_linked_tables_is_ignored() {
    use sakka_content::content::table_sources::BindingResolution;
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    let mut draft = input.envelope.draft();
    draft.table_sources.push(binding(BindingResolution::Linked));
    let raw = input.envelope.apply(&draft).unwrap();
    assert!(matches!(
        record_file_edit(&p, &input.location, raw.raw(), None)
            .await
            .unwrap(),
        FileEditOutcome::Ignored(_)
    ));
    assert_eq!(versions(&p, &first.post_id).await, 1);
    cleanup(p).await;
}

#[tokio::test]
async fn a_head_without_a_live_version_is_not_recorded() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET live_version=NULL WHERE post_id=$1",
    ))
    .bind(&first.post_id)
    .execute(&p)
    .await
    .unwrap();
    assert_eq!(
        record_file_edit(&p, &input.location, &changed(&input, "Outside"), None)
            .await
            .unwrap(),
        FileEditOutcome::NoRecord
    );
    assert!(!live_locations(&p).await.unwrap().contains(&input.location));
    cleanup(p).await;
}

#[tokio::test]
async fn a_file_matching_a_queued_capture_is_unchanged() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let mut d = first.document.clone();
    d.body = "Queued work".into();
    let saved = save_document(
        &p,
        a.grant(),
        &first.post_id,
        &first.draft_revision,
        d,
        None,
    )
    .await
    .unwrap();
    let op = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    assert_eq!(op.status, "queued");
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    assert_eq!(
        record_file_edit(&p, &first.location, input.envelope.raw(), None)
            .await
            .unwrap(),
        FileEditOutcome::Unchanged
    );
    assert_eq!(
        record_file_removal(&p, &first.location).await.unwrap(),
        FileEditOutcome::Unchanged
    );
    assert_eq!(versions(&p, &first.post_id).await, 1);
    cleanup(p).await;
}
