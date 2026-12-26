//! While a file is renamed, no post that names it is queued for publication.

use super::being_published::*;
use super::*;
use crate::api::auth::credential_race_tests::install;
use crate::api::rbac_http_test::put_request;
use crate::media_renames::HeldNames;
use sakka_db::post_documents::PostScheduleState;
use sakka_db::test_support::HANG_LIMIT;
use serde_json::{Value, json};
use tokio::sync::oneshot;

mod held_names;

const RENAMING: &str = "A file in this post is being renamed. Try again in a moment.";
/// The account that `fixture` signs in.
const OPERATOR: &str = "mutation-operator";
/// The time of the schedules here, and a time after it.
const DUE_AT: &str = "2030-01-01T00:00:00Z";
const LATER: &str = "2030-01-01T00:00:01Z";

async fn current(state: &AppState, owner: i64, post: &PostDocumentState) -> PostDocumentState {
    post_documents::get_document(&state.pool, &DocumentReader::new(owner), &post.post_id)
        .await
        .unwrap()
}

fn publication(post: &PostDocumentState) -> (String, Value) {
    let request = uuid::Uuid::new_v4().to_string();
    (
        format!("/post-documents/{}/publish", post.post_id),
        json!({"expectedRevision": post.draft_revision, "requestId": request}),
    )
}

async fn publish(
    state: &Arc<AppState>,
    session: &str,
    post: &PostDocumentState,
) -> (StatusCode, Value) {
    let (path, body) = publication(post);
    answer(state, session, &path, body).await
}

