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

async fn waiting_publications(state: &AppState) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

/// No build starts while the returned value lives, so a queued publication waits.
fn hold_builds(state: &AppState) -> crate::publication::BuildGeneration {
    crate::publication::BuildGeneration::begin(&state.output_dir).unwrap()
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
    let _builds = hold_builds(&state);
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
            } else if meanwhile == Queued {
                assert_publishing(response, &"text".into()).await;
            } else {
                assert_conflict(response).await;
            }
            if meanwhile == Queued {
                state.build_queue.idle().await;
                assert_eq!(waiting_publications(&state).await, 0, "{names_state}");
            }
            let after = document(&state, owner, &first.post_id).await;
            assert_eq!(after.document, head.document, "{meanwhile:?} {names_state}");
        }
    }
}

/// Whether readers have a public version of the post, and how its row lists it.
async fn listed(state: &AppState, post: &str) -> (i64, bool, String) {
    let retired =
        sqlx::query_scalar("SELECT COUNT(*) FROM post_public_retirements WHERE post_id=$1")
            .bind(post)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let (draft, visibility) =
        sqlx::query_as("SELECT draft,visibility FROM posts WHERE space='news' AND slug='entry'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
    (retired, draft, visibility)
}

/// A post that is made private or withdrawn leaves the site before the build, and
/// stays away when the build fails. An edit of its live copy would bring it back.
#[tokio::test]
async fn an_edit_from_the_list_does_not_bring_back_a_post_that_is_leaving_the_site() {
    for withdraws in [false, true] {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token, _) = fixture(&tmp, "public", true).await;
        let _builds = hold_builds(&state);
        let post: String = sqlx::query_scalar("SELECT post_id FROM post_document_heads")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        let head = document(&state, owner, &post).await;
        let operation = if withdraws {
            let actor = sakka_db::test_support::writer(&state.pool, owner).await;
            sakka_db::publications::posts::enqueue_unpublish_audited(
                &state.pool,
                actor.grant(),
                &post,
                head.live_version.unwrap(),
                &uuid::Uuid::new_v4().to_string(),
                None,
            )
            .await
            .unwrap()
        } else {
            let mut next = head.document.clone();
            next.metadata.visibility = "private".into();
            let head = save(&state, owner, &head, next).await;
            queue(&state, owner, &head).await
        };
        let leaving = listed(&state, &post).await;
        assert_eq!(leaving.0, 1, "withdraws: {withdraws}");
        let source = live(&state, &post).await;

        let edit = serde_json::json!({"title": "Edited"});
        let response = quick_edit(&state, &token, edit.clone()).await;
        assert_eq!(listed(&state, &post).await, leaving, "{withdraws}");
        assert_publishing(response, &edit).await;
        assert_eq!(live(&state, &post).await, source);

        fail_build(&state, &operation.id).await;
        assert_eq!(listed(&state, &post).await, leaving, "{withdraws}");
        let response = quick_edit(&state, &token, edit).await;
        assert_eq!(listed(&state, &post).await, leaving, "{withdraws}");
        assert_eq!(response.status(), StatusCode::CONFLICT, "{withdraws}");
        assert_eq!(
            json(response).await["error"],
            "Open this post in the editor to publish or schedule it."
        );
        assert_eq!(live(&state, &post).await, source);

        let head = document(&state, owner, &post).await;
        publish_record(&state, owner, &head).await;
        assert_eq!(listed(&state, &post).await.0, 0, "{withdraws}");
    }
}

/// The build would make the post public again.
#[tokio::test]
async fn a_public_post_is_not_made_a_draft_while_a_newer_version_waits() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let _builds = hold_builds(&state);
    let mut next = first.document.clone();
    next.metadata.title = "Newer".into();
    let head = save(&state, owner, &first, next).await;
    let operation = queue(&state, owner, &head).await;
    let source = live(&state, &first.post_id).await;
    let file = tmp.path().join("content/news/general/entry.typ");
    let text = std::fs::read_to_string(&file).unwrap();

    let withdraw = serde_json::json!({"draft": true});
    let response = quick_edit(&state, &token, withdraw.clone()).await;
    assert_publishing(response, &withdraw).await;
    assert_eq!(live(&state, &first.post_id).await, source);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    fail_build(&state, &operation.id).await;
    let response = quick_edit(&state, &token, withdraw).await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// A publication can wait without a build: the worker stops when it cannot open
