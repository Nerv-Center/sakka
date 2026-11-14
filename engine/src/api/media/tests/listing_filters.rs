//! The library lists the files one post uses.

use crate::api::media::tests::usage_drafts::{
    create_post, fixture, get_json, index_media, publish, request_json,
};
use crate::api::rbac_http_test::{create_test_user, grant_space_role, seed_space};
use axum::http::StatusCode;

#[tokio::test]
async fn library_filter_by_post_lists_its_images_from_file_and_draft() {
    let (_tmp, state, uid, token) = fixture().await;
    for name in ["a.png", "b.png", "c.png"] {
        index_media(&state, uid, name).await;
    }
    let post = create_post(&state, uid, "news", "entry", "Entry", "#media(\"a.png\")").await;
    publish(&state, uid, &post).await;
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let mut draft = post.document.clone();
    draft.body = "#media(\"b.png\")".into();
    sakka_db::post_documents::save_document(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();
    let listing = get_json(state, &token, "/admin/media?post=news/general/entry").await;
    let names: std::collections::BTreeSet<_> = listing
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["filename"].as_str().unwrap())
        .collect();
    assert_eq!(names, std::collections::BTreeSet::from(["a.png", "b.png"]));
}

#[tokio::test]
async fn library_filter_by_a_post_the_reader_cannot_see_lists_nothing() {
    let (tmp, state, uid, token) = fixture().await;
    index_media(&state, uid, "a.png").await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    grant_space_role(&state.pool, uid, "vault", "author").await;
    let post = create_post(&state, uid, "vault", "entry", "Hidden", "#media(\"a.png\")").await;
    publish(&state, uid, &post).await;
    let control = get_json(
        state.clone(),
        &token,
        "/admin/media?post=vault/general/entry",
    )
    .await;
    assert_eq!(control.as_array().unwrap().len(), 1);
    let (_, outsider) =
        create_test_user(&state.pool, "outsider", sakka_db::users::Role::Admin).await;
    let listing = get_json(state, &outsider, "/admin/media?post=vault/general/entry").await;
    assert_eq!(listing, serde_json::json!([]));
}

#[tokio::test]
async fn library_filter_with_a_malformed_post_is_refused() {
    let (_tmp, state, _uid, token) = fixture().await;
    let (status, body) = request_json(state, &token, "/admin/media?post=news/general").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "post must be space/category/slug");
}
