//! Taking the access of a post's author changes nothing in the post, so an open
//! investigation of it goes on.

use super::*;

#[tokio::test]
async fn an_investigation_of_a_scheduled_post_outlives_its_authors_access() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE posts SET publish_at='2999-01-01T00:00:00Z' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let content = format!(
        "/admin/investigations/{}/content",
        grant["id"].as_str().unwrap()
    );
    let author: i64 = sqlx::query_scalar("SELECT author_id FROM posts WHERE slug='secret'")
        .fetch_one(&f.state.pool)
        .await
        .unwrap();

    let (status, _, body) = f
        .send(
            Some(&f.token),
            "PATCH",
            &format!("/admin/users/{author}/access"),
            serde_json::json!({"disabled": true}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let blocked: bool =
        sqlx::query_scalar("SELECT access_lost_at IS NOT NULL FROM posts WHERE slug='secret'")
            .fetch_one(&f.state.pool)
            .await
            .unwrap();
    assert!(blocked, "the post is not blocked");

    let view = || f.send(Some(&f.token), "GET", &content, serde_json::json!({}));
    assert_eq!(view().await.0, StatusCode::OK, "after the account change");

    sqlx::query("UPDATE posts SET title='Changed' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    assert_eq!(
        view().await.0,
        StatusCode::GONE,
        "after a change to the post"
    );
}
