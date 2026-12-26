//! A file stays under its name while a post that names it is being published.

use super::*;
use crate::api::auth::credential_race_tests::install;
use sakka_db::test_support::HANG_LIMIT;

pub(super) const REFUSAL: &str =
    "A post that uses this file is being published. Try again in a moment.";

pub(super) async fn answer(
    state: &Arc<AppState>,
    session: &str,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = crate::api::router(state.clone())
        .oneshot(post_request(path, Some(session), body))
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

pub(super) async fn move_one(
    state: &Arc<AppState>,
    session: &str,
) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({"from":"a.png","to":"b.png"});
    answer(state, session, "/admin/media/move", body).await
}

pub(super) async fn move_both(
    state: &Arc<AppState>,
    session: &str,
) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({"filenames":["a.png","c.png"],"target_space":"news"});
    answer(state, session, "/admin/media/bulk-move", body).await
}

pub(super) async fn upload(state: &AppState, name: &str) {
    let backend = state.backend("local").unwrap();
    backend
        .upload(name, b"second image", "image/png")
        .await
        .unwrap();
}

pub(super) async fn stored(state: &AppState, name: &str) -> bool {
    state.backend("local").unwrap().get(name).await.is_ok()
}

/// Save `body` as the draft of `post`.
pub(super) async fn save(
    state: &AppState,
    owner: i64,
    post: &PostDocumentState,
    body: &str,
) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let mut draft = post.document.clone();
    draft.body = body.into();
    post_documents::save_document(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap()
}

/// Queue a publication of the draft of `post`, without asking for a build.
pub(super) async fn queue(state: &AppState, owner: i64, post: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
}

/// The text that the publication `id` puts online.
pub(super) async fn text_of(state: &AppState, id: &str) -> String {
    let operation = sakka_db::publications::get(&state.pool, id).await;
    let input: PublishedPostInput =
        serde_json::from_str(&operation.unwrap().unwrap().snapshot_json).unwrap();
    input.envelope.raw().to_owned()
}

async fn queued_text(state: &AppState) -> String {
    let id = sakka_db::publications::next_queued_id(&state.pool)
        .await
        .unwrap()
        .unwrap();
    text_of(state, &id).await
}

async fn live_text(state: &AppState, owner: i64, post: &PostDocumentState) -> String {
    post_documents::live_comparison(&state.pool, &DocumentReader::new(owner), &post.post_id)
        .await
        .unwrap()
        .live_source
        .unwrap()
}

async fn assert_refused(state: &Arc<AppState>, session: &str) {
    let builds = state.build_queue.requested();
    let (status, body) = move_one(state, session).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body, serde_json::json!({"error": REFUSAL}));
    assert!(stored(state, "a.png").await);
    assert!(!stored(state, "b.png").await);
    assert!(state.build_queue.requested() > builds);
}

/// The refused rename asks for the build that ends the publication, so the
/// next one goes through and reaches the live copy.
#[tokio::test]
async fn renaming_an_image_of_a_post_that_is_being_published_is_refused() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let saved = save(&state, owner, &first, "#media(\"a.png\")\nNewer text").await;
    queue(&state, owner, &saved).await;

    assert_refused(&state, &session).await;

    tokio::time::timeout(HANG_LIMIT, state.build_queue.idle())
        .await
        .unwrap();
    rename(&state, &session).await;
    let live = live_text(&state, owner, &first).await;
    assert!(live.contains("\"b.png\""), "{live}");
    assert!(!live.contains("\"a.png\""), "{live}");
}

#[tokio::test]
async fn an_image_named_only_by_a_first_publication_is_not_renamed() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    queue(&state, owner, &first).await;
    assert_refused(&state, &session).await;
}

/// When the build fails, the live copy stays, and it still names the file.
#[tokio::test]
async fn an_image_named_only_by_the_live_copy_is_not_renamed() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let saved = save(&state, owner, &first, "No image").await;
    queue(&state, owner, &saved).await;
    assert_refused(&state, &session).await;
}

#[tokio::test]
async fn a_name_that_only_ends_like_a_published_one_is_renamed() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    let saved = save(&state, owner, &first, "#media(\"old/a.png\") a.png").await;
    queue(&state, owner, &saved).await;
    rename(&state, &session).await;
    assert!(stored(&state, "b.png").await);
}

