//! Authenticated HTTP checks for default explicit saves and automatic session validation.
//! All source and database state lives in a temporary test directory.
use super::*;

async fn exercise(automatic: bool) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "slot-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(RAW.into())
        .unwrap()
        .draft();
    let created = router.clone().oneshot(post_request("/spaces/news/post-documents",Some(&token),serde_json::json!({"requestId":uuid::Uuid::new_v4().to_string(),"draftSessionId":uuid::Uuid::new_v4().to_string(),"category":"general","slug":"slots","document":document}))).await.unwrap();
    assert_eq!(created.status(), StatusCode::OK);
    let first: serde_json::Value = serde_json::from_slice(
        &to_bytes(created.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    let id = first["postId"].as_str().unwrap();
    let mut document = first["document"].clone();
    document["body"] = "Edited".into();
    let mut payload = serde_json::json!({"requestId":uuid::Uuid::new_v4().to_string(),"expectedRevision":"1","document":document});
    if automatic {
        payload["kind"] = "automatic".into();
    }
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/post-documents/{id}"))
                .header("content-type", "application/json")
                .header("cookie", format!("sakka_session={token}"))
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    if automatic {
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let error: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(error["code"], "invalid");
        let current = sakka_db::post_documents::get_document(
            &state.pool,
            &sakka_db::post_documents::DocumentReader::new(uid),
            id,
        )
        .await
        .unwrap();
        assert_eq!(current.draft_revision, "1");
    } else {
        assert_eq!(response.status(), StatusCode::OK);
        let kept: Vec<(i64, bool)> = sqlx::query_as(
            "SELECT revision,kept FROM post_document_draft_slots WHERE post_id=$1 ORDER BY slot",
        )
        .bind(id)
        .fetch_all(&state.pool)
        .await
        .unwrap();
        assert_eq!(kept, vec![(1, false), (2, true)]);
    }
}
#[tokio::test]
async fn save_without_kind_is_an_explicit_save() {
    exercise(false).await;
}
#[tokio::test]
async fn automatic_save_requires_an_edit_session() {
    exercise(true).await;
}
