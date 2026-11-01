//! Saved private manuscripts must remain discoverable through protected Posts inventory.
use super::*;
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, post_request, put_request, seed_space,
};
use axum::body::to_bytes;
use axum::http::StatusCode;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn json_response(response: axum::response::Response) -> Value {
    assert!(response.status().is_success(), "{}", response.status());
    serde_json::from_slice(
        &to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap()
}
async fn create_manuscript(
    router: &axum::Router,
    token: &str,
    title: &str,
    slug: &str,
    date: &str,
) -> Value {
    let raw = format!("---\ntitle = {title:?}\ndate = {date:?}\ndraft = true\n---\nPRIVATE BODY");
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
        .unwrap()
        .draft();
    let response = router.clone().oneshot(post_request("/spaces/news/post-documents",Some(token),json!({
        "requestId":uuid::Uuid::new_v4().to_string(),"draftSessionId":uuid::Uuid::new_v4().to_string(),
        "category":"general","slug":slug,"document":document
    }))).await.unwrap();
    json_response(response).await
}
async fn inventory(router: &axum::Router, token: &str, path: &str) -> Value {
    let response = router
        .clone()
        .oneshot(get_request(path, Some(token)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .map(|h| h.to_str().unwrap()),
        Some("no-store")
    );
    json_response(response).await
}

#[tokio::test]
async fn managed_catalog_http_saved_new_draft_returns_to_posts_and_stays_private() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "catalog-owner", sakka_db::users::Role::User).await;
    let (_, outsider) =
        create_test_user(&state.pool, "catalog-outsider", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    create_manuscript(
        &router,
        &token,
        "Saved private title",
        "new-draft",
        "2026-10-27",
    )
    .await;
    for path in ["/spaces/news/posts", "/posts/readable"] {
        let response = router
            .clone()
            .oneshot(get_request(path, Some(&token)))
            .await
            .unwrap();
        let body = json_response(response).await;
        assert_eq!(
            body.as_array().unwrap().len(),
            1,
            "new manuscript missing from {path}"
        );
        assert_eq!(body[0]["title"], "Saved private title");
        assert_eq!(body[0]["content_type"], "post");
        let body = inventory(&router, &outsider, path).await;
        assert!(body.as_array().unwrap().is_empty());
    }
    let public = json_response(
        router
            .clone()
            .oneshot(get_request("/posts", None))
            .await
            .unwrap(),
    )
    .await;
    assert!(public.as_array().unwrap().is_empty());
    assert!(
        !tmp.path()
            .join("content/news/general/new-draft.typ")
            .exists()
    );
}

async fn promote(pool: &sakka_db::Pool, uid: i64, post: &str) {
    let actor = sakka_db::post_documents::DocumentActor::without_credential(uid);
    let operation = sakka_db::publications::posts::enqueue_post(
        pool,
        &actor,
        post,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: sakka_content::content::published_inputs::PublishedPostInput =
        serde_json::from_str(&operation.snapshot_json).unwrap();
    let generation = uuid::Uuid::new_v4().to_string();
    sakka_db::publications::start(pool, &operation.id, &generation)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(pool, Some(&input))
        .await
        .unwrap();
    let mut tx = sakka_db::begin_write(pool).await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &generation,
        &overlay,
        &std::collections::BTreeSet::from([post.to_string()]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(pool, &generation)
        .await
        .unwrap();
    sakka_db::publications::succeed(pool, &operation.id)
        .await
        .unwrap();
}

#[tokio::test]
async fn managed_catalog_http_private_b_replaces_own_public_a_without_changing_public_feed() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "catalog-publisher",
        sakka_db::users::Role::User,
    )
    .await;
    let (_, outsider) =
        create_test_user(&state.pool, "catalog-reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let created = create_manuscript(&router, &token, "Public A", "article", "2026-10-26").await;
    let id = created["postId"].as_str().unwrap();
    promote(&state.pool, uid, id).await;
    let mut document = created["document"].clone();
    document["metadata"]["title"] = json!("Private B");
    document["body"] = json!("SECRET B BODY");
    let saved=json_response(router.clone().oneshot(put_request(&format!("/post-documents/{id}"),Some(&token),json!({"requestId":uuid::Uuid::new_v4().to_string(),"expectedRevision":"1","document":document}))).await.unwrap()).await;
    assert_eq!(saved["draftRevision"], "2");
    for path in ["/spaces/news/posts", "/posts/readable"] {
        let response = router
            .clone()
            .oneshot(get_request(path, Some(&token)))
            .await
            .unwrap();
        let own = json_response(response).await;
        assert_eq!(own.as_array().unwrap().len(), 1);
        assert_eq!(own[0]["title"], "Private B");
        assert_eq!(
            inventory(&router, &outsider, path).await[0]["title"],
            "Public A"
        );
    }
    let moved = json_response(
        router
            .clone()
            .oneshot(put_request(
                &format!("/post-documents/{id}/location"),
                Some(&token),
                json!({"expectedRevision":"2","category":"drafts","slug":"moved"}),
            ))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(moved["draftRevision"], "3");
    for path in ["/spaces/news/posts", "/posts/readable"] {
        let own = inventory(&router, &token, path).await;
        assert_eq!(own.as_array().unwrap().len(), 1);
        assert_eq!(own[0]["title"], "Private B");
        assert_eq!(own[0]["category"], "drafts");
        assert_eq!(own[0]["slug"], "moved");
        let reader = inventory(&router, &outsider, path).await;
        assert_eq!(reader.as_array().unwrap().len(), 1);
        assert_eq!(reader[0]["title"], "Public A");
        assert_eq!(reader[0]["category"], "general");
    }
    let public = json_response(
        router
            .clone()
            .oneshot(get_request("/posts", None))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(public[0]["title"], "Public A");
    let exact = json_response(
        router
            .clone()
            .oneshot(get_request("/spaces/news/general/posts/article", None))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(exact["title"], "Public A");
}

#[tokio::test]
async fn managed_catalog_http_authorized_union_paginates_private_and_legacy_rows_together() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "catalog-pager", sakka_db::users::Role::User).await;
    let (other, other_token) =
        create_test_user(&state.pool, "catalog-hidden", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    grant_space_role(&state.pool, other, "news", "author").await;
    create_post_in_db(&state.pool, "news", "general", "legacy", uid).await;
    let router = crate::api::router(state.clone());
    create_manuscript(&router, &token, "Newest private", "newest", "2027-01-01").await;
    create_manuscript(
        &router,
        &other_token,
        "Hidden newer",
        "hidden",
        "2099-01-01",
    )
    .await;
    for base in ["/spaces/news/posts", "/posts/readable"] {
        let mut titles = Vec::new();
        for offset in 0..3 {
            let response = router
                .clone()
                .oneshot(get_request(
                    &format!("{base}?limit=1&offset={offset}"),
                    Some(&token),
                ))
                .await
                .unwrap();
            let rows = json_response(response).await;
            titles.extend(
                rows.as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["title"].as_str().unwrap().to_string()),
            );
        }
        assert_eq!(
            titles,
            ["Newest private", "Test Post"],
            "authorized pagination in {base}"
        );
    }
}

#[tokio::test]
async fn managed_catalog_http_corrupt_projection_is_not_a_source_fallback_and_is_no_store() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "catalog-corruption",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let created =
        create_manuscript(&router, &token, "Canonical title", "article", "2026-10-27").await;
    let id = created["postId"].as_str().unwrap();
    sqlx::query("UPDATE post_document_catalog SET metadata_hash='invalid'")
        .execute(&state.pool)
        .await
        .unwrap();
    for path in ["/spaces/news/posts", "/posts/readable"] {
        let response = router
            .clone()
            .oneshot(get_request(path, Some(&token)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    let source = json_response(
        router
            .clone()
            .oneshot(get_request(&format!("/post-documents/{id}"), Some(&token)))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(source["document"]["metadata"]["title"], "Canonical title");
}

#[tokio::test]
async fn managed_catalog_http_authored_content_type_survives_private_save() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) = create_test_user(
        &state.pool,
        "catalog-custom-type",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    let router = crate::api::router(state.clone());
    let raw = "---\ntitle = \"Typed A\"\ndate = \"2026-10-27\"\ndraft = true\ntype = \"field-notes\" # retained\n---\nBody";
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(raw.into())
        .unwrap()
        .draft();
    let created=json_response(router.clone().oneshot(post_request("/spaces/news/post-documents",Some(&token),json!({"requestId":uuid::Uuid::new_v4().to_string(),"draftSessionId":uuid::Uuid::new_v4().to_string(),"category":"general","slug":"typed","document":document}))).await.unwrap()).await;
    let id = created["postId"].as_str().unwrap();
    let mut changed = created["document"].clone();
    changed["metadata"]["title"] = json!("Typed B");
    let saved=json_response(router.clone().oneshot(put_request(&format!("/post-documents/{id}"),Some(&token),json!({"requestId":uuid::Uuid::new_v4().to_string(),"expectedRevision":"1","document":changed}))).await.unwrap()).await;
    assert!(
        saved["document"]["frontmatter"]["raw"]
            .as_str()
            .unwrap()
            .contains("type = \"field-notes\" # retained")
    );
    for path in ["/spaces/news/posts", "/posts/readable"] {
        let rows = inventory(&router, &token, path).await;
        assert_eq!(rows[0]["content_type"], "field-notes");
        assert_eq!(rows[0]["title"], "Typed B");
    }
}
