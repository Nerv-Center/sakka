//! Removed proposal routes return the fallback response for an authorized owner.
//! This exercises the router without compiling or reading real project content.
use super::*;

#[tokio::test]
async fn proposal_routes_are_gone() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "former-proposal-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let response = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents",
            Some(&token),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "category": "general", "slug": "entry", "document": document,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let created = json_body(response).await;
    let id = created["postId"].as_str().unwrap();
    let uri = format!("/post-documents/{id}/proposals");
    let fallback = crate::api::unauthorized_response();
    let expected_body = to_bytes(fallback.into_body(), 4096).await.unwrap();
    for request in [
        get_request(&uri, Some(&token)),
        get_request(&format!("{uri}/{}", "0".repeat(64)), Some(&token)),
        post_request(
            &format!("{uri}/{}/accept", "0".repeat(64)),
            Some(&token),
            serde_json::json!({"expectedRevision": "1"}),
        ),
    ] {
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            to_bytes(response.into_body(), 4096).await.unwrap(),
            expected_body
        );
    }
}
