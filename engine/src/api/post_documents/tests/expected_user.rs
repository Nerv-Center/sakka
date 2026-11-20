//! A post page names the user it was opened for; a session of anyone else is refused before the handler runs.

use super::*;

#[tokio::test]
async fn post_document_http_refuses_a_session_of_another_user_than_the_page_expects() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (a_id, a_token) =
        create_test_user(&state.pool, "expected-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, a_id, "news", "author").await;
    // Only the post's owner or a site admin may save its draft, so B is a site admin.
    let (b_id, b_token) =
        create_test_user(&state.pool, "expected-other", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, b_id, "news", "editor").await;
    let router = crate::api::router(state.clone());
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let body = serde_json::json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "draftSessionId": uuid::Uuid::new_v4().to_string(),
        "category": "general",
        "slug": "expected",
        "document": document,
    });
    let created = router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents",
            Some(&a_token),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let created: serde_json::Value = serde_json::from_slice(
        &to_bytes(created.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(created["draftRevision"], "1");
    let post_id = created["postId"].as_str().unwrap().to_owned();
    let uri = format!("/post-documents/{post_id}");
    let put = |token: &str, expected: Option<i64>, revision: &str, body: &str| -> Request<Body> {
        let mut document = created["document"].clone();
        document["body"] = body.into();
        let payload = serde_json::json!({
            "expectedRevision": revision,
            "requestId": uuid::Uuid::new_v4().to_string(),
            "document": document,
        });
        let mut builder = Request::builder()
            .method("PUT")
            .uri(&uri)
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={token}"));
        if let Some(expected) = expected {
            builder = builder.header("x-sakka-expected-user", expected.to_string());
        }
        builder.body(Body::from(payload.to_string())).unwrap()
    };
    let refused_save = router
        .clone()
        .oneshot(put(&b_token, Some(a_id), "1", "Saved by the wrong user\n"))
        .await
        .unwrap();
    assert_eq!(refused_save.status(), StatusCode::UNAUTHORIZED);
    let refused_save_body: serde_json::Value =
        serde_json::from_slice(&to_bytes(refused_save.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(refused_save_body["code"], "user_changed");

    let mut refused_read = get_request(&uri, Some(&b_token));
    refused_read
        .headers_mut()
        .insert("x-sakka-expected-user", a_id.to_string().parse().unwrap());
    let refused_read = router.clone().oneshot(refused_read).await.unwrap();
    assert_eq!(refused_read.status(), StatusCode::UNAUTHORIZED);

    let unchanged = router
        .clone()
        .oneshot(get_request(&uri, Some(&a_token)))
        .await
        .unwrap();
    assert_eq!(unchanged.status(), StatusCode::OK);
    let unchanged: serde_json::Value = serde_json::from_slice(
        &to_bytes(unchanged.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(unchanged["draftRevision"], "1");
    assert_eq!(unchanged["document"]["body"], "Hello\r\n");

    let matching_save = router
        .clone()
        .oneshot(put(&b_token, Some(b_id), "1", "Saved by the editor\n"))
        .await
        .unwrap();
    assert_eq!(matching_save.status(), StatusCode::OK);

    let unscoped_save = router
        .oneshot(put(&a_token, None, "2", "Saved without the header\n"))
        .await
        .unwrap();
    assert_eq!(unscoped_save.status(), StatusCode::OK);
}
