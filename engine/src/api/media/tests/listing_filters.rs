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

#[tokio::test]
async fn space_media_can_look_up_an_image_beyond_the_latest_500() {
    let (_tmp, state, uid, token) = fixture().await;
    for i in 0..500 {
        index_media(&state, uid, &format!("news/image-{i:03}.png")).await;
    }
    index_media(&state, uid, "news/old.png").await;
    sqlx::query("UPDATE media SET uploaded_at = 0 WHERE filename = 'news/old.png'")
        .execute(&state.pool)
        .await
        .unwrap();

    let default = get_json(state.clone(), &token, "/spaces/news/media").await;
    let default = default.as_array().unwrap();
    assert_eq!(default.len(), 500);
    assert_eq!(default[0]["filename"], "news/image-000.png");
    assert_eq!(default[499]["filename"], "news/image-499.png");

    let named = get_json(
        state,
        &token,
        "/spaces/news/media?names=news%2Fold.png%0A%0Anews%2Fimage-000.png%0Anews%2Fold.png",
    )
    .await;
    assert_eq!(
        named,
        serde_json::json!([
            default[0],
            {
                "filename": "news/old.png",
                "url": "/media/news/old.png",
                "size": 1,
                "content_type": "image/png",
                "is_private": false,
            },
        ])
    );
}

#[tokio::test]
async fn space_media_names_keep_the_normal_read_and_upload_rules() {
    let (tmp, state, uid, writer) = fixture().await;
    seed_space(&state.pool, tmp.path(), "other", "private").await;
    for name in [
        "news/open.png",
        "news/secret.png",
        "news/pending.png",
        "news/unrequested.png",
        "other/open.png",
    ] {
        index_media(&state, uid, name).await;
    }
    sakka_db::media::set_visibility(&state.pool, "news/secret.png", true)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO media_uploads (filename, token, pending, verified)
         VALUES ('news/pending.png', 'pending-test', TRUE, FALSE)",
    )
    .execute(&state.pool)
    .await
    .unwrap();
    let (reader_id, reader) =
        create_test_user(&state.pool, "reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader_id, "news", "reader").await;

    let names = [
        "news%2Fsecret.png",
        "news%2Fpending.png",
        "other%2Fopen.png",
        "news%2Fmissing.png",
        "news%2Fbad%00name.png",
        "news%2Fopen.png",
    ]
    .join("%0A");
    let uri = format!("/spaces/news/media?names={names}");
    for (token, expected) in [
        (&reader, &["news/open.png"][..]),
        (&writer, &["news/open.png", "news/secret.png"][..]),
    ] {
        let listing = get_json(state.clone(), token, &uri).await;
        let filenames: Vec<_> = listing
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["filename"].as_str().unwrap())
            .collect();
        assert_eq!(filenames, expected);
    }
    let (status, body) =
        request_json(state, &reader, "/spaces/other/media?names=other%2Fopen.png").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn space_media_names_require_one_to_100_distinct_names() {
    let (_tmp, state, _uid, token) = fixture().await;
    for names in ["", "%0A"] {
        let uri = format!("/spaces/news/media?names={names}");
        let (status, body) = request_json(state.clone(), &token, &uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }

    let names = (0..100)
        .map(|i| format!("news%2Fmissing-{i}.png"))
        .collect::<Vec<_>>()
        .join("%0A");
    let uri = format!("/spaces/news/media?names={names}");
    let listing = get_json(
        state.clone(),
        &token,
        &format!("{uri}%0Anews%2Fmissing-0.png"),
    )
    .await;
    assert_eq!(listing, serde_json::json!([]));
    let (status, body) = request_json(state, &token, &format!("{uri}%0Anews%2Fextra.png")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}
