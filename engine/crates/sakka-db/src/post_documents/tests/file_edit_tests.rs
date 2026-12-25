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

async fn listed_title(p: &Pool, reader: &DocumentReader, location: &PostLocation) -> String {
    let rows = list_management_posts(p, reader, Some(&location.space), 100, 0).await;
    assert!(
        rows.is_ok(),
        "the inventory must keep the draft metadata: {:?}",
        rows.as_ref().err()
    );
    rows.unwrap()
        .into_iter()
        .find_map(|row| match row {
            ManagementPost::Managed(summary) if summary.location == *location => {
                Some(summary.metadata.title)
            }
            _ => None,
        })
        .expect("the inventory must contain the managed post")
}

#[tokio::test]
async fn a_recorded_removal_keeps_the_post_listed_with_its_draft() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let mut draft = first.document.clone();
    draft.metadata.title = "Draft title".into();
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
    assert!(saved.status.draft_differs);
    assert!(matches!(
        record_file_removal(&p, &first.location).await.unwrap(),
        FileEditOutcome::Removed { .. }
    ));
    assert_eq!(
        listed_title(&p, &a.reader(), &first.location).await,
        "Draft title"
    );
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.draft_revision, saved.draft_revision);
    assert_eq!(after.document, saved.document);
    cleanup(p).await;
}

#[tokio::test]
async fn an_outside_edit_that_leaves_the_draft_keeps_the_post_listed_with_its_draft() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let input = live(&p, &first.post_id).await;
    let mut draft = first.document.clone();
    draft.metadata.title = "Draft title".into();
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
    assert!(saved.status.draft_differs);
    let mut outside = input.envelope.draft();
    outside.metadata.title = "Edited live".into();
    let raw = input.envelope.apply(&outside).unwrap();
    assert!(matches!(
        record_file_edit(&p, &input.location, raw.raw(), None)
            .await
            .unwrap(),
        FileEditOutcome::Recorded {
            draft_followed: false,
            ..
        }
    ));
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(after.draft_revision, saved.draft_revision);
    assert_eq!(
        listed_title(&p, &a.reader(), &first.location).await,
        "Draft title"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn an_outside_edit_that_moves_the_draft_moves_the_listed_title() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    assert!(!first.status.draft_differs);
    let input = live(&p, &first.post_id).await;
    let mut outside = input.envelope.draft();
    outside.metadata.title = "Edited live".into();
    let raw = input.envelope.apply(&outside).unwrap();
    assert!(matches!(
        record_file_edit(&p, &input.location, raw.raw(), None)
            .await
            .unwrap(),
        FileEditOutcome::Recorded {
            draft_followed: true,
            ..
        }
    ));
    let after = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_ne!(after.draft_revision, first.draft_revision);
    assert_eq!(
        listed_title(&p, &a.reader(), &first.location).await,
        "Edited live"
    );
    cleanup(p).await;
}

