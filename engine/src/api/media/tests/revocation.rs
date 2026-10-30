//! Media mutations must not reserve filenames after the caller is revoked.

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

#[derive(Clone, Copy)]
enum Case {
    Delete,
    BulkDelete,
    Visibility,
    Move,
}

impl Case {
    fn username(self) -> &'static str {
        match self {
            Self::Delete => "held-media-delete",
            Self::BulkDelete => "held-media-bulk-delete",
            Self::Visibility => "held-media-visibility",
            Self::Move => "held-media-move",
        }
    }

    fn request(self, session: &str) -> Request<Body> {
        let (method, uri, payload) = match self {
            Self::Delete => ("DELETE", "/media/ctf_media.svg", None),
            Self::BulkDelete => (
                "POST",
                "/admin/media/bulk-delete",
                Some(json!({"filenames":["ctf_media.svg"]})),
            ),
            Self::Visibility => (
                "PUT",
                "/media/visibility/ctf_media.svg",
                Some(json!({"is_private":false})),
            ),
            Self::Move => (
                "POST",
                "/admin/media/move",
                Some(json!({"from":"ctf_media.svg","to":"ctf_media_moved.svg"})),
            ),
        };
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::COOKIE, format!("sakka_session={session}"));
        if payload.is_some() {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
        }
        builder
            .body(payload.map_or_else(Body::empty, |value| Body::from(value.to_string())))
            .unwrap()
    }
}

async fn held_media_mutation_denied(case: Case, hook: &'static str) {
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let (user_id, session) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        case.username(),
        sakka_db::users::Role::Admin,
    )
    .await;
    let bytes = b"CTF{media_mutation_after_password_change}";
    state
        .backend("local")
        .unwrap()
        .upload_new("ctf_media.svg", bytes, "image/svg+xml")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: "ctf_media.svg".into(),
            content_type: "image/svg+xml".into(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(user_id),
            backend: "local".into(),
            is_private: matches!(case, Case::Visibility),
            probe_json: None,
        },
    )
    .await
    .unwrap();

    let app = crate::api::router(state.clone());
    let (started, resume) = crate::api::auth::credential_race_tests::install(hook, case.username());
    let held = tokio::spawn({
        let app = app.clone();
        let request = case.request(&session);
        async move { app.oneshot(request).await.unwrap() }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started)
        .await
        .expect("media mutation must pass route admission")
        .unwrap();
    sakka_db::users::update_password_by_id(&state.pool, user_id, "new-hash")
        .await
        .unwrap();
    resume.send(()).unwrap();
    let response = held.await.unwrap();
    if matches!(case, Case::BulkDelete) {
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["deleted"], json!([]));
        assert_eq!(body["failed"][0]["filename"], "ctf_media.svg");
    } else {
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let source = sakka_db::media::find(&state.pool, "ctf_media.svg")
        .await
        .unwrap()
        .expect("stale mutation must leave source metadata");
    assert_eq!(source.is_private, matches!(case, Case::Visibility));
    if matches!(case, Case::Visibility) {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let claims: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM media_uploads WHERE filename='ctf_media.svg'")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(claims, 0, "denied visibility must release its claim");
    }
    assert!(
        sakka_db::media::find(&state.pool, "ctf_media_moved.svg")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        state
            .backend("local")
            .unwrap()
            .get("ctf_media.svg")
            .await
            .unwrap(),
        bytes
    );
}

#[tokio::test]
async fn stale_session_cannot_delete_media() {
    held_media_mutation_denied(Case::Delete, "media-claim").await;
}

#[tokio::test]
async fn stale_session_cannot_bulk_delete_media() {
    held_media_mutation_denied(Case::BulkDelete, "media-claim").await;
}

#[tokio::test]
async fn stale_session_cannot_publish_private_media() {
    held_media_mutation_denied(Case::Visibility, "media-claim").await;
}

#[tokio::test]
async fn revoked_visibility_final_write_releases_its_claim() {
    held_media_mutation_denied(Case::Visibility, "media-visibility-final").await;
}

#[tokio::test]
async fn stale_session_cannot_move_media() {
    held_media_mutation_denied(Case::Move, "media-claim").await;
}
