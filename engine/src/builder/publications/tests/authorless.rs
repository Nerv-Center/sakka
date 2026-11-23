//! A published post stays public after its author's account is deleted, and
//! the public pages carry no name of that account.
use super::file_edits::{build, fixture, page, publish};
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};

const USERNAME: &str = "zebulon-quill";
const DISPLAY_NAME: &str = "Zebulon Quillfeather";

async fn served(project: &std::path::Path, url: &str) -> String {
    let response = crate::publication::serve(
        project.join("public"),
        Request::builder().uri(url).body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "{url}");
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn published_post_stays_public_after_author_delete() {
    let (tmp, pool, actor, state) = fixture().await;
    sqlx::query(sakka_db::sq(
        "UPDATE users SET username=$1, display_name=$2 WHERE id=$3",
    ))
    .bind(USERNAME)
    .bind(DISPLAY_NAME)
    .bind(actor.user_id)
    .execute(&pool)
    .await
    .unwrap();
    publish(tmp.path(), &pool, &actor, &state).await;

    sakka_db::users::delete(&pool, actor.user_id).await.unwrap();
    build(tmp.path(), &pool).await;

    let (status, html) = page(tmp.path(), "entry").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Captured A"));
    for url in ["/feed.xml", "/search-index.json", "/blogs/news/feed.xml"] {
        let text = served(tmp.path(), url).await;
        assert!(
            text.contains("blogs/news/articles/entry/"),
            "{url} leaves out the post"
        );
    }
    for url in [
        "/blogs/news/articles/entry/index.html",
        "/blogs/news/index.html",
        "/feed.xml",
        "/search-index.json",
    ] {
        let text = served(tmp.path(), url).await;
        assert!(
            !text.contains(USERNAME) && !text.contains(DISPLAY_NAME),
            "{url} names the deleted account"
        );
    }
}
