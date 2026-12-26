//! A save or a restore names the schedule its writer saw, and moves only that one.
use super::draft_actions::fixture;
use super::*;
use sakka_db::post_documents::PostDocumentState;

struct Desk {
    _tmp: TempDir,
    state: std::sync::Arc<crate::serve::AppState>,
    token: String,
    first: PostDocumentState,
}

impl Desk {
    async fn new() -> Self {
        let (tmp, state, token, first) = fixture().await;
        Self {
            _tmp: tmp,
            state,
            token,
            first,
        }
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/post-documents/{}{path}", self.first.post_id))
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={}", self.token))
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = crate::api::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        (status, serde_json::from_str(&text).unwrap_or(text.into()))
    }

    /// Schedule the first draft in another tab. Returns the schedule.
    async fn schedule(&self) -> serde_json::Value {
        let (status, schedule) = self
            .send(
                "PUT",
                "/schedule",
                serde_json::json!({
                    "expectedRevision": self.first.draft_revision,
                    "expectedScheduleVersion": null,
                    "dueAt": "2099-01-01T00:00:00Z",
                    "requestId": uuid::Uuid::new_v4().to_string(),
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{schedule}");
        schedule
    }

    fn save_body(&self) -> serde_json::Value {
        let mut document = serde_json::to_value(&self.first.document).unwrap();
        document["body"] = "Edited".into();
        serde_json::json!({
            "requestId": uuid::Uuid::new_v4().to_string(),
            "expectedRevision": self.first.draft_revision,
            "document": document,
        })
    }
}

#[tokio::test]
async fn a_save_that_names_the_schedule_moves_it() {
    let desk = Desk::new().await;
    let schedule = desk.schedule().await;
    let mut body = desk.save_body();
    body["expectedScheduleVersion"] = schedule["version"].clone();
    let (status, saved) = desk.send("PUT", "", body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_ne!(saved["draftRevision"], desk.first.draft_revision);
    assert_eq!(saved["schedule"]["savedRevision"], saved["draftRevision"]);
}

#[tokio::test]
async fn a_save_without_the_field_knows_no_schedule() {
    let desk = Desk::new().await;
    let schedule = desk.schedule().await;
    let (status, saved) = desk.send("PUT", "", desk.save_body()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["document"]["body"], "Edited");
    assert_eq!(saved["schedule"], schedule);
}

#[tokio::test]
async fn a_save_refuses_a_schedule_version_that_is_no_number() {
    let desk = Desk::new().await;
    let mut body = desk.save_body();
    body["expectedScheduleVersion"] = "soon".into();
    let (status, error) = desk.send("PUT", "", body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["code"], "invalid");
}

#[tokio::test]
async fn a_restore_moves_only_the_schedule_it_names() {
    let desk = Desk::new().await;
    let (_, saved) = desk.send("PUT", "", desk.save_body()).await;
    let (status, schedule) = desk
        .send(
            "PUT",
            "/schedule",
            serde_json::json!({
                "expectedRevision": saved["draftRevision"],
                "expectedScheduleVersion": null,
                "dueAt": "2099-01-01T00:00:00Z",
                "requestId": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{schedule}");
    let (status, unaware) = desk
        .send(
            "POST",
            "/restore",
            serde_json::json!({"expectedRevision": saved["draftRevision"], "draftSlot": 1}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{unaware}");
    assert_ne!(unaware["draftRevision"], saved["draftRevision"]);
    assert_eq!(unaware["schedule"], schedule);
    let (status, aware) = desk
        .send(
            "POST",
            "/restore",
            serde_json::json!({
                "expectedRevision": unaware["draftRevision"],
                "expectedScheduleVersion": schedule["version"],
                "draftSlot": 1,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{aware}");
    assert_eq!(aware["schedule"]["savedRevision"], aware["draftRevision"]);
}
