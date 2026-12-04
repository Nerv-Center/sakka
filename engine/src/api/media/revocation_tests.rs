//! Media mutation authorization after a space role changes.

use super::delete;
use crate::api::auth::AuthUser;
use axum::Extension;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};

#[tokio::test]
async fn revoked_space_writer_cannot_delete_own_scoped_private_media() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::posts::tests::make_state(tmp.path()).await;
    let user_id = sakka_db::users::create(
        &state.pool,
        "revoked_uploader",
        "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    crate::api::posts::tests::create_public_space_in_db(&state.pool, "private-proof").await;
    sakka_db::permissions::set(&state.pool, user_id, "private-proof", "author")
        .await
        .unwrap();

    let filename = "private-proof/flag.png";
    let contents = b"private media bytes";
    let backend = state.backend("local").unwrap();
    backend
        .upload(filename, contents, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: contents.len() as i64,
            sha256: "test-revision".into(),
            uploaded_at: 1000,
            uploaded_by: Some(user_id),
            backend: "local".into(),
            is_private: true,
            probe_json: None,
        },
    )
    .await
    .unwrap();

    sakka_db::permissions::delete(&state.pool, user_id, "private-proof")
        .await
        .unwrap();
    let auth_user = AuthUser {
        id: user_id,
        username: "revoked_uploader".into(),
        role: "user".into(),
    };
    let error = delete(
        State(state.clone()),
        Extension(auth_user),
        HeaderMap::new(),
        Path(filename.into()),
    )
    .await
    .unwrap_err();

    assert_eq!(error.0, StatusCode::FORBIDDEN);
    assert!(
        sakka_db::media::find(&state.pool, filename)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(backend.get(filename).await.unwrap(), contents);
}