async fn exported_a_then_watched_b(
    p: &Pool,
    a: &crate::test_support::TestWriter,
) -> (PostDocumentState, PublishedPostInput, String) {
    let first = published(p, a).await;
    let input = live(p, &first.post_id).await;
    let overlay = crate::publications::posts::list_published_inputs(p, None)
        .await
        .unwrap();
    let mut tx = crate::begin_write(p).await.unwrap();
    crate::post_exports::record_in(
        &mut tx,
        "unfinished-a",
        &overlay,
        &std::collections::BTreeSet::from([first.post_id.clone()]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let receipt = crate::post_exports::get(p, "unfinished-a")
        .await
        .unwrap()
        .unwrap();
    assert!(!receipt.finalized);
    assert_eq!(
        receipt.overlay.posts[0].envelope.raw(),
        input.envelope.raw()
    );
    let raw_b = changed(&input, "Outside text B");
    let mut tx = crate::begin_write(p).await.unwrap();
    let outcome = record_file_edit_in(
        &mut tx,
        &input.location,
        &raw_b,
        None,
        sakka_content::dates::now_seconds(),
        FileEditSource::Watcher,
    )
    .await
    .unwrap();
    assert!(matches!(outcome, FileEditOutcome::Recorded { .. }));
    tx.commit().await.unwrap();
    assert_eq!(live(p, &first.post_id).await.envelope.raw(), raw_b);
    assert_eq!(versions(p, &first.post_id).await, 2);
    (first, input, raw_b)
}

#[tokio::test]
async fn a_requested_edit_back_to_exported_text_is_recorded() {
    let (p, a) = fixture().await;
    let (first, input, _) = exported_a_then_watched_b(&p, &a).await;
    let mut tx = crate::begin_write(&p).await.unwrap();
    let outcome = record_file_edit_in(
        &mut tx,
        &input.location,
        input.envelope.raw(),
        Some(a.user_id),
        sakka_content::dates::now_seconds(),
        FileEditSource::Request,
    )
    .await
    .unwrap();
    assert!(
        matches!(&outcome, FileEditOutcome::Recorded { .. }),
        "expected requested edit to be recorded, got {outcome:?}"
    );
    tx.commit().await.unwrap();
    let raw: String = sqlx::query_scalar(crate::sq(
        "SELECT v.raw_post FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(raw, input.envelope.raw());
    assert_eq!(live(&p, &first.post_id).await.envelope.raw(), raw);
    assert_eq!(versions(&p, &first.post_id).await, 3);
    cleanup(p).await;
}

#[tokio::test]
async fn a_watched_file_matching_an_export_stays_unchanged() {
    let (p, a) = fixture().await;
    let (first, input, raw_b) = exported_a_then_watched_b(&p, &a).await;
    let mut tx = crate::begin_write(&p).await.unwrap();
    let outcome = record_file_edit_in(
        &mut tx,
        &input.location,
        input.envelope.raw(),
        None,
        sakka_content::dates::now_seconds(),
        FileEditSource::Watcher,
    )
    .await
    .unwrap();
    assert_eq!(outcome, FileEditOutcome::Unchanged);
    tx.commit().await.unwrap();
    let raw: String = sqlx::query_scalar(crate::sq(
        "SELECT v.raw_post FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    ))
    .bind(&first.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(raw, raw_b);
    assert_eq!(live(&p, &first.post_id).await.envelope.raw(), raw_b);
    assert_eq!(versions(&p, &first.post_id).await, 2);
    cleanup(p).await;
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
    assert!(
        live_files(&p)
            .await
            .unwrap()
            .iter()
            .any(|file| file.location == input.location)
    );
    assert!(removed_file_ids(&p).await.unwrap().contains(&first.post_id));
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
    assert!(
        !live_files(&p)
            .await
            .unwrap()
            .iter()
            .any(|file| file.location == input.location)
    );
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

/// The queued version replaces the edit, or a build that fails leaves it public
/// after the post was withdrawn. The text that is live now, or that is queued, is
/// no exception: its sender would be told that readers get it.
#[tokio::test]
async fn a_requested_edit_waits_until_a_publication_is_over() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let old = live(&p, &first.post_id).await;
    let mut next = first.document.clone();
    next.body = "Newer".into();
    let saved = save_document(&p, a.grant(), &first.post_id, "1", next, None)
        .await
        .unwrap();
    let request = uuid::Uuid::new_v4().to_string();
    let queued = enqueue_post(
        &p,
        a.grant(),
        &first.post_id,
        &saved.draft_revision,
        &request,
    )
    .await
    .unwrap();
    let queued: PublishedPostInput = serde_json::from_str(&queued.snapshot_json).unwrap();
    let edit = changed(&old, "Edited");
    for (raw, source, expected) in [
        (edit.as_str(), FileEditSource::Request, None),
        (old.envelope.raw(), FileEditSource::Request, None),
        (queued.envelope.raw(), FileEditSource::Request, None),
        (
            old.envelope.raw(),
            FileEditSource::Watcher,
            Some(FileEditOutcome::Unchanged),
        ),
        (
            queued.envelope.raw(),
            FileEditSource::Watcher,
            Some(FileEditOutcome::Unchanged),
        ),
        (
            edit.as_str(),
            FileEditSource::Watcher,
            Some(FileEditOutcome::Recorded {
                version: 2,
                draft_followed: false,
            }),
        ),
    ] {
        let mut tx = crate::begin_write(&p).await.unwrap();
        let now = sakka_content::dates::now_seconds();
        let outcome = record_file_edit_in(&mut tx, &old.location, raw, None, now, source).await;
        match expected {
            Some(expected) => assert_eq!(outcome.unwrap(), expected),
            None => assert!(
                matches!(outcome, Err(DocumentError::PublishingInProgress)),
                "got {outcome:?}"
            ),
        }
    }
    cleanup(p).await;
}

/// Its live copy still has the public text, which nobody may bring back this way.
#[tokio::test]
async fn a_requested_edit_of_a_withdrawn_post_is_refused_with_its_live_text_too() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let old = live(&p, &first.post_id).await;
    let request = uuid::Uuid::new_v4().to_string();
    let operation =
        crate::publications::posts::enqueue_unpublish(&p, a.grant(), &first.post_id, 1, &request)
            .await
            .unwrap();
    crate::publications::terminal(&p, &operation.id, "failed", "test")
        .await
        .unwrap();
    let edit = changed(&old, "Edited");
    for raw in [old.envelope.raw(), edit.as_str()] {
        let mut tx = crate::begin_write(&p).await.unwrap();
        let now = sakka_content::dates::now_seconds();
        let outcome = record_file_edit_in(
            &mut tx,
            &old.location,
            raw,
            None,
            now,
            FileEditSource::Request,
        )
        .await;
        assert!(
            matches!(outcome, Err(DocumentError::Withdrawn)),
            "got {outcome:?}"
        );
    }
    cleanup(p).await;
}

/// The text is kept as a draft. Its file still says that the post is public, so
/// the post stays withdrawn, and reading the file again records nothing.
#[tokio::test]
async fn an_outside_edit_of_a_withdrawn_post_is_recorded_as_a_draft() {
    for edited_while_queued in [false, true] {
        let (p, a) = fixture().await;
        let first = published(&p, &a).await;
        let old = live(&p, &first.post_id).await;
        let request = uuid::Uuid::new_v4().to_string();
        let operation = crate::publications::posts::enqueue_unpublish(
            &p,
            a.grant(),
            &first.post_id,
            1,
            &request,
        )
        .await
        .unwrap();
        let fail = || crate::publications::terminal(&p, &operation.id, "failed", "test");
        if !edited_while_queued {
            fail().await.unwrap();
        }
        let edit = changed(&old, "Edited outside");
        let outcome = record_file_edit(&p, &old.location, &edit, None)
            .await
            .unwrap();
        assert!(
            matches!(outcome, FileEditOutcome::Recorded { version: 2, .. }),
            "{outcome:?}"
        );
        if edited_while_queued {
            fail().await.unwrap();
        }
        let outcome = record_file_edit(&p, &old.location, &edit, None)
            .await
            .unwrap();
        assert_eq!(outcome, FileEditOutcome::Unchanged);

        let version: (String, bool) = sqlx::query_as(
            "SELECT raw_post,draft FROM post_document_versions ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert!(version.0.contains("Edited outside"));
        assert!(version.1);
        let rows: Vec<bool> = sqlx::query_scalar("SELECT draft FROM posts")
            .fetch_all(&p)
            .await
            .unwrap();
        assert_eq!(rows, [true]);
        let withdrawn = crate::post_documents::withdrawn_files(&p).await.unwrap();
        assert_eq!(withdrawn.len(), 1);
        assert!(withdrawn[0].is_recorded(&edit));
        assert!(!withdrawn[0].is_recorded(&changed(&old, "Of somebody else")));
        cleanup(p).await;
    }
}

/// The restored post has its unpublished form, which leaves out the time that
/// the text in the file still names.
#[tokio::test]
async fn the_file_of_a_restored_post_that_was_off_the_site_is_not_an_outside_edit() {
    let (p, a) = fixture().await;
    let first = published(&p, &a).await;
    let post = &first.post_id;
    let old = live(&p, post).await;
    let edit = old
        .envelope
        .raw()
        .replacen("---", "---\npublish_at = \"2020-01-01T00:00:00Z\"", 1);
    let outcome = record_file_edit(&p, &old.location, &edit, None)
        .await
        .unwrap();
    assert!(
        matches!(outcome, FileEditOutcome::Recorded { version: 2, .. }),
        "{outcome:?}"
    );
    let request = || uuid::Uuid::new_v4().to_string();
    let withdrawal =
        crate::publications::posts::enqueue_unpublish(&p, a.grant(), post, 2, &request())
            .await
            .unwrap();
    crate::publications::terminal(&p, &withdrawal.id, "failed", "test")
        .await
        .unwrap();
    let head = get_document(&p, &a.reader(), post).await.unwrap();
    let revision = &head.draft_revision;
    let removal =
        crate::publications::posts::enqueue_post_removal(&p, a.grant(), post, revision, &request())
            .await
            .unwrap();
    crate::publications::terminal(&p, &removal.id, "failed", "test")
        .await
        .unwrap();
    let (_, operation) = restore_revision(&p, a.grant(), post, revision, revision)
        .await
        .unwrap();
    assert!(operation.is_none(), "{operation:?}");

    let outcome = record_file_edit(&p, &old.location, &edit, None)
        .await
        .unwrap();
    assert_eq!(outcome, FileEditOutcome::Unchanged);
    let rows: Vec<bool> = sqlx::query_scalar("SELECT draft FROM posts")
        .fetch_all(&p)
        .await
        .unwrap();
    assert_eq!(rows, [true]);
    cleanup(p).await;
}
