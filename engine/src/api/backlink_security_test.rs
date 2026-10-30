//! HTTP regression for backlinks crossing private-space boundaries.

use super::*;
use axum::body::to_bytes;
use axum::http::StatusCode;
use tempfile::TempDir;
use tower::ServiceExt;

#[tokio::test]
async fn backlink_does_not_disclose_post_from_unreadable_space() {
    let tmp = TempDir::new().unwrap();
    let state = rbac_http_test::make_state(tmp.path()).await;
    rbac_http_test::seed_space(&state.pool, tmp.path(), "public", "public").await;
    rbac_http_test::seed_space(&state.pool, tmp.path(), "private", "private").await;
    let (owner, _) = rbac_http_test::create_test_user(
        &state.pool,
        "backlink-owner",
        sakka_db::users::Role::User,
    )
    .await;
    let (_, visitor_token) = rbac_http_test::create_test_user(
        &state.pool,
        "backlink-visitor",
        sakka_db::users::Role::User,
    )
    .await;

    posts::tests::create_post_in_db(&state.pool, "public", "general", "target", owner).await;
    posts::tests::create_post_in_db(&state.pool, "public", "general", "visible", owner).await;
    posts::tests::create_post_in_db(&state.pool, "private", "general", "hidden", owner).await;
    std::fs::write(
        tmp.path().join("content/public/general/target.typ"),
        "---\ntitle = \"Target\"\ndate = \"2026-01-01\"\n---\nVisible target",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("content/public/general/visible.typ"),
        "---\ntitle = \"Visible backlink\"\ndate = \"2026-01-01\"\n---\nA valid [[target]] link",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("content/private/general/hidden.typ"),
        "---\ntitle = \"CTF{private-backlink}\"\ndate = \"2026-01-01\"\n---\nCTF{private-backlink} [[target]]",
    )
    .unwrap();

    let app = router(state);
    let private_read = app
        .clone()
        .oneshot(rbac_http_test::get_request(
            "/spaces/private/general/posts/hidden",
            Some(&visitor_token),
        ))
        .await
        .unwrap();
    assert_eq!(private_read.status(), StatusCode::NOT_FOUND);

    let backlinks = app
        .oneshot(rbac_http_test::get_request(
            "/spaces/public/posts/target/backlinks",
            Some(&visitor_token),
        ))
        .await
        .unwrap();
    assert_eq!(backlinks.status(), StatusCode::OK);
    let body = to_bytes(backlinks.into_body(), usize::MAX).await.unwrap();
    let items: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0]["slug"], "visible");
}