/// the output. An edit that is refused for it starts one.
#[tokio::test]
async fn an_edit_that_is_refused_for_a_publication_requests_its_build() {
    for is_public in [true, false] {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token, first) = if is_public {
            fixture(&tmp, "public", true).await
        } else {
            withdrawn(&tmp, "public", "public").await
        };
        let mut next = first.document.clone();
        next.metadata.title = "Newer".into();
        let head = save(&state, owner, &first, next).await;
        queue(&state, owner, &head).await;
        let edit = if is_public {
            serde_json::json!({"title": "Edited"})
        } else {
            serde_json::json!({"draft": false})
        };
        assert_publishing(quick_edit(&state, &token, edit.clone()).await, &edit).await;

        state.build_queue.idle().await;
        assert_eq!(waiting_publications(&state).await, 0, "{edit}");
        let response = quick_edit(&state, &token, edit).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
}

/// The build publishes the settings that were queued. A save of the text leaves
/// those of the working draft alone and tells its sender nothing new.
#[tokio::test]
async fn text_saved_while_a_publication_waits_changes_no_setting() {
    for (working, time) in [("private", Some(LATER)), ("public", None)] {
        for visibility in ["public", "private"] {
            for draft in [false, true] {
                let tmp = TempDir::new().unwrap();
                let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
                queue(&state, owner, &first).await;
                let mut next = first.document.clone();
                next.metadata.visibility = working.into();
                next.metadata.publish_at = time.map(Into::into);
                save(&state, owner, &first, next).await;
                let known = serde_json::json!({
                    "draft": draft, "publish_at": null, "visibility": visibility,
                });
                let case = format!("{working} {known}");
                let text = text_from_the_older_editor("Edited", &known);
                let response = quick_edit(&state, &token, text).await;
                assert_eq!(response.status(), StatusCode::OK, "{case}");
                let answer = json(response).await;
                assert_eq!(answer["draft"], draft, "{case}");
                assert_eq!(answer["visibility"], visibility, "{case}");
                assert_eq!(answer.get("publish_at"), None, "{case}");
                let stored = document(&state, owner, &first.post_id).await.document;
                assert_eq!(stored.metadata.title, "Edited", "{case}");
                assert_eq!(stored.metadata.visibility, working, "{case}");
                assert_eq!(stored.metadata.publish_at.as_deref(), time, "{case}");
            }
        }
    }
}

/// Nothing of the post was ever public, and reading it finds nothing, so its
/// sender cannot learn otherwise that it is a draft again.
#[tokio::test]
async fn text_is_saved_after_the_first_publication_failed() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    let operation = queue(&state, owner, &first).await;
    fail_build(&state, &operation.id).await;
    assert_eq!(read_state(&state, &token).await, None);
    let text = text_from_the_older_editor("Edited", &just_published());
    for (field, value) in [
        ("draft", true.into()),
        ("publish_at", LATER.into()),
        ("visibility", serde_json::Value::from("private")),
    ] {
        let mut save = text.clone();
        save[field] = value;
        assert_changed(quick_edit(&state, &token, save).await).await;
    }
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.draft_revision, first.draft_revision);

    let before = publications(&state).await;
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
    let answer = json(response).await;
    assert_eq!(
        (&answer["draft"], &answer["visibility"]),
        (&true.into(), &"public".into())
    );
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
    assert_eq!(publications(&state).await, before);

    let mut publish = text_from_the_older_editor("Edited", &never_public());
    publish["draft"] = false.into();
    let response = quick_edit(&state, &token, publish).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["draft"], false);
}

#[tokio::test]
async fn quick_edit_after_a_failed_first_publication() {
    async fn entry(state: &Arc<AppState>, token: &str) -> serde_json::Value {
        let request = crate::api::rbac_http_test::get_request("/spaces/news/posts", Some(token));
        let response = crate::api::router(state.clone())
            .oneshot(request)
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let rows = json(response).await;
        assert_eq!(rows[0]["slug"], "entry");
        rows[0].clone()
    }

    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    let _builds = hold_builds(&state);
    let response = quick_edit(&state, &token, serde_json::json!({"draft": false})).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["draft"], false);
    let operation: String = sqlx::query_scalar(
        "SELECT o.id FROM publication_operations o \
         JOIN post_publication_claims c ON c.operation_id=o.id \
         WHERE c.post_id=$1 AND o.status='queued'",
    )
    .bind(&first.post_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();

    let queued = document(&state, owner, &first.post_id).await;
    assert!(!queued.document.metadata.draft);
    assert_eq!(queued.status.state, post_documents::PostState::Draft);
    assert!(queued.live_version.is_none());
    assert!(queued.published_revision.is_none());
    assert!(queued.schedule.is_none());
    let row = entry(&state, &token).await;
    assert_eq!(row["status"], serde_json::json!(queued.status));

    fail_build(&state, &operation).await;
    assert_eq!(waiting_publications(&state).await, 0);
    assert_eq!(document(&state, owner, &first.post_id).await, queued);
    assert_eq!(entry(&state, &token).await, row);

    // Quick Edit sends only the title. The answer carries the working copy's draft flag.
    let text = serde_json::json!({"title": "Edited"});
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["draft"], false);
    let after_quick_edit = document(&state, owner, &first.post_id).await;
    assert!(!after_quick_edit.document.metadata.draft);
    let edited = entry(&state, &token).await;
    assert_eq!(edited["title"], "Edited");
    assert_eq!(edited["status"]["state"], "draft");

    // A sender that still expects a published post learns it is a draft.
    let text = serde_json::json!({"title": "Edited again", "expected_state": just_published()});
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["draft"], true);
    let head = document(&state, owner, &first.post_id).await;
    assert!(!head.document.metadata.draft);
    assert_eq!(head.document.metadata.title, "Edited again");
    assert_eq!(head.status.state, post_documents::PostState::Draft);
    assert_eq!(publications(&state).await, 1);
}

