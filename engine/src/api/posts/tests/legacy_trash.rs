//! A legacy post keeps its author through the Trash, so its author can still
//! edit it after an administrator restores it.
use super::left_out_trash::trash_and_restore_legacy;
use super::slug_limits::author;
use super::{create_post_in_db, create_post_on_disk};
use axum::http::StatusCode;
use tempfile::TempDir;

async fn stored_author(author: &super::slug_limits::Author) -> Option<i64> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT author_id FROM posts WHERE space='news' AND category='general' AND slug='entry'",
    ))
    .fetch_one(&author.state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_legacy_post_restored_from_the_trash_keeps_its_author() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    create_post_on_disk(
        author.state.project_dir.as_path(),
        "news",
        "general",
        "entry",
    );
    create_post_in_db(&author.state.pool, "news", "general", "entry", author.id).await;
    assert_eq!(stored_author(&author).await, Some(author.id));

    let (status, body) = trash_and_restore_legacy(&author, "general", "entry").await;
    assert_eq!(status, StatusCode::OK, "restore: {body}");
    assert_eq!(
        stored_author(&author).await,
        Some(author.id),
        "the post comes back with its author"
    );
    let (status, body) = author
        .send(
            "PUT",
            "/spaces/news/general/posts/entry",
            serde_json::json!({"title": "Edited"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "the author edits the post: {body}");
}
