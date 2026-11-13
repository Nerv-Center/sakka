//! Real router check: removing a public managed post closes old public output in its response.
use super::*;
use crate::api::rbac_http_test::seed_post_with_file;
use sakka_db::build_revision::{guard, mark_published_in, public_pages_ready, read};

#[tokio::test]
async fn removing_a_first_saved_public_post_closes_public_output_and_hides_it_from_readers() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "public-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        "news",
        "general",
        "public",
        uid,
        false,
        "public",
    )
    .await;
    let raw = std::fs::read_to_string(tmp.path().join("content/news/general/public.typ")).unwrap();
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(raw.clone())
        .unwrap()
        .draft();
    let app = crate::api::router(state.clone());
    let adopted = app
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents/resolve/general/public",
            Some(&token),
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(), "expectedSourceHash": sakka_db::post_documents::source_hash(&raw),
                "document": document,
            }),
        ))
        .await
        .unwrap();
    assert_eq!(adopted.status(), StatusCode::OK);
    let adopted: serde_json::Value =
        serde_json::from_slice(&to_bytes(adopted.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    let revision = read(&state.pool).await.unwrap();
    let mut build = guard(&state.pool, revision).await.unwrap();
    mark_published_in(&mut build, revision).await.unwrap();
    build.commit().await.unwrap();
    assert!(public_pages_ready(&state.pool).await.unwrap());
    let reader = app
        .clone()
        .oneshot(get_request("/spaces/news/general/posts/public", None))
        .await
        .unwrap();
    assert_eq!(reader.status(), StatusCode::OK);

    let removed = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/post-documents/{}",
                    adopted["postId"].as_str().unwrap()
                ))
                .header("cookie", format!("sakka_session={token}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "expectedRevision": adopted["draftRevision"],
                        "requestId": uuid::Uuid::new_v4().to_string(),
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(removed.status(), StatusCode::ACCEPTED);
    assert!(!public_pages_ready(&state.pool).await.unwrap());
    let reader = app
        .oneshot(get_request("/spaces/news/general/posts/public", None))
        .await
        .unwrap();
    assert_eq!(reader.status(), StatusCode::NOT_FOUND);
}
