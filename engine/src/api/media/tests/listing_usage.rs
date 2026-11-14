//! Each library entry says where its file is used.

use crate::api::media::tests::usage_drafts::{
    create_post, fixture, get_json, index_media, publish,
};
use crate::api::rbac_http_test::{create_test_user, grant_space_role, seed_space};

#[tokio::test]
async fn listing_reports_two_titles_and_the_total() {
    let (_tmp, state, uid, token) = fixture().await;
    index_media(&state, uid, "known.png").await;
    for (slug, title) in [("z", "Alpha"), ("a", "Gamma"), ("b", "Beta")] {
        let post = create_post(&state, uid, "news", slug, title, "#media(\"known.png\")").await;
        publish(&state, uid, &post).await;
    }
    let listing = get_json(state, &token, "/admin/media?limit=1").await;
    assert_eq!(listing[0]["used_in"]["count"], 3);
    let posts = listing[0]["used_in"]["posts"].as_array().unwrap();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0]["title"], "Alpha");
    assert_eq!(posts[1]["title"], "Beta");
    assert_eq!(posts[0]["in_draft"], false);
}

#[tokio::test]
async fn listing_counts_use_in_a_draft() {
    let (_tmp, state, uid, token) = fixture().await;
    index_media(&state, uid, "known.png").await;
    create_post(
        &state,
        uid,
        "news",
        "entry",
        "Draft title",
        "#media(\"known.png\")",
    )
    .await;
    let listing = get_json(state, &token, "/admin/media").await;
    assert_eq!(listing[0]["used_in"]["count"], 1);
    assert_eq!(listing[0]["used_in"]["posts"][0]["in_draft"], true);
}

#[tokio::test]
async fn listing_hides_posts_the_reader_cannot_see() {
    let (tmp, state, uid, token) = fixture().await;
    index_media(&state, uid, "known.png").await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    grant_space_role(&state.pool, uid, "vault", "author").await;
    for (space, title) in [("news", "Public"), ("vault", "Private")] {
        let post = create_post(&state, uid, space, "entry", title, "#media(\"known.png\")").await;
        publish(&state, uid, &post).await;
    }
    let control = get_json(state.clone(), &token, "/admin/media").await;
    assert_eq!(control[0]["used_in"]["count"], 2);
    let (_, outsider) =
        create_test_user(&state.pool, "outsider", sakka_db::users::Role::Admin).await;
    let listing = get_json(state, &outsider, "/admin/media").await;
    assert_eq!(listing[0]["used_in"]["count"], 1);
    assert_eq!(listing[0]["used_in"]["posts"][0]["title"], "Public");
}

#[tokio::test]
async fn listing_reports_an_unused_file_as_zero() {
    let (_tmp, state, uid, token) = fixture().await;
    index_media(&state, uid, "known.png").await;
    let listing = get_json(state, &token, "/admin/media").await;
    assert_eq!(
        listing[0]["used_in"],
        serde_json::json!({"count": 0, "posts": []})
    );
}
