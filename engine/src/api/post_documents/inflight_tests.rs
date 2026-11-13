//! Held authoring writes must not commit once the presenting credential or grant is gone.
use crate::api::{
    auth::AuthUser,
    content_write_revocation_tests::{finish_after_change, finish_after_revocation},
    rbac_http_test::{
        create_test_user, grant_space_role, make_state, post_request, put_request,
        seed_post_with_file, seed_space,
    },
};
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    routing::{delete, post},
};
use sakka_content::content::source_envelope::SourceEnvelope;
use sakka_db::{post_documents::PostLocation, users::Role};
use serde_json::{Value, json};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

const SPACE: &str = "held-docs";
const HEADS: &str = "SELECT COUNT(*) FROM post_document_heads";
const OPERATIONS: &str = "SELECT COUNT(*) FROM publication_operations";
const SCHEDULES: &str = "SELECT COUNT(*) FROM post_document_schedules";
const SESSIONS: &str = "SELECT COUNT(*) FROM authoring_sessions";

struct Fixture {
    tmp: TempDir,
    state: Arc<crate::serve::AppState>,
    app: Router,
    user_id: i64,
    session: String,
    post: String,
}

fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn raw(body: &str) -> String {
    format!("---\ntitle = \"Held\"\ndate = \"2026-10-27\"\n---\n{body}\n")
}

fn document(body: &str) -> Value {
    serde_json::to_value(SourceEnvelope::parse(raw(body)).unwrap().draft()).unwrap()
}

fn create_body(slug: &str) -> Value {
    json!({
        "requestId": request_id(),
        "draftSessionId": request_id(),
        "category": "general",
        "slug": slug,
        "document": document("Hello"),
    })
}

fn due_tomorrow() -> String {
    (chrono::Utc::now() + chrono::Duration::days(1))
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl Fixture {
    async fn new(visibility: &str, role: Role) -> Self {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), SPACE, visibility).await;
        let (user_id, session) = create_test_user(&state.pool, "held-owner", role).await;
        grant_space_role(&state.pool, user_id, SPACE, "author").await;
        let app = crate::api::router(state.clone());
        let created = app
            .clone()
            .oneshot(post_request(
                &format!("/spaces/{SPACE}/post-documents"),
                Some(&session),
                create_body("held"),
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let created: Value =
            serde_json::from_slice(&to_bytes(created.into_body(), 1024 * 1024).await.unwrap())
                .unwrap();
        let post = created["postId"].as_str().unwrap().to_string();
        Self {
            tmp,
            state,
            app,
            user_id,
            session,
            post,
        }
    }

    fn document_path(&self) -> String {
        format!("/post-documents/{}", self.post)
    }

    fn auth_user(&self) -> AuthUser {
        AuthUser {
            id: self.user_id,
            username: "held-owner".into(),
            role: "user".into(),
        }
    }

    async fn ok_json(&self, request: Request<Body>) -> Value {
        let response = self.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
    }

    async fn revoked(&self, method: &str, path: &str, body: Value) -> StatusCode {
        finish_after_revocation(self.app.clone(), &self.session, method, path, body).await
    }

    async fn without_grant(&self, method: &str, path: &str, body: Value) -> StatusCode {
        let pool = self.state.pool.clone();
        let user_id = self.user_id;
        finish_after_change(
            self.app.clone(),
            &self.session,
            method,
            path,
            body,
            async move {
                sakka_db::permissions::delete(&pool, user_id, SPACE)
                    .await
                    .unwrap();
            },
        )
        .await
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }

    async fn draft_revision(&self) -> i64 {
        sqlx::query_scalar("SELECT draft_revision FROM post_document_heads WHERE post_id=$1")
            .bind(&self.post)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }

    async fn head_location(&self) -> (String, Option<i64>) {
        sqlx::query_as("SELECT slug,deleted_at FROM post_document_heads WHERE post_id=$1")
            .bind(&self.post)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }

    async fn revoke_session(&self) {
        sakka_db::users::update_password_by_id(&self.state.pool, self.user_id, "new")
            .await
            .unwrap();
    }

    async fn save_once(&self) {
        self.ok_json(put_request(
            &self.document_path(),
            Some(&self.session),
            json!({"requestId": request_id(), "expectedRevision": "1", "document": document("Second")}),
        ))
        .await;
    }

    async fn schedule(&self) -> String {
        let schedule = self
            .ok_json(put_request(
                &format!("{}/schedule", self.document_path()),
                Some(&self.session),
                json!({
                    "expectedRevision": "1",
                    "expectedScheduleVersion": null,
                    "dueAt": due_tomorrow(),
                    "requestId": request_id(),
                }),
            ))
            .await;
        schedule["version"].as_str().unwrap().to_string()
    }
}

#[tokio::test]
async fn held_document_create_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let status = f
        .revoked(
            "POST",
            &format!("/spaces/{SPACE}/post-documents"),
            create_body("late"),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(HEADS).await, 1);
}

