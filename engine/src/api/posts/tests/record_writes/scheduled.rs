//! An edit outside the document editor changes the text its post is scheduled with.
use super::*;

#[tokio::test]
async fn quick_edit_of_a_scheduled_record_changes_the_scheduled_text() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let schedule = sakka_db::post_schedules::schedule_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        sakka_db::post_schedules::ScheduleRequest {
            expected_revision: first.draft_revision.clone(),
            expected_schedule_version: None,
            due_at: "2099-01-01T00:00:00Z".into(),
            request_id: uuid::Uuid::new_v4().to_string(),
        },
    )
    .await
    .unwrap();
    let response = quick_edit(&state, &token, serde_json::json!({"title":"Edited"})).await;
    let status = response.status();
    let answer = json(response).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
    assert_ne!(head.draft_revision, first.draft_revision);
    let kept = head.schedule.unwrap();
    assert_eq!(kept.saved_revision, head.draft_revision);
    assert_eq!(kept.version, schedule.version);
    assert_eq!(kept.due_at, schedule.due_at);
}
