//! Posts taken off the site: what the editor and the Posts list say until the
//! build has replaced the live copy, and after that build failed.
use super::*;

async fn enqueue(
    state: &AppState,
    owner: i64,
    post: &PostDocumentState,
) -> sakka_db::publications::Operation {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap()
}

/// Queues the withdrawal of the public post `first`.
async fn withdraw(
    state: &AppState,
    owner: i64,
    first: &PostDocumentState,
    makes_private: bool,
) -> sakka_db::publications::Operation {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    if makes_private {
        let mut document = first.document.clone();
        document.metadata.visibility = "private".into();
        let saved = documents::save_document(
            &state.pool,
            actor.grant(),
            &first.post_id,
            &first.draft_revision,
            document,
            None,
        )
        .await
        .unwrap();
        return enqueue(state, owner, &saved).await;
    }
    sakka_db::publications::posts::enqueue_unpublish(
        &state.pool,
        actor.grant(),
        &first.post_id,
        1,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap()
}

async fn build(state: &AppState, op: &sakka_db::publications::Operation, post: &str) {
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    sakka_db::publications::start(&state.pool, &op.id, &op.id)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, Some(&input))
        .await
        .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &op.id,
        &overlay,
        &BTreeSet::from([post.to_owned()]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(&state.pool, &op.id)
        .await
        .unwrap();
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
}

/// The status, which the editor and the Posts list give alike, without what it
/// tells of the live version.
async fn status(state: &Arc<AppState>, token: &str, post: &PostDocumentState) -> Value {
    let uri = format!("/api/post-documents/{}", post.post_id);
    let opened = request(state, get_request(&uri, Some(token)), StatusCode::OK).await;
    let entry = listed(state, token, &post.location.slug).await;
    let mut status = opened["status"].clone();
    assert_eq!(status, entry["status"]);
    status.as_object_mut().unwrap().remove("live");
    status
}

/// Readers do not get the post from the withdrawal on, so its status is that
/// after the build, and does not change with the end of the build.
#[tokio::test]
async fn a_withdrawn_post_has_the_status_that_its_build_gives_it() {
    for makes_private in [false, true] {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token) = fixture(&tmp).await;
        let built = create_record(&state, owner, "built").await;
        publish_record(&state, owner, &built).await;
        let op = withdraw(&state, owner, &built, makes_private).await;
        build(&state, &op, &built.post_id).await;
        let mut expected = status(&state, &token, &built).await;
        let word = if makes_private { "published" } else { "draft" };
        assert_eq!(expected["state"], word);
        assert_eq!(expected["draftDiffers"], false);

        let first = create_record(&state, owner, "failed").await;
        publish_record(&state, owner, &first).await;
        let op = withdraw(&state, owner, &first, makes_private).await;
        // Only the save time may differ between the two posts.
        expected["draftSavedAt"] = Value::Null;
        // The editor switches Publish off for a published post without changes.
        expected["draftDiffers"] = makes_private.into();
        for case in ["waits", "failed"] {
            if case == "failed" {
                sakka_db::publications::terminal(&state.pool, &op.id, "failed", "test")
                    .await
                    .unwrap();
            }
            let mut actual = status(&state, &token, &first).await;
            actual["draftSavedAt"] = Value::Null;
            assert_eq!(actual, expected, "private: {makes_private}, build {case}");
        }
    }
}

/// Also when its working draft is what readers had before.
#[tokio::test]
async fn a_withdrawn_post_can_be_published_again() {
    for makes_private in [false, true] {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token) = fixture(&tmp).await;
        let first = create_record(&state, owner, "again").await;
        publish_record(&state, owner, &first).await;
        let op = withdraw(&state, owner, &first, makes_private).await;
        sakka_db::publications::terminal(&state.pool, &op.id, "failed", "test")
            .await
            .unwrap();
        let actor = sakka_db::test_support::writer(&state.pool, owner).await;
        let head = documents::get_document(&state.pool, &actor.reader(), &first.post_id)
            .await
            .unwrap();
        let mut document = head.document.clone();
        document.metadata.visibility = "public".into();
        let head = documents::save_document(
            &state.pool,
            actor.grant(),
            &first.post_id,
            &head.draft_revision,
            document,
            None,
        )
        .await
        .unwrap();
        let before = status(&state, &token, &first).await;
        assert!(
            before["state"] == "draft" || before["draftDiffers"] == true,
            "{before}"
        );
        assert_eq!(before["liveChanged"], false);

        let op = enqueue(&state, owner, &head).await;
        build(&state, &op, &first.post_id).await;
        let after = status(&state, &token, &first).await;
        assert_eq!(after["state"], "published", "private: {makes_private}");
        assert_eq!(after["draftDiffers"], false, "private: {makes_private}");
        let entry = listed(&state, &token, "again").await;
        assert_eq!(entry["visibility"], "public", "private: {makes_private}");
    }
}
