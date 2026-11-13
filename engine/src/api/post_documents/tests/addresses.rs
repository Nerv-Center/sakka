//! Authenticated HTTP address creation and title-following through the real router.
//! Test data stays in temporary directories and no compiler is invoked.
use super::*;

#[tokio::test]
async fn create_without_slug_follows_the_title_in_any_script() {
    let (_tmp, router, token) = author_router("greek-address-owner").await;
    let response = router
        .oneshot(post_request(
            "/spaces/news/post-documents",
            Some(&token),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "category": "general",
                "document": draft_titled("Ελληνικά"),
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let state = json_body(response).await;
    assert_eq!(state["location"]["slug"], "ellenika");
    assert_eq!(state["addressFollowsTitle"], true);
}

#[tokio::test]
async fn automatic_save_moves_the_address_and_unusable_titles_leave_it_alone() {
    let (_tmp, router, token) = author_router("followed-save-owner").await;
    let response = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents",
            Some(&token),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "category": "general", "document": draft_titled("M"),
            }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut state = json_body(response).await;
    assert_eq!(state["location"]["slug"], "m");
    let uri = format!("/post-documents/{}", state["postId"].as_str().unwrap());
    for (title, expected) in [("My trip", "my-trip"), ("!!!", "my-trip")] {
        let mut document = state["document"].clone();
        document["metadata"]["title"] = title.into();
        let payload = serde_json::json!({
            "requestId": uuid::Uuid::new_v4().to_string(),
            "expectedRevision": state["draftRevision"],
            "kind": "automatic", "editSession": "title-session", "document": document,
        });
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(&uri)
                    .header("content-type", "application/json")
                    .header("cookie", format!("sakka_session={token}"))
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        state = json_body(response).await;
        assert_eq!(state["location"]["slug"], expected);
        assert_eq!(state["addressFollowsTitle"], true);
        let persisted = router
            .clone()
            .oneshot(get_request(&uri, Some(&token)))
            .await
            .unwrap();
        assert_eq!(persisted.status(), StatusCode::OK);
        assert_eq!(json_body(persisted).await, state);
    }
}