#[tokio::test]
async fn a_bulk_move_leaves_only_the_file_of_a_post_that_is_being_published() {
    let (_tmp, state, owner, session) = fixture().await;
    upload(&state, "c.png").await;
    let first = create_record(&state, owner, "news", "entry").await;
    queue(&state, owner, &first).await;

    let (status, body) = move_both(&state, &session).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_bulk_left_a(&state, &body).await;
}

pub(super) async fn assert_bulk_left_a(state: &AppState, body: &serde_json::Value) {
    assert_eq!(
        body["moved"],
        serde_json::json!([{"from":"c.png","to":"news/c.png"}]),
        "{body}"
    );
    assert_eq!(
        body["failed"],
        serde_json::json!([{"filename":"a.png","error":REFUSAL,"status":409}]),
        "{body}"
    );
    assert!(body.get("db_sync_error").is_none(), "{body}");
    assert!(stored(state, "a.png").await);
    assert!(!stored(state, "news/a.png").await);
    assert!(stored(state, "news/c.png").await);
    assert!(!stored(state, "c.png").await);
}

/// A rename leaves such a post alone, so waiting for it would change nothing.
#[tokio::test]
async fn a_publication_in_a_space_without_write_access_does_not_stop_a_rename() {
    let (tmp, state, _, session) = fixture().await;
    seed_space(&state.pool, tmp.path(), "other", "private").await;
    let (other, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "other-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, other, "other", "author").await;
    let first = create_record(&state, other, "other", "entry").await;
    queue(&state, other, &first).await;
    rename(&state, &session).await;
    assert!(stored(&state, "b.png").await);
}

/// The live copy of a withdrawn post is not public. A new publication of the
/// post counts by the text it publishes.
#[tokio::test]
async fn the_live_copy_of_a_withdrawn_post_does_not_stop_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let document =
        post_documents::get_document(&state.pool, &DocumentReader::new(owner), &first.post_id)
            .await
            .unwrap();
    let operation = sakka_db::publications::posts::enqueue_unpublish(
        &state.pool,
        actor.grant(),
        &first.post_id,
        document.live_version.unwrap(),
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    sakka_db::publications::terminal(&state.pool, &operation.id, "failed", "Build failed")
        .await
        .unwrap();
    assert!(live_text(&state, owner, &first).await.contains("\"a.png\""));
    let saved = save(&state, owner, &document, "No image").await;
    queue(&state, owner, &saved).await;
    rename(&state, &session).await;
    assert!(stored(&state, "b.png").await);
}

#[tokio::test]
async fn the_live_copy_of_a_post_whose_file_was_removed_does_not_stop_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    post_documents::record_file_removal(&state.pool, &first.location)
        .await
        .unwrap();
    let live = live_text(&state, owner, &first).await;
    assert!(live.contains("\"a.png\""), "{live}");
    let saved = save(&state, owner, &first, "No image").await;
    queue(&state, owner, &saved).await;
    rename(&state, &session).await;
    assert!(stored(&state, "b.png").await);
}

/// No build can publish a version that cannot be read.
#[tokio::test]
async fn a_queued_version_that_cannot_be_read_does_not_stop_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    queue(&state, owner, &first).await;
    // The trigger that keeps queued versions as they are.
    #[cfg(feature = "postgres")]
    let trigger = "DROP TRIGGER post_publication_capture_no_update ON publication_operations";
    #[cfg(feature = "sqlite")]
    let trigger = "DROP TRIGGER post_publication_capture_no_update";
    sqlx::query(trigger).execute(&state.pool).await.unwrap();
    sqlx::query("UPDATE publication_operations SET snapshot_json='{}'")
        .execute(&state.pool)
        .await
        .unwrap();
    rename(&state, &session).await;
    assert!(stored(&state, "b.png").await);
}

