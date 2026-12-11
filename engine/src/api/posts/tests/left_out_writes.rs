//! Writes on content the site build leaves out because a stored slug breaks
//! the identifier rule.
use super::slug_limits::{Author, author};
use axum::http::StatusCode;
use tempfile::TempDir;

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