/// Somebody else published the draft from before the save of a post, between that
/// save and its publication, so this publication waits for theirs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_publication_that_waits_for_an_older_one_requests_its_build() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
    let (reached, resume) =
        crate::api::auth::credential_race_tests::install("record-publish", "owner");
    let publish = serde_json::json!({"title": "Edited", "draft": false});
    let edit = tokio::spawn({
        let (state, token, publish) = (state.clone(), token.clone(), publish.clone());
        async move { quick_edit(&state, &token, publish).await }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reached)
        .await
        .unwrap()
        .unwrap();
    queue(&state, owner, &first).await;
    resume.send(()).unwrap();

    assert_publishing(edit.await.unwrap(), &publish).await;
    state.build_queue.idle().await;
    assert_eq!(waiting_publications(&state).await, 0);
}

/// Takes the public post `head` off the site, by making it private or a draft.
/// The build that does the rest still waits.
async fn take_off_site(
    state: &AppState,
    owner: i64,
    head: &PostDocumentState,
    makes_private: bool,
) -> sakka_db::publications::Operation {
    if makes_private {
        let mut next = head.document.clone();
        next.metadata.visibility = "private".into();
        let head = save(state, owner, head, next).await;
        return queue(state, owner, &head).await;
    }
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_unpublish(
        &state.pool,
        actor.grant(),
        &head.post_id,
        head.live_version.unwrap(),
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap()
}

/// Its live copy and file still hold these values, but readers do not get them.
#[tokio::test]
async fn an_edit_back_to_the_values_of_the_live_copy_is_refused() {
    let open_in_editor = "Open this post in the editor to publish or schedule it.";
    let live = serde_json::json!({"title": "Entry", "visibility": "public", "draft": false});
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let builds = hold_builds(&state);
    let mut next = first.document.clone();
    next.metadata.title = "Newer".into();
    let head = save(&state, owner, &first, next).await;
    queue(&state, owner, &head).await;
    let title = serde_json::json!({"title": "Entry"});
    for edit in [&title, &live] {
        assert_publishing(quick_edit(&state, &token, edit.clone()).await, edit).await;
    }
    drop(builds);

    for makes_private in [false, true] {
        for has_file in [true, false] {
            let tmp = TempDir::new().unwrap();
            let (state, owner, token, first) = fixture(&tmp, "public", true).await;
            let _builds = hold_builds(&state);
            let first = document(&state, owner, &first.post_id).await;
            let operation = take_off_site(&state, owner, &first, makes_private).await;
            if !has_file {
                std::fs::remove_file(tmp.path().join("content/news/general/entry.typ")).unwrap();
            }
            let leaving = listed(&state, &first.post_id).await;
            let edits = [
                serde_json::json!({"visibility": "public"}),
                serde_json::json!({"draft": false}),
                live.clone(),
            ];
            for edit in &edits {
                assert_publishing(quick_edit(&state, &token, edit.clone()).await, edit).await;
            }
            fail_build(&state, &operation.id).await;
            for edit in &edits {
                let case = format!("private: {makes_private}, file: {has_file}, {edit}");
                let response = quick_edit(&state, &token, edit.clone()).await;
                assert_eq!(response.status(), StatusCode::CONFLICT, "{case}");
                assert_eq!(json(response).await["error"], open_in_editor, "{case}");
                assert_eq!(listed(&state, &first.post_id).await, leaving, "{case}");
            }
        }
    }
}