/// One build is enough for all of them, and without it a publication whose
/// build never ran would keep the files where they are.
#[tokio::test]
async fn a_bulk_move_that_refuses_files_requests_one_build() {
    let (_tmp, state, owner, session) = fixture().await;
    upload(&state, "c.png").await;
    let first = create_record(&state, owner, "news", "entry").await;
    let saved = save(
        &state,
        owner,
        &first,
        "#media(\"a.png\")\n#media(\"c.png\")",
    )
    .await;
    queue(&state, owner, &saved).await;
    let builds = state.build_queue.requested();

    let (status, body) = move_both(&state, &session).await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["failed"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(state.build_queue.requested(), builds + 1);
}

/// The time of a schedule publishes the version that names the new file, also
/// when the draft has moved on since the schedule was made.
#[tokio::test]
async fn a_scheduled_post_is_published_with_the_new_name() {
    for changed in [false, true] {
        let (_tmp, state, owner, session) = fixture().await;
        let first = create_record(&state, owner, "news", "entry").await;
        let actor = sakka_db::test_support::writer(&state.pool, owner).await;
        sakka_db::post_schedules::schedule_post(
            &state.pool,
            actor.grant(),
            &first.post_id,
            sakka_db::post_schedules::ScheduleRequest {
                expected_revision: first.draft_revision.clone(),
                expected_schedule_version: None,
                due_at: "2030-01-01T00:00:00Z".into(),
                request_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
        .unwrap();
        if changed {
            let mut draft = first.document.clone();
            draft.body.push_str("\nHalf-typed");
            post_documents::save_document_once(
                &state.pool,
                actor.grant(),
                &first.post_id,
                &first.draft_revision,
                &uuid::Uuid::new_v4().to_string(),
                draft,
                post_documents::SaveMode {
                    kind: post_documents::SaveKind::Automatic,
                    edit_session: Some("typing".into()),
                    schedule_version: None,
                },
                None,
            )
            .await
            .unwrap();
        }

        rename(&state, &session).await;
        tokio::time::timeout(HANG_LIMIT, state.build_queue.idle())
            .await
            .unwrap();

        let due = "2030-01-01T00:00:01Z".parse().unwrap();
        let admitted = sakka_db::post_schedules::dispatch_due_posts(&state.pool, due).await;
        assert_eq!(admitted.unwrap(), 1);
        let text = queued_text(&state).await;
        assert!(text.contains("\"b.png\""), "{text}");
        assert!(!text.contains("\"a.png\""), "{text}");
        assert!(!text.contains("Half-typed"), "{text}");
    }
}

/// The post is private, so its removal does not withdraw a public page, and only
/// the removal itself keeps its live copy out.
#[tokio::test]
async fn a_post_that_is_being_removed_does_not_stop_a_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let created = create_record(&state, owner, "news", "entry").await;
    let mut document = created.document.clone();
    document.metadata.visibility = "private".into();
    let first = post_documents::save_document(
        &state.pool,
        actor.grant(),
        &created.post_id,
        &created.draft_revision,
        document,
        None,
    )
    .await
    .unwrap();
    publish_record(&state, owner, &first).await;
    sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    rename(&state, &session).await;
    assert!(stored(&state, "b.png").await);
}

/// The files before the one that ends the batch stay where they are, and the
/// publication that kept one of them still gets its build. The caller loses
/// access to the second file after the first one was looked at.
#[tokio::test]
async fn a_bulk_move_that_ends_early_requests_the_build_of_a_refused_file() {
    let (tmp, state, owner, session) = fixture().await;
    seed_space(&state.pool, tmp.path(), "other", "private").await;
    grant_space_role(&state.pool, owner, "other", "author").await;
    upload(&state, "other/hidden.png").await;
    let first = create_record(&state, owner, "news", "entry").await;
    queue(&state, owner, &first).await;
    let builds = state.build_queue.requested();

    let body = serde_json::json!({"filenames":["a.png","other/hidden.png"],"target_space":"news"});
    let (first_claim, resume_first) = install("media-claim", "mutation-operator");
    let moving = {
        let state = state.clone();
        tokio::spawn(async move { answer(&state, &session, "/admin/media/bulk-move", body).await })
    };
    let reached = tokio::time::timeout(HANG_LIMIT, first_claim).await;
    reached.unwrap().unwrap();
    let (second_claim, resume_second) = install("media-claim", "mutation-operator");
    resume_first.send(()).unwrap();
    let reached = tokio::time::timeout(HANG_LIMIT, second_claim).await;
    reached.unwrap().unwrap();
    sakka_db::permissions::delete(&state.pool, owner, "other")
        .await
        .unwrap();
    resume_second.send(()).unwrap();
    let (status, body) = moving.await.unwrap();

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(stored(&state, "a.png").await);
    assert_eq!(state.build_queue.requested(), builds + 1);
}