#[tokio::test]
async fn held_document_save_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let status = f
        .revoked(
            "PUT",
            &f.document_path(),
            json!({"requestId": request_id(), "expectedRevision": "1", "document": document("Late")}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.draft_revision().await, 1);
}

#[tokio::test]
async fn held_document_restore_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    f.save_once().await;
    let status = f
        .revoked(
            "POST",
            &format!("{}/restore", f.document_path()),
            json!({"expectedRevision": "2", "revision": "1"}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.draft_revision().await, 2);
}

#[tokio::test]
async fn held_document_move_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let status = f
        .revoked(
            "PUT",
            &format!("{}/location", f.document_path()),
            json!({"expectedRevision": "1", "category": "general", "slug": "moved"}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.head_location().await.0, "held");
}

#[tokio::test]
async fn held_document_removal_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let status = f
        .revoked(
            "DELETE",
            &f.document_path(),
            json!({"expectedRevision": "1", "requestId": request_id()}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.head_location().await.1, None);
    assert_eq!(f.count(OPERATIONS).await, 0);
}

#[tokio::test]
async fn held_proposal_accept_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let location = |slug: &str| PostLocation {
        space: SPACE.into(),
        category: "general".into(),
        slug: slug.into(),
    };
    sakka_db::post_documents::observe_external_rename(
        &f.state.pool,
        sakka_db::grant_authority::BackgroundWork::file_watcher(),
        &location("held"),
        &location("renamed"),
        &raw("External"),
    )
    .await
    .unwrap();
    let proposals = sakka_db::post_documents::list_external_proposals(
        &f.state.pool,
        &sakka_db::post_documents::DocumentReader::new(f.user_id),
        &f.post,
    )
    .await
    .unwrap();
    let status = f
        .revoked(
            "POST",
            &format!(
                "{}/proposals/{}/accept",
                f.document_path(),
                proposals[0].source_hash
            ),
            json!({"expectedRevision": "1"}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.draft_revision().await, 1);
}

#[tokio::test]
async fn held_publish_cannot_queue_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let status = f
        .revoked(
            "POST",
            &format!("{}/publish", f.document_path()),
            json!({"expectedRevision": "1", "requestId": request_id()}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(OPERATIONS).await, 0);
}

#[tokio::test]
async fn held_schedule_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let status = f
        .revoked(
            "PUT",
            &format!("{}/schedule", f.document_path()),
            json!({
                "expectedRevision": "1",
                "expectedScheduleVersion": null,
                "dueAt": due_tomorrow(),
                "requestId": request_id(),
            }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(SCHEDULES).await, 0);
}

#[tokio::test]
async fn held_schedule_cancel_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let version = f.schedule().await;
    let status = f
        .revoked(
            "DELETE",
            &format!("{}/schedule", f.document_path()),
            json!({"expectedScheduleVersion": version}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let state: String =
        sqlx::query_scalar("SELECT state FROM post_document_schedules WHERE post_id=$1")
            .bind(&f.post)
            .fetch_one(&f.state.pool)
            .await
            .unwrap();
    assert_eq!(state, "waiting");
}

#[tokio::test]
async fn held_bundle_import_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let bundle = f
        .ok_json(crate::api::rbac_http_test::get_request(
            &format!("{}/export?revision=1&format=bundle", f.document_path()),
            Some(&f.session),
        ))
        .await;
    let status = f
        .revoked(
            "POST",
            &format!(
                "/spaces/{SPACE}/post-documents/import?category=general&slug=imported&requestId={}&draftSessionId={}",
                request_id(),
                request_id()
            ),
            bundle,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(HEADS).await, 1);
}

