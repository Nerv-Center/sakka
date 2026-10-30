//! Media moves may update references only in spaces the caller can write.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn media_move_does_not_rewrite_private_posts_outside_caller_space() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "ref-own", "public").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "ref-victim", "private").await;
    let (owner_id, owner_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "ref-owner",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (outsider_id, outsider_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "ref-outsider",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, owner_id, "ref-victim", "author")
        .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, outsider_id, "ref-own", "author")
        .await;
    crate::api::rbac_http_test::seed_post_with_file(
        &state.pool,
        tmp.path(),
        "ref-victim",
        "general",
        "secret",
        owner_id,
        false,
        "public",
    )
    .await;
    let source = "ref-own/photo.png";
    let destination = "ref-own/renamed.png";
    state
        .backend("local")
        .unwrap()
        .upload(source, b"public photo", "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: source.into(),
            content_type: "image/png".into(),
            size: 12,
            sha256: "fixture".into(),
            uploaded_at: 1,
            uploaded_by: Some(outsider_id),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
    let victim = tmp.path().join("content/ref-victim/general/secret.typ");
    let own = tmp.path().join("content/ref-own/general/own.typ");
    let mut original = std::fs::read_to_string(&victim).unwrap();
    original.push_str(&format!("\n#media(\"{source}\")\n"));
    std::fs::write(&victim, &original).unwrap();
    std::fs::write(&own, &original).unwrap();
    let app = crate::api::router(state);
    let owner_read = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/spaces/ref-victim/general/posts/secret")
                .header("cookie", format!("sakka_session={owner_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(owner_read.status(), StatusCode::OK);
    let private_read = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/spaces/ref-victim/general/posts/secret")
                .header("cookie", format!("sakka_session={outsider_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(private_read.status(), StatusCode::NOT_FOUND);
    let moved = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/admin/media/move")
                .header("cookie", format!("sakka_session={outsider_token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"from":source,"to":destination}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(moved.status(), StatusCode::OK);
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), original);
    assert!(std::fs::read_to_string(&own).unwrap().contains(destination));
}

#[test]
fn bulk_reference_update_skips_spaces_without_write_access() {
    let tmp = tempfile::TempDir::new().unwrap();
    let own = tmp.path().join("content/ref-own/general/post.typ");
    let victim = tmp.path().join("content/ref-victim/general/post.typ");
    std::fs::create_dir_all(own.parent().unwrap()).unwrap();
    std::fs::create_dir_all(victim.parent().unwrap()).unwrap();
    let original = "#media(\"ref-own/photo.png\")";
    std::fs::write(&own, original).unwrap();
    std::fs::write(&victim, original).unwrap();
    super::super::bulk_update_media_references(
        tmp.path(),
        &[super::super::BulkMoveEntry {
            from: "ref-own/photo.png".into(),
            to: "ref-own/renamed.png".into(),
        }],
        &std::collections::HashSet::from(["ref-own".to_string()]),
    );
    assert!(
        std::fs::read_to_string(own)
            .unwrap()
            .contains("ref-own/renamed.png")
    );
    assert_eq!(std::fs::read_to_string(victim).unwrap(), original);
}
