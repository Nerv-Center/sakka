//! Writes on content the site build leaves out because a stored slug breaks
//! the identifier rule. No write may give a post a new address in a space or
//! category the build leaves out.
use super::slug_limits::{Author, LONG_SLUG_LEN, author, json};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use tempfile::TempDir;
use tower::ServiceExt;

/// A category stored with `slug`, as a database row and a directory.
async fn stored_category(author: &Author, slug: &str) {
    sqlx::query(sakka_db::sq(
        "INSERT INTO categories(space,slug,name) VALUES('news',$1,'Long')",
    ))
    .bind(slug)
    .execute(&author.state.pool)
    .await
    .unwrap();
    std::fs::create_dir_all(author.state.project_dir.join("content/news").join(slug)).unwrap();
}

#[tokio::test]
async fn editing_a_category_stored_with_a_long_slug_renames_it_only_with_a_new_name() {
    let tmp = TempDir::new().unwrap();
    let admin = author(&tmp).await.admin().await;
    let slug = "c".repeat(100);
    stored_category(&admin, &slug).await;
    let uri = format!("/spaces/news/categories/{slug}");
    let (status, body) = admin
        .send("PUT", &uri, serde_json::json!({"color": "#336699"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let slugs = |admin: &Author| {
        let pool = admin.state.pool.clone();
        async move {
            sakka_db::categories::list(&pool, "news")
                .await
                .unwrap()
                .into_iter()
                .map(|row| row.slug)
                .collect::<Vec<_>>()
        }
    };
    assert!(slugs(&admin).await.contains(&slug), "the slug is kept");
    let (status, body) = admin
        .send("PUT", &uri, serde_json::json!({"name": "Long reads"}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let after = slugs(&admin).await;
    assert!(
        after.contains(&"long-reads".to_owned()) && !after.contains(&slug),
        "{after:?}"
    );
    assert!(tmp.path().join("content/news/long-reads").is_dir());
}

#[tokio::test]
async fn no_write_gives_a_post_an_address_in_a_category_the_build_leaves_out() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let long = "c".repeat(LONG_SLUG_LEN);
    stored_category(&author, &long).await;

    let (status, body) = author
        .send(
            "POST",
            &format!("/spaces/news/{long}/posts"),
            serde_json::json!({"title": "Entry", "body": "Body"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "legacy create: {body}");
    assert!(body.contains("96"), "{body}");

    let (status, body) = author
        .send(
            "POST",
            "/spaces/news/general/posts",
            serde_json::json!({"title": "Entry", "slug": "entry", "body": "Body"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = author
        .send(
            "POST",
            "/spaces/news/general/posts/entry/move",
            serde_json::json!({"target_space": "news", "target_category": long}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "legacy move: {body}");
    assert!(body.contains("96"), "{body}");

    let (status, body) = author.create_record("record").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let post = json(&body)["postId"].as_str().unwrap().to_owned();
    let response = crate::api::router(author.state.clone())
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/post-documents/{post}/export?revision=1&format=bundle"
                ))
                .header("authorization", format!("Bearer {}", author.token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bundle = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let response = crate::api::router(author.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/spaces/news/post-documents/import?category={long}&slug=copy&requestId={}&draftSessionId={}",
                    uuid::Uuid::new_v4(),
                    uuid::Uuid::new_v4()
                ))
                .header("content-type", "application/vnd.sakka.post-bundle+json")
                .header("authorization", format!("Bearer {}", author.token))
                .body(Body::from(bundle))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body = String::from_utf8_lossy(&body);
    assert_eq!(status, StatusCode::BAD_REQUEST, "bundle restore: {body}");
    assert!(body.contains("96"), "{body}");
}
