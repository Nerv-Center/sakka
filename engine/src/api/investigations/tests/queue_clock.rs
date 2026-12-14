//! Content views hold address mutations off while they read, but write only
//! their own audit rows: the publication queue clock stays unchanged.

use super::*;

async fn queue_clock(f: &Fixture) -> i64 {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT last_created_at FROM publication_queue_state WHERE id=1",
    ))
    .fetch_one(&f.state.pool)
    .await
    .unwrap()
}

async fn view(f: &Fixture, id: &str) -> StatusCode {
    f.send(
        Some(&f.token),
        "GET",
        &format!("/admin/investigations/{id}/content"),
        serde_json::json!({}),
    )
    .await
    .0
}

#[tokio::test]
async fn content_views_leave_the_publication_queue_clock_unchanged() {
    let f = Fixture::new().await;
    super::media::seed(&f, "vault/file.txt", b"exact original", "text/plain").await;
    let post = f.grant("/blogs/vault/general/secret/").await;
    let post = post["id"].as_str().unwrap();
    let media = f.grant("/media/vault/file.txt").await;
    let media = media["id"].as_str().unwrap();

    let before = queue_clock(&f).await;
    assert_eq!(view(&f, post).await, StatusCode::OK);
    assert_eq!(queue_clock(&f).await, before, "post view");
    assert_eq!(view(&f, media).await, StatusCode::OK);
    assert_eq!(queue_clock(&f).await, before, "media view");

    assert_eq!(
        f.send(
            Some(&f.token),
            "POST",
            &format!("/admin/investigations/{post}/end"),
            serde_json::json!({}),
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let ended = queue_clock(&f).await;
    assert_eq!(view(&f, post).await, StatusCode::GONE);
    assert_eq!(queue_clock(&f).await, ended, "view of an ended grant");
}
