//! Media files in spaces whose names equal a fixed segment of a media route.

use super::*;
use sha2::{Digest, Sha256};

/// Spaces named after the fixed `/media/...` segments, plus one ordinary
/// space to compare against. Each name passes the identifier rule.
const SPACES: [&str; 5] = [
    "gallery",
    "visibility",
    "backends",
    "upload-usage",
    "config",
];

async fn seed(state: &crate::serve::AppState, filename: &str, uploaded_by: i64) {
    let bytes = b"route clash bytes";
    state
        .backend("local")
        .unwrap()
        .upload(filename, bytes, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".into(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: Some(uploaded_by),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

/// DELETE /media/{*filename} deletes a file in a space named after a fixed
/// media route segment the same way it deletes one in any other space.
#[tokio::test]
async fn media_delete_in_spaces_named_like_media_routes() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (user_id, token) =
        create_test_user(&state.pool, "clash-author", sakka_db::users::Role::User).await;
    let mut statuses = Vec::new();
    for space in SPACES {
        seed_space(&state.pool, tmp.path(), space, "public").await;
        grant_space_role(&state.pool, user_id, space, "author").await;
        let filename = format!("{space}/x.png");
        seed(&state, &filename, user_id).await;
        let req = axum::http::Request::builder()
            .method("DELETE")
            .uri(format!("/media/{filename}"))
            .header("cookie", format!("sakka_session={token}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from("{}"))
            .unwrap();
        let resp = router(state.clone()).oneshot(req).await.unwrap();
        statuses.push((space, resp.status()));
    }
    assert!(
        statuses.iter().all(|(_, status)| status.is_success()),
        "DELETE statuses: {statuses:?}"
    );
}

/// PUT /media-visibility/{*path} sets the visibility of a file in a space
/// named after a fixed media route segment the same way as in any other space.
#[tokio::test]
async fn media_visibility_in_spaces_named_like_media_routes() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (user_id, token) =
        create_test_user(&state.pool, "clash-author", sakka_db::users::Role::User).await;
    let mut statuses = Vec::new();
    for space in SPACES {
        seed_space(&state.pool, tmp.path(), space, "public").await;
        grant_space_role(&state.pool, user_id, space, "author").await;
        let filename = format!("{space}/x.png");
        seed(&state, &filename, user_id).await;
        let req = axum::http::Request::builder()
            .method("PUT")
            .uri(format!("/media-visibility/{filename}"))
            .header("cookie", format!("sakka_session={token}"))
            .header("content-type", "application/json")
            .body(axum::body::Body::from(r#"{"is_private":true}"#))
            .unwrap();
        let resp = router(state.clone()).oneshot(req).await.unwrap();
        let row = sakka_db::media::find(&state.pool, &filename)
            .await
            .unwrap()
            .unwrap();
        statuses.push((space, resp.status(), row.is_private));
    }
    assert!(
        statuses
            .iter()
            .all(|(_, status, is_private)| status.is_success() && *is_private),
        "PUT statuses and stored visibility: {statuses:?}"
    );
}
