//! Actions that are refused because a publication of the post waits. It can wait
//! without a build, and the refusal requests one.
use super::draft_actions::{fixture, make_live};
use super::*;
use crate::api::rbac_http_test::put_request;
use sakka_db::post_documents::{DocumentReader, PostDocumentState};

const PUBLISHING: &str = "This post is being published. Try again in a moment.";

struct Waiting {
    _tmp: TempDir,
    state: std::sync::Arc<crate::serve::AppState>,
    token: String,
    owner: i64,
    /// The public post. Its working draft is newer than what waits.
    post: PostDocumentState,
}

impl Waiting {
    /// A public post of which a newer version waits for a build.
    async fn new() -> Self {
        let (tmp, state, token, first) = fixture().await;
        let owner = sqlx::query_scalar("SELECT id FROM users WHERE username='draft-actions'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        make_live(&state.pool, owner, &first).await;
        let folder = tmp.path().join("content/news/general");
        std::fs::create_dir_all(&folder).unwrap();
        let raw: String = sqlx::query_scalar("SELECT raw_post FROM post_document_versions")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        std::fs::write(folder.join("entry.typ"), raw).unwrap();
        let mut waiting = Self {
            _tmp: tmp,
            state,
            token,
            owner,
            post: first,
        };
        waiting.save("Waits").await;
        waiting.queue().await;
        waiting.save("Not published").await;
        waiting
    }

    async fn save(&mut self, body: &str) {
        let actor = sakka_db::test_support::writer(&self.state.pool, self.owner).await;
        let mut next = self.post.document.clone();
        next.body = body.into();
        self.post = sakka_db::post_documents::save_document(
            &self.state.pool,
            actor.grant(),
            &self.post.post_id,
            &self.post.draft_revision,
            next,
            None,
        )
        .await
        .unwrap();
    }

    async fn queue(&self) {
        let actor = sakka_db::test_support::writer(&self.state.pool, self.owner).await;
        sakka_db::publications::posts::enqueue_post(
            &self.state.pool,
            actor.grant(),
            &self.post.post_id,
            &self.post.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
    }

    async fn send(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: serde_json::Value,
    ) -> axum::response::Response {
        crate::api::router(self.state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("content-type", "application/json")
                    .header("cookie", format!("sakka_session={token}"))
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    /// What waits for a build, and what builds have ended.
    async fn publications(&self) -> (i64, i64) {
        // Whatever a request has started ends here, also a build that would
        // follow its own failure.
        self.state.build_queue.idle().await;
        sqlx::query_as(
            "SELECT COALESCE(SUM(CASE WHEN status IN ('queued','building') THEN 1 ELSE 0 END),0),COALESCE(SUM(CASE WHEN status='failed' THEN 1 ELSE 0 END),0) FROM publication_operations",
        )
        .fetch_one(&self.state.pool)
        .await
        .unwrap()
    }

    /// The method, path and body of each action of the document editor.
    fn editor_actions(&self) -> Vec<(&'static str, String, serde_json::Value)> {
        let at = |action: &str| format!("/post-documents/{}{action}", self.post.post_id);
        let request = || uuid::Uuid::new_v4().to_string();
        let revision = &self.post.draft_revision;
        vec![
            (
                "POST",
                at("/publish"),
                serde_json::json!({"expectedRevision":revision,"requestId":request()}),
            ),
            (
                "POST",
                at("/unpublish"),
                serde_json::json!({"requestId":request(),"expectedLiveVersion":1}),
            ),
            (
                "POST",
                at("/discard"),
                serde_json::json!({"expectedRevision":revision}),
            ),
            (
                "PUT",
                at("/location"),
                serde_json::json!({"expectedRevision":revision,"category":"general","slug":"moved"}),
            ),
            (
                "DELETE",
                at(""),
                serde_json::json!({"expectedRevision":revision,"requestId":request()}),
            ),
        ]
    }
}

#[tokio::test]
async fn an_action_of_the_editor_that_is_refused_for_a_publication_requests_its_build() {
    for action in 0..5 {
        let waiting = Waiting::new().await;
        let (method, path, body) = waiting.editor_actions().swap_remove(action);
        assert_eq!(waiting.publications().await, (1, 0), "{method} {path}");
        let response = waiting.send(&waiting.token, method, &path, body).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{method} {path}");
        let answer = json_body(response).await;
        assert_eq!(answer["code"], "publishing_in_progress", "{method} {path}");
        assert_eq!(answer["error"], PUBLISHING, "{method} {path}");
        // One build ran and failed, and nothing asks for another.
        assert_eq!(waiting.publications().await, (0, 1), "{method} {path}");

        let (method, path, body) = waiting.editor_actions().swap_remove(action);
        let response = waiting.send(&waiting.token, method, &path, body).await;
        assert!(
            response.status().is_success(),
            "{method} {path}: {}",
            json_body(response).await
        );
    }
}

#[tokio::test]
async fn an_action_of_the_list_that_is_refused_for_a_publication_requests_its_build() {
    for (method, path, body) in [
        (
            "DELETE",
            "/spaces/news/general/posts/entry",
            serde_json::json!({}),
        ),
        (
            "POST",
            "/spaces/news/general/posts/entry/move",
            serde_json::json!({"target_space":"news","target_category":"extra"}),
        ),
    ] {
        let waiting = Waiting::new().await;
        std::fs::create_dir_all(waiting._tmp.path().join("content/news/extra")).unwrap();
        let response = waiting
            .send(&waiting.token, method, path, body.clone())
            .await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{method}");
        assert_eq!(json_body(response).await["error"], PUBLISHING, "{method}");
        assert_eq!(waiting.publications().await, (0, 1), "{method}");
    }
}

#[tokio::test]
async fn restoring_a_post_whose_removal_waits_requests_its_build() {
    let (_tmp, state, token, first) = fixture().await;
    let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='draft-actions'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    make_live(&state.pool, owner, &first).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    sakka_db::publications::posts::enqueue_post_removal(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let uri = format!("/post-documents/{}/restore", first.post_id);
    let response = crate::api::router(state.clone())
        .oneshot(post_request(
            &uri,
            Some(&token),
            serde_json::json!({"expectedRevision":first.draft_revision,"revision":first.draft_revision}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(response).await["code"], "publishing_in_progress");
    state.build_queue.idle().await;
    let status: String = sqlx::query_scalar(
        "SELECT status FROM publication_operations ORDER BY created_at DESC,revision DESC LIMIT 1",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(status, "failed");
}

#[tokio::test]
async fn somebody_who_may_not_write_the_post_starts_no_build() {
    let waiting = Waiting::new().await;
    let (colleague, token) = create_test_user(
        &waiting.state.pool,
        "colleague",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&waiting.state.pool, colleague, "news", "author").await;
    let mut actions = waiting.editor_actions();
    let list = "/spaces/news/general/posts/entry";
    actions.push(("DELETE", list.into(), serde_json::json!({})));
    actions.push(("PUT", list.into(), serde_json::json!({"title":"Edited"})));
    actions.push((
        "POST",
        format!("{list}/move"),
        serde_json::json!({"target_space":"news","target_category":"extra"}),
    ));
    for (method, path, body) in actions {
        let response = waiting.send(&token, method, &path, body).await;
        assert!(
            matches!(
                response.status(),
                StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
            ),
            "{method} {path}: {}",
            response.status()
        );
        assert_eq!(waiting.publications().await, (1, 0), "{method} {path}");
    }
}

/// The working draft of somebody else is no publication, so nothing is built.
#[tokio::test]
async fn a_conflict_with_another_cause_stays_a_conflict() {
    let mut waiting = Waiting::new().await;
    let older = waiting.editor_actions();
    waiting.save("Newer").await;
    for (method, path, body) in older {
        if path.ends_with("/unpublish") {
            continue;
        }
        let response = waiting.send(&waiting.token, method, &path, body).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{method} {path}");
        assert_eq!(
            json_body(response).await["code"],
            "conflict",
            "{method} {path}"
        );
        assert_eq!(waiting.publications().await, (1, 0), "{method} {path}");
    }
    let head = sakka_db::post_documents::get_document(
        &waiting.state.pool,
        &DocumentReader::new(waiting.owner),
        &waiting.post.post_id,
    )
    .await
    .unwrap();
    assert_eq!(head.draft_revision, waiting.post.draft_revision);
}

/// The schedule that is due was taken over by the publication that waits.
#[tokio::test]
async fn a_new_time_for_a_post_whose_schedule_is_being_published_requests_its_build() {
    let (_tmp, state, token, first) = fixture().await;
    let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='draft-actions'")
        .fetch_one(&state.pool)
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let schedule = |due: &str, version: Option<&str>| sakka_db::post_schedules::ScheduleRequest {
        expected_revision: first.draft_revision.clone(),
        expected_schedule_version: version.map(str::to_owned),
        due_at: due.into(),
        request_id: uuid::Uuid::new_v4().to_string(),
    };
    sakka_db::post_schedules::schedule_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        schedule("2099-01-01T00:00:00Z", None),
    )
    .await
    .unwrap();
    let later = "2099-01-02T00:00:00Z".parse().unwrap();
    assert_eq!(
        sakka_db::post_schedules::dispatch_due_posts(&state.pool, later)
            .await
            .unwrap(),
        1
    );
    let mut request = serde_json::json!({
        "expectedRevision": first.draft_revision,
        "expectedScheduleVersion": "1",
        "dueAt": "2099-02-01T00:00:00Z",
    });
    request["requestId"] = uuid::Uuid::new_v4().to_string().into();
    let response = crate::api::router(state.clone())
        .oneshot(put_request(
            &format!("/post-documents/{}/schedule", first.post_id),
            Some(&token),
            request,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(response).await["code"], "publishing_in_progress");
    state.build_queue.idle().await;
    let waiting: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(waiting, 0);
}

const QUEUE_FULL: &str = "Too many posts are waiting to be published. Try again in a moment.";

/// The queue takes no more until a build has ended a publication.
async fn fill_queue(pool: &sakka_db::Pool) {
    for n in 0..64i64 {
        sqlx::query(sakka_db::sq("INSERT INTO publication_operations(id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES($1,$2,'page',$3,0,'{}','queued',0,0)"))
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(n)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// The build that runs takes what waits as well.
#[tokio::test]
async fn a_refusal_requests_no_build_while_one_runs() {
    use crate::api::post_documents::errors::request_awaited_build;
    let waiting = Waiting::new().await;
    let queue = &waiting.state.build_queue;
    // The build that runs waits for this one.
    let output = waiting._tmp.path().join("public");
    let held = crate::publication::BuildGeneration::begin(&output).unwrap();
    queue.build_background();
    let refusal = sakka_db::post_documents::DocumentError::PublishingInProgress;
    assert!(request_awaited_build(queue, &refusal));
    assert_eq!(queue.requested(), 1);
    drop(held);
    assert_eq!(waiting.publications().await.0, 0);
}

#[tokio::test]
async fn an_action_that_finds_the_queue_full_requests_a_build() {
    for (method, action) in [
        ("POST", "/publish"),
        ("DELETE", ""),
        ("POST", "/restore"),
        ("DELETE", "list"),
    ] {
        let (_tmp, state, token, first) = fixture().await;
        let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='draft-actions'")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        let revision = &first.draft_revision;
        let request = uuid::Uuid::new_v4().to_string();
        if action != "/publish" {
            make_live(&state.pool, owner, &first).await;
        }
        if action == "/restore" {
            let actor = sakka_db::test_support::writer(&state.pool, owner).await;
            let removal = sakka_db::publications::posts::enqueue_post_removal(
                &state.pool,
                actor.grant(),
                &first.post_id,
                revision,
                &request,
            )
            .await
            .unwrap();
            sakka_db::publications::terminal(&state.pool, &removal.id, "failed", "test")
                .await
                .unwrap();
        }
        fill_queue(&state.pool).await;
        let uri = if action == "list" {
            "/spaces/news/general/posts/entry".into()
        } else {
            format!("/post-documents/{}{action}", first.post_id)
        };
        let body = match action {
            "/restore" => serde_json::json!({"expectedRevision":revision,"revision":revision}),
            "list" => serde_json::json!({}),
            _ => serde_json::json!({"expectedRevision":revision,"requestId":request}),
        };
        let response = crate::api::router(state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("content-type", "application/json")
                    .header("cookie", format!("sakka_session={token}"))
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT, "{method} {action}");
        let answer = json_body(response).await;
        assert_eq!(answer["error"], QUEUE_FULL, "{method} {action}");
        if action != "list" {
            assert_eq!(answer["code"], "publication_queue_full");
        }
        assert_eq!(state.build_queue.requested(), 1, "{method} {action}");
    }
}
