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

const LATER: &str = "2099-01-01T00:00:00Z";

async fn assert_publishing(response: Response, case: &serde_json::Value) {
    assert_eq!(response.status(), StatusCode::CONFLICT, "{case}");
    let answer = json(response).await;
    assert_eq!(answer.get("code"), None, "{case}");
    assert_eq!(
        answer["error"], "This post is being published. Try again in a moment.",
        "{case}"
    );
}

/// The build publishes what was queued, so a change of the draft state, the time
/// or the visibility would be lost.
#[tokio::test]
async fn nothing_but_text_is_saved_while_a_publication_waits() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
    let operation = queue(&state, owner, &first).await;
    let changing = |known: serde_json::Value, field: &str, value: serde_json::Value| {
        let mut save = text_from_the_older_editor("Edited", &known);
        save[field] = value;
        save
    };
    let before = publications(&state).await;
    for is_building in [false, true] {
        if is_building {
            sakka_db::publications::start(&state.pool, &operation.id, &operation.id)
                .await
                .unwrap();
        }
        for save in [
            changing(just_published(), "visibility", "private".into()),
            changing(just_published(), "draft", true.into()),
            changing(just_published(), "publish_at", LATER.into()),
            changing(never_public(), "draft", false.into()),
            serde_json::json!({"title": "Edited", "visibility": "private"}),
            serde_json::json!({"title": "Edited", "publish_at": LATER}),
            serde_json::json!({"title": "Edited", "draft": true}),
            serde_json::json!({"draft": false}),
        ] {
            assert_publishing(quick_edit(&state, &token, save.clone()).await, &save).await;
            let head = document(&state, owner, &first.post_id).await;
            assert_eq!(head.draft_revision, first.draft_revision, "{save}");
            assert_eq!(publications(&state).await, before, "{save}");
        }
    }
    let text = serde_json::json!({"title": "Edited", "visibility": "public", "publish_at": ""});
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
}

/// Between the check of a save and its transaction.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Meanwhile {
    Queued,
    BuildFailed,
    Published,
    /// Somebody else saved the working draft before they published it.
    NewerQueued,
}

/// A save is judged by whether a publication waits. When that is no longer so,
/// nothing is stored. A newer working draft is the conflict that it always is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_publication_that_starts_or_ends_while_a_save_waits_is_seen() {
    use Meanwhile::{BuildFailed, NewerQueued, Published, Queued};
    for meanwhile in [Queued, BuildFailed, Published, NewerQueued] {
        for names_state in [true, false] {
            let tmp = TempDir::new().unwrap();
            let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
            let mut waiting = None;
            let mut save = if meanwhile == BuildFailed {
                waiting = Some(queue(&state, owner, &first).await);
                text_from_the_older_editor("Edited", &just_published())
            } else {
                let mut save = text_from_the_older_editor("Edited", &never_public());
                save["visibility"] = "private".into();
                save
            };
            if !names_state {
                save = serde_json::json!({"title": "Edited"});
            }
            let (reached, resume) =
                crate::api::auth::credential_race_tests::install("record-save", "owner");
            let edit = tokio::spawn({
                let (state, token) = (state.clone(), token.clone());
                async move { quick_edit(&state, &token, save).await }
            });
            tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reached)
                .await
                .unwrap()
                .unwrap();
            let mut head = first.clone();
            match meanwhile {
                Queued => drop(queue(&state, owner, &first).await),
                BuildFailed => fail_build(&state, &waiting.unwrap().id).await,
                Published => publish_record(&state, owner, &first).await,
                NewerQueued => {
                    let mut next = first.document.clone();
                    next.metadata.title = "Of somebody else".into();
                    head = super::save(&state, owner, &first, next).await;
                    queue(&state, owner, &head).await;
                }
            }
            resume.send(()).unwrap();

            let response = edit.await.unwrap();
            if names_state && meanwhile != NewerQueued {
                assert_changed(response).await;
            } else {
                assert_conflict(response).await;
            }
            let after = document(&state, owner, &first.post_id).await;
            assert_eq!(after.document, head.document, "{meanwhile:?} {names_state}");
        }
    }
}