#[tokio::test]
async fn held_draft_preview_cannot_claim_a_session_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    let before = f.count(SESSIONS).await;
    let status = f
        .revoked(
            "POST",
            &format!("/spaces/{SPACE}/post-documents/preview"),
            json!({
                "draftSessionId": request_id(),
                "document": document("Preview"),
                "localRevision": 1,
                "dependencyKey": "key",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(SESSIONS).await, before);
}

/// A request admitted by authentication must still recheck its revoked session.
#[tokio::test]
async fn admitted_first_save_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::User).await;
    seed_post_with_file(
        &f.state.pool,
        f.tmp.path(),
        SPACE,
        "general",
        "legacy",
        f.user_id,
        false,
        "public",
    )
    .await;
    f.revoke_session().await;
    let admitted = Router::new()
        .route(
            "/{space}/{category}/{slug}",
            post(crate::api::post_documents::first_save),
        )
        .layer(Extension(f.auth_user()))
        .with_state(f.state.clone());
    let response = admitted
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/{SPACE}/general/legacy"))
                .header("cookie", format!("sakka_session={}", f.session))
                .header("content-type", "application/json")
                .body(Body::from(json!({
                    "requestId": request_id(), "draftSessionId": uuid::Uuid::new_v4().to_string(), "expectedSourceHash": "captured", "document": document("Legacy")
                }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let error: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["code"], "credential_revoked");
    assert_eq!(f.count(HEADS).await, 1);
}

/// Trash purge must recheck an admitted request after its session is revoked.
#[tokio::test]
async fn admitted_managed_purge_cannot_commit_after_password_change() {
    let f = Fixture::new("public", Role::Admin).await;
    sakka_db::post_documents::tombstone_document(
        &f.state.pool,
        sakka_db::test_support::writer(&f.state.pool, f.user_id)
            .await
            .grant(),
        &f.post,
        "1",
    )
    .await
    .unwrap();
    f.revoke_session().await;
    let admitted = Router::new()
        .route(
            "/{space}/{category}/{slug}",
            delete(crate::api::trash::destroy_route),
        )
        .layer(Extension(AuthUser {
            role: "admin".into(),
            ..f.auth_user()
        }))
        .with_state(f.state.clone());
    let response = admitted
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/{SPACE}/general/held?managedPostId={}&revision=1",
                    f.post
                ))
                .header("cookie", format!("sakka_session={}", f.session))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(f.count(HEADS).await, 1);
}

/// A personal user whose request carries no credential cannot reach a write.
#[tokio::test]
async fn admitted_write_without_a_presented_credential_is_rejected() {
    let f = Fixture::new("public", Role::User).await;
    let admitted = Router::new()
        .route(
            "/{post}",
            axum::routing::put(crate::api::post_documents::save),
        )
        .layer(Extension(f.auth_user()))
        .with_state(f.state.clone());
    let response = admitted
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/{}", f.post))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"requestId": request_id(), "expectedRevision": "1", "document": document("Late")})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(f.draft_revision().await, 1);
}

#[tokio::test]
async fn held_save_without_a_grant_is_denied_in_a_public_space_and_hidden_in_a_private_one() {
    for (visibility, role, expected) in [
        ("public", Role::User, StatusCode::FORBIDDEN),
        ("unlisted", Role::User, StatusCode::FORBIDDEN),
        ("private", Role::User, StatusCode::NOT_FOUND),
        ("private", Role::Admin, StatusCode::NOT_FOUND),
    ] {
        let f = Fixture::new(visibility, role).await;
        let status = f
            .without_grant(
                "PUT",
                &f.document_path(),
                json!({"requestId": request_id(), "expectedRevision": "1", "document": document("Late")}),
            )
            .await;
        assert_eq!(status, expected, "{visibility}");
        assert_eq!(f.draft_revision().await, 1);
    }
}

#[tokio::test]
async fn held_publish_without_a_grant_is_denied_in_a_public_space_and_hidden_in_a_private_one() {
    for (visibility, expected) in [
        ("public", StatusCode::FORBIDDEN),
        ("private", StatusCode::NOT_FOUND),
    ] {
        let f = Fixture::new(visibility, Role::User).await;
        let status = f
            .without_grant(
                "POST",
                &format!("{}/publish", f.document_path()),
                json!({"expectedRevision": "1", "requestId": request_id()}),
            )
            .await;
        assert_eq!(status, expected, "{visibility}");
        assert_eq!(f.count(OPERATIONS).await, 0);
    }
}

#[tokio::test]
async fn held_removal_without_a_grant_is_denied_in_a_public_space_and_hidden_in_a_private_one() {
    for (visibility, expected) in [
        ("public", StatusCode::FORBIDDEN),
        ("private", StatusCode::NOT_FOUND),
    ] {
        let f = Fixture::new(visibility, Role::User).await;
        let status = f
            .without_grant(
                "DELETE",
                &f.document_path(),
                json!({"expectedRevision": "1", "requestId": request_id()}),
            )
            .await;
        assert_eq!(status, expected, "{visibility}");
        assert_eq!(f.head_location().await.1, None);
    }
}

#[tokio::test]
async fn held_preview_without_a_grant_is_denied_in_a_public_space_and_hidden_in_a_private_one() {
    for (visibility, expected) in [
        ("public", StatusCode::FORBIDDEN),
        ("private", StatusCode::NOT_FOUND),
    ] {
        let f = Fixture::new(visibility, Role::User).await;
        let before = f.count(SESSIONS).await;
        let status = f
            .without_grant(
                "POST",
                &format!("/spaces/{SPACE}/post-documents/preview"),
                json!({
                    "draftSessionId": request_id(),
                    "document": document("Preview"),
                    "localRevision": 1,
                    "dependencyKey": "key",
                }),
            )
            .await;
        assert_eq!(status, expected, "{visibility}");
        assert_eq!(f.count(SESSIONS).await, before);
    }
}
