//! Windows aliases must not preserve authority over a different physical object.

use super::*;

async fn alias_reuse(operation: &str) {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, user, row) = original_named(tmp.path(), "Photo.png").await;
    let backend = state.default_media_backend();
    assert_eq!(
        std::fs::read(tmp.path().join("media/photo.png")).unwrap(),
        b"old private original",
        "this regression requires Windows case-insensitive storage"
    );
    let job = submit(&state, &row).await;
    let headers = media::test_session_headers(&state.pool, user.id).await;
    let result = match operation {
        "delete" => media::delete(
            State(state.clone()),
            Extension(user.clone()),
            headers.clone(),
            Path("photo.png".into()),
        )
        .await
        .map(|_| ()),
        "move" => media::move_file(
            State(state.clone()),
            Extension(user.clone()),
            headers,
            Json(media::move_ops::MoveMediaRequest {
                from: "photo.png".into(),
                to: "moved.png".into(),
            }),
        )
        .await
        .map(|_| ()),
        "stale" => {
            // Simulate an alias mutation from before the boundary was hardened.
            std::fs::remove_file(tmp.path().join("media/Photo.png")).unwrap();
            Ok(())
        }
        _ => unreachable!(),
    };
    if let Err(error) = result {
        assert_eq!(
            error.0,
            StatusCode::BAD_REQUEST,
            "an alias must be rejected before mutating bytes"
        );
        assert_eq!(
            backend.get(&row.filename).await.unwrap(),
            b"old private original"
        );
        let response = crate::api::router(state)
            .oneshot(
                Request::builder()
                    .uri(job.download_url.unwrap())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "rejected aliases must leave the real source authority intact"
        );
        return;
    }
    let victim = sakka_db::users::create(
        &state.pool,
        "replacement-owner",
        "*",
        sakka_db::users::Role::User,
    )
    .await
    .unwrap();
    let replacement = sakka_db::media::MediaRow {
        filename: "photo.png".into(),
        uploaded_by: Some(victim),
        sha256: "b".repeat(64),
        uploaded_at: 2,
        is_private: true,
        ..row
    };
    let (claim, _) =
        sakka_db::media::uploads::reserve(&state.pool, &replacement, Some(victim), false)
            .await
            .unwrap()
            .unwrap();
    backend
        .upload_new(
            &replacement.filename,
            b"new tenant private bytes",
            "image/png",
        )
        .await
        .unwrap();
    sakka_db::media::uploads::publish(claim, &replacement)
        .await
        .unwrap();
    let response = crate::api::router(state)
        .oneshot(
            Request::builder()
                .uri(job.download_url.unwrap())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    if status.is_success() {
        assert_eq!(&bytes[..], b"new tenant private bytes");
    }
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{operation}: an old capability must not read another owner's replacement through a case alias"
    );
}

#[tokio::test]
async fn alias_delete_cannot_preserve_capability_authority_over_reused_bytes() {
    alias_reuse("delete").await;
}

#[tokio::test]
async fn alias_move_cannot_preserve_capability_authority_over_reused_bytes() {
    alias_reuse("move").await;
}

#[tokio::test]
async fn already_stale_capability_cannot_read_replacement_through_case_alias() {
    alias_reuse("stale").await;
}

#[tokio::test]
async fn create_only_upload_cannot_replace_an_occupied_case_alias() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (state, _, row) = original_named(tmp.path(), "Photo.png").await;
    assert!(matches!(
        state
            .default_media_backend()
            .upload_new("photo.png", b"replacement", "image/png")
            .await,
        Err(sakka_media::UploadNewError::Conflict) | Err(sakka_media::UploadNewError::Rejected(_))
    ));
    assert_eq!(
        state
            .default_media_backend()
            .get(&row.filename)
            .await
            .unwrap(),
        b"old private original"
    );
}
