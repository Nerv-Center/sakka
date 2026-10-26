//! Usage lookup must exclude posts the caller cannot discover.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn outsider_admin_cannot_discover_private_or_draft_posts_from_media_usage() {
    let tmp = tempfile::TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "usage-vault", "private").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "usage-open", "public").await;
    let (owner_id, owner_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "usage-owner",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (_, outsider_token) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "usage-outsider",
        sakka_db::users::Role::Admin,
    )
    .await;
    crate::api::rbac_http_test::grant_space_role(&state.pool, owner_id, "usage-vault", "author")
        .await;

    for (space, slug, draft, title) in [
        ("usage-vault", "hidden", false, "PRIVATE_USAGE_TITLE_CANARY"),
        ("usage-open", "draft", true, "DRAFT_USAGE_TITLE_CANARY"),
        (
            "usage-open",
            "published",
            false,
            "PUBLIC_USAGE_TITLE_CONTROL",
        ),
    ] {
        crate::api::rbac_http_test::seed_post_with_file(
            &state.pool,
            tmp.path(),
            space,
            "general",
            slug,
            owner_id,
            draft,
            "public",
        )
        .await;
        std::fs::write(
            tmp.path()
                .join("content")
                .join(space)
                .join("general")
                .join(format!("{slug}.typ")),
            format!("// title: {title}\n#media(\"known.png\")\n"),
        )
        .unwrap();
    }

    let app = crate::api::router(state);
    let send = |token: &str| {
        Request::builder()
            .uri("/admin/media/usage/known.png")
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::empty())
            .unwrap()
    };
    let response = app.clone().oneshot(send(&outsider_token)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let outsider: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(outsider.len(), 1, "{outsider:?}");
    assert_eq!(outsider[0]["title"], "PUBLIC_USAGE_TITLE_CONTROL");

    let response = app.oneshot(send(&owner_token)).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let owner: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(owner.len(), 3, "{owner:?}");
}
