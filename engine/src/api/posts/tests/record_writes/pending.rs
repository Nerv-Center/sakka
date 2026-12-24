//! Saves of a post of the document store while a publication of it is queued or
//! being built.
use super::*;

/// The publication of the working draft `head`, which waits for its build.
async fn queue(
    state: &AppState,
    owner: i64,
    head: &PostDocumentState,
) -> sakka_db::publications::Operation {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &head.post_id,
        &head.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap()
}

async fn fail_build(state: &AppState, operation: &str) {
    sakka_db::publications::terminal(&state.pool, operation, "failed", "Build failed")
        .await
        .unwrap();
}

/// What the answer to publishing a post told.
fn just_published() -> serde_json::Value {
    serde_json::json!({"draft": false, "publish_at": null, "visibility": "public"})
}

/// The answer names the draft state that its sender knows. After a build that
/// failed the post is a draft again.
#[tokio::test]
async fn a_publication_that_fails_after_a_save_of_the_text_leaves_a_draft() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
    let operation = queue(&state, owner, &first).await;
    for known in [just_published(), never_public()] {
        let text = text_from_the_older_editor("Edited", &known);
        let response = quick_edit(&state, &token, text).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json(response).await["draft"], known["draft"]);
    }

    fail_build(&state, &operation.id).await;
    let text = text_from_the_older_editor("Edited again", &just_published());
    assert_changed(quick_edit(&state, &token, text).await).await;
    assert_eq!(read_state(&state, &token).await.unwrap()["draft"], true);
}