/// The text of the newest publication of a post, or `None` when there is none.
async fn newest_publication(state: &AppState) -> Option<String> {
    let id: Option<String> = sqlx::query_scalar(
        "SELECT o.id FROM publication_operations o \
         JOIN post_publication_claims c ON c.operation_id=o.id ORDER BY o.revision DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .unwrap();
    match id {
        Some(id) => Some(text_of(state, &id).await),
        None => None,
    }
}

/// Save through the source editor.
async fn put(state: &Arc<AppState>, session: &str, body: Value) -> (StatusCode, Value) {
    let uri = "/spaces/news/general/posts/entry";
    let response = crate::api::router(state.clone())
        .oneshot(put_request(uri, Some(session), body))
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

fn assert_waits_for_rename((status, body): (StatusCode, Value)) {
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body, json!({"code":"file_being_renamed","error":RENAMING}));
}

async fn hold(state: &AppState, name: &str) -> HeldNames {
    state.media_renames.hold(&[name.to_owned()]).await
}

async fn held(state: &AppState) -> Vec<String> {
    state.media_renames.publishing().await.names().to_vec()
}

async fn schedule(state: &AppState, owner: i64, post: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::post_schedules::schedule_post(
        &state.pool,
        actor.grant(),
        &post.post_id,
        sakka_db::post_schedules::ScheduleRequest {
            expected_revision: post.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: DUE_AT.into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
}

/// The scheduler's tick after the due time. The build it waits for fails in this
/// project, which has no theme; only the schedule matters here.
async fn tick(state: &AppState) {
    let (project, now) = (&state.project_dir, LATER.parse().unwrap());
    let (queue, renames) = (&state.build_queue, &state.media_renames);
    let _ = crate::post_schedules::run_tick(project, &state.pool, queue, renames, now).await;
}

type Request = tokio::task::JoinHandle<(StatusCode, Value)>;

/// Start a move that stops at `pause`, and wait until it is there.
async fn stopped_move(
    state: &Arc<AppState>,
    session: &str,
    bulk: bool,
    pause: &'static str,
    key: &str,
) -> (Request, oneshot::Sender<()>) {
    let (started, resume) = install(pause, key);
    let (state, session) = (state.clone(), session.to_owned());
    let request = tokio::spawn(async move {
        if bulk {
            move_both(&state, &session).await
        } else {
            move_one(&state, &session).await
        }
    });
    tokio::time::timeout(HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    (request, resume)
}

/// A move whose file has its new name while the posts still have the old one.
async fn before_the_update(
    state: &Arc<AppState>,
    session: &str,
    bulk: bool,
) -> (Request, oneshot::Sender<()>) {
    let project = state.project_dir.to_string_lossy().into_owned();
    stopped_move(state, session, bulk, "media-reference-admission", &project).await
}

async fn finish((request, resume): (Request, oneshot::Sender<()>)) {
    resume.send(()).unwrap();
    let (status, body) = request.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_publication_during_a_move_is_refused_and_then_gets_the_new_name() {
    for (bulk, to) in [(false, "b.png"), (true, "news/a.png")] {
        let (_tmp, state, owner, session) = fixture().await;
        upload(&state, "c.png").await;
        let first = create_record(&state, owner, "news", "entry").await;

        let moving = before_the_update(&state, &session, bulk).await;
        assert_waits_for_rename(publish(&state, &session, &first).await);
        finish(moving).await;

        let renamed = current(&state, owner, &first).await;
        let (status, body) = publish(&state, &session, &renamed).await;
        assert_eq!(status, StatusCode::ACCEPTED, "bulk={bulk}: {body}");
        let text = text_of(&state, body["id"].as_str().unwrap()).await;
        assert!(text.contains(&format!("\"{to}\"")), "{text}");
        assert!(!text.contains("\"a.png\""), "{text}");
    }
}

#[tokio::test]
async fn a_post_that_comes_due_during_a_rename_goes_out_with_the_new_name() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    schedule(&state, owner, &first).await;
    let schedule = || async { current(&state, owner, &first).await.schedule.unwrap() };

    let moving = before_the_update(&state, &session, false).await;
    tick(&state).await;
    assert_eq!(schedule().await.state, PostScheduleState::Waiting);
    assert!(newest_publication(&state).await.is_none());
    finish(moving).await;
    tick(&state).await;

    let text = newest_publication(&state).await.unwrap();
    assert!(text.contains("\"b.png\""), "{text}");
    assert!(!text.contains("\"a.png\""), "{text}");
}

/// The publisher has read the names and not yet queued the post when the move
/// begins, so the move has to wait before it looks for publications.
#[tokio::test]
async fn a_move_sees_the_publication_that_was_being_queued_before_it() {
    for bulk in [false, true] {
        let (_tmp, state, owner, session) = fixture().await;
        upload(&state, "c.png").await;
        let first = create_record(&state, owner, "news", "entry").await;
        let (started, resume) = install("publish-admission", OPERATOR);
        let publishing = {
            let (state, session) = (state.clone(), session.clone());
            tokio::spawn(async move { publish(&state, &session, &first).await })
        };
        tokio::time::timeout(HANG_LIMIT, started)
            .await
            .unwrap()
            .unwrap();
        let mut moving = {
            let (state, session) = (state.clone(), session.clone());
            tokio::spawn(async move {
                if bulk {
                    move_both(&state, &session).await
                } else {
                    move_one(&state, &session).await
                }
            })
        };
        let early = tokio::time::timeout(std::time::Duration::from_secs(2), &mut moving).await;
        assert!(early.is_err(), "the move did not wait: {early:?}");
        resume.send(()).unwrap();

        let (status, body) = publishing.await.unwrap();
        assert_eq!(status, StatusCode::ACCEPTED, "bulk={bulk}: {body}");
        let (status, body) = moving.await.unwrap();
        if bulk {
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_bulk_left_a(&state, &body).await;
        } else {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body, json!({"error": REFUSAL}));
            assert!(stored(&state, "a.png").await);
        }
    }
}

/// A file that is already in the target space keeps its name.
#[tokio::test]
async fn a_bulk_move_does_not_hold_up_a_post_whose_file_stays() {
    let (_tmp, state, owner, session) = fixture().await;
    upload(&state, "news/c.png").await;
    let first = create_record(&state, owner, "news", "entry").await;
    let other = save(&state, owner, &first, "#media(\"news/c.png\")").await;
    let project = state.project_dir.to_string_lossy().into_owned();
    let (started, resume) = install("media-reference-admission", &project);
    let moving = {
        let (state, session) = (state.clone(), session.clone());
        let body = json!({"filenames":["news/c.png","a.png"],"target_space":"news"});
        tokio::spawn(async move { answer(&state, &session, "/admin/media/bulk-move", body).await })
    };
    tokio::time::timeout(HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let (status, body) = publish(&state, &session, &other).await;
    finish((moving, resume)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert!(stored(&state, "news/a.png").await);
}

#[tokio::test]
async fn a_refused_or_failed_move_frees_the_name() {
    let (_tmp, state, owner, session) = fixture().await;
    upload(&state, "c.png").await;
    let first = create_record(&state, owner, "news", "entry").await;
    let same = json!({"from":"a.png","to":"a.png"});
    let (status, body) = answer(&state, &session, "/admin/media/move", same).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(held(&state).await.is_empty());

    queue(&state, owner, &first).await;
    let (status, body) = move_one(&state, &session).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(held(&state).await.is_empty());
    let (status, body) = move_both(&state, &session).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(held(&state).await.is_empty());
}

/// The rename goes on without its request, and keeps the name until it is done.
#[tokio::test]
async fn a_move_whose_request_is_dropped_keeps_the_name_until_it_ends() {
    for (bulk, pause, to) in [
        (false, "media-move-metadata", "b.png"),
        (true, "media-bulk-move-metadata", "news/a.png"),
    ] {
        let (_tmp, state, owner, session) = fixture().await;
        upload(&state, "c.png").await;
        let first = create_record(&state, owner, "news", "entry").await;
        let (request, resume) = stopped_move(&state, &session, bulk, pause, OPERATOR).await;
        request.abort();
        assert!(request.await.unwrap_err().is_cancelled());
        assert_waits_for_rename(publish(&state, &session, &first).await);
        resume.send(()).unwrap();

        let freed = async {
            while !held(&state).await.is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(HANG_LIMIT, freed).await.unwrap();
        let renamed = current(&state, owner, &first).await;
        assert!(renamed.document.body.contains(to), "bulk={bulk}");
        let (status, body) = publish(&state, &session, &renamed).await;
        assert_eq!(status, StatusCode::ACCEPTED, "bulk={bulk}: {body}");
    }
}

#[tokio::test]
async fn a_post_that_names_another_file_is_published_during_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    let other = save(&state, owner, &first, "#media(\"old/a.png\") a.png").await;
    let _held = hold(&state, "a.png").await;
    let (status, body) = publish(&state, &session, &other).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
}

/// The live copy stays online when the build fails, and the rename skips a post
/// that is being published.
#[tokio::test]
async fn a_post_whose_live_copy_names_the_file_waits_for_the_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let saved = save(&state, owner, &first, "No image").await;
    let names = hold(&state, "a.png").await;
    assert_waits_for_rename(publish(&state, &session, &saved).await);
    drop(names);
    let (status, body) = publish(&state, &session, &saved).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
}

// The rename checks for publications only once, before the file moves, and relies
// on every way to queue a version that visitors get looking at the held names:
// the visual editor and the scheduler above, and the next two. A restore from Git
// edits the live file and queues nothing.

/// The text is saved all the same, and the rename then gives it the new name.
#[tokio::test]
async fn publishing_from_the_source_editor_waits_for_the_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    let edit = |body: &str| json!({"body": body, "draft": false});

    let moving = before_the_update(&state, &session, false).await;
    let text = "#media(\"a.png\")\nFrom the source editor";
    let (status, body) = put(&state, &session, edit(text)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body, json!({"error": RENAMING}));
    assert!(newest_publication(&state).await.is_none());
    finish(moving).await;

    let saved = current(&state, owner, &first).await.document.body;
    assert!(saved.contains("From the source editor"), "{saved}");
    let (status, body) = put(&state, &session, edit(&saved)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let queued = newest_publication(&state).await.unwrap();
    assert!(queued.contains("From the source editor"), "{queued}");
    assert!(queued.contains("\"b.png\""), "{queued}");
    assert!(!queued.contains("\"a.png\""), "{queued}");
}

/// The restore publishes the live version again. A rename does not rewrite a
/// post in the trash, so this holds the name without renaming the file.
#[tokio::test]
async fn a_restore_from_the_trash_waits_for_the_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let removal = sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    sakka_db::publications::terminal(&state.pool, &removal.id, "failed", "Build failed")
        .await
        .unwrap();
    let path = format!("/post-documents/{}/restore", first.post_id);
    let revision = &first.draft_revision;
    let body = json!({"expectedRevision": revision, "revision": revision});
    let names = hold(&state, "a.png").await;
    assert_waits_for_rename(answer(&state, &session, &path, body.clone()).await);
    drop(names);
    let (status, body) = answer(&state, &session, &path, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    assert_eq!(
        count, 3,
        "the first publication, the removal and the new one"
    );
}

/// Nothing visitors get changes, or it only goes away.
#[tokio::test]
async fn saving_a_draft_and_unpublishing_work_during_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    let names = hold(&state, "a.png").await;
    for visibility in ["public", "private"] {
        let text = format!("#media(\"a.png\")\nMore, {visibility}");
        let edit = json!({"body":text,"draft":true,"visibility":visibility});
        let (status, body) = put(&state, &session, edit).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let saved = current(&state, owner, &first).await;
        assert_eq!(saved.document.body.trim_end(), text);
    }
    drop(names);

    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let live = current(&state, owner, &first).await.live_version.unwrap();
    let _names = hold(&state, "a.png").await;
    let path = format!("/post-documents/{}/unpublish", first.post_id);
    let request = uuid::Uuid::new_v4().to_string();
    let body = json!({"requestId": request, "expectedLiveVersion": live});
    let (status, body) = answer(&state, &session, &path, body).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
}

/// The first answer may have been lost on its way.
#[tokio::test]
async fn a_repeated_request_gets_its_first_answer_during_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    let (path, body) = publication(&first);
    let (status, answered) = answer(&state, &session, &path, body.clone()).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answered}");
    let _names = hold(&state, "a.png").await;
    let (status, repeated) = answer(&state, &session, &path, body).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{repeated}");
    assert_eq!(repeated["id"], answered["id"]);
}
