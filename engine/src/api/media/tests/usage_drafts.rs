//! Usage lookup finds drafts the reader may open.

use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, seed_space,
};
use crate::serve::AppState;
use axum::http::StatusCode;
use sakka_db::post_documents::{self as store, CreateDocumentRequest, PostDocumentState, SaveMode};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

pub(super) async fn fixture() -> (TempDir, Arc<AppState>, i64, String) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "media-owner", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    (tmp, state, uid, token)
}

pub(super) async fn create_post(
    state: &AppState,
    uid: i64,
    space: &str,
    slug: &str,
    title: &str,
    body: &str,
) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let raw = format!("---\ntitle = \"{title}\"\ndate = \"2026-01-01\"\n---\n{body}\n");
    store::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: SaveMode::default(),
            space: space.into(),
            category: "general".into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: sakka_content::content::source_envelope::SourceEnvelope::parse(raw)
                .unwrap()
                .draft(),
        },
    )
    .await
    .unwrap()
}

pub(super) async fn publish(state: &AppState, uid: i64, post: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, uid).await;
    let op = sakka_db::publications::posts::enqueue_post_with(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        Default::default(),
    )
    .await
    .unwrap();
    let sakka_db::publications::Input::Post(input) =
        sakka_db::publications::input(&state.pool, &op)
            .await
            .unwrap()
    else {
        panic!("expected a post publication")
    };
    let generation = uuid::Uuid::new_v4().to_string();
    sakka_db::publications::start(&state.pool, &op.id, &generation)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, Some(&input))
        .await
        .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &generation,
        &overlay,
        &overlay.posts.iter().map(|i| i.post_id.clone()).collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(&state.pool, &generation)
        .await
        .unwrap();
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    let dir = state
        .project_dir
        .join("content")
        .join(&post.location.space)
        .join(&post.location.category);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{}.typ", post.location.slug)),
        input.envelope.raw(),
    )
    .unwrap();
    let current = store::get_document(&state.pool, &store::DocumentReader::new(uid), &post.post_id)
        .await
        .unwrap();
    assert!(current.published_revision.is_some());
}

pub(super) async fn index_media(state: &AppState, uid: i64, filename: &str) {
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: format!("hash-{filename}"),
            uploaded_at: 1,
            uploaded_by: Some(uid),
            backend: "local".into(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

pub(super) async fn request_json(
    state: Arc<AppState>,
    token: &str,
    uri: &str,
) -> (StatusCode, serde_json::Value) {
    let response = crate::api::router(state)
        .oneshot(get_request(uri, Some(token)))
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

pub(super) async fn get_json(state: Arc<AppState>, token: &str, uri: &str) -> serde_json::Value {
    let (status, body) = request_json(state, token, uri).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn an_image_used_only_in_a_draft_shows_as_used() {
    let (_tmp, state, uid, token) = fixture().await;
    let post = create_post(
        &state,
        uid,
        "news",
        "entry",
        "Draft title",
        "#media(\"known.png\")",
    )
    .await;
    assert!(post.published_revision.is_none());
    assert!(
        !state
            .project_dir
            .join("content/news/general/entry.typ")
            .exists()
    );
    let uses = get_json(state, &token, "/admin/media/usage/known.png").await;
    assert_eq!(uses.as_array().unwrap().len(), 1, "{uses}");
    assert_eq!(uses[0]["in_draft"], true);
    assert_eq!(uses[0]["title"], "Draft title");
}

#[tokio::test]
async fn a_post_using_the_file_live_and_in_its_draft_is_listed_once_as_live() {
    let (_tmp, state, uid, token) = fixture().await;
    let post = create_post(
        &state,
        uid,
        "news",
        "entry",
        "Live title",
        "#media(\"known.png\")",
    )
    .await;
    publish(&state, uid, &post).await;
    let uses = get_json(state, &token, "/admin/media/usage/known.png").await;
    assert_eq!(uses.as_array().unwrap().len(), 1, "{uses}");
    assert_eq!(uses[0]["in_draft"], false);
    assert_eq!(uses[0]["title"], "Live title");
}

#[tokio::test]
async fn usage_of_a_draft_in_a_space_the_reader_cannot_see_is_hidden() {
    let (tmp, state, uid, token) = fixture().await;
    seed_space(&state.pool, tmp.path(), "vault", "private").await;
    seed_space(&state.pool, tmp.path(), "other", "public").await;
    grant_space_role(&state.pool, uid, "vault", "author").await;
    create_post(
        &state,
        uid,
        "vault",
        "entry",
        "Hidden title",
        "#media(\"known.png\")",
    )
    .await;
    let owner = get_json(state.clone(), &token, "/admin/media/usage/known.png").await;
    assert_eq!(owner.as_array().unwrap().len(), 1, "owner control: {owner}");
    let (outsider, session) =
        create_test_user(&state.pool, "outsider", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, outsider, "other", "author").await;
    let uses = get_json(state, &session, "/admin/media/usage/known.png").await;
    assert_eq!(uses, serde_json::json!([]));
}

#[tokio::test]
async fn a_filename_with_percent_or_underscore_matches_only_itself() {
    let (_tmp, state, uid, token) = fixture().await;
    for (slug, name) in [
        ("exact", "a_b.png"),
        ("wildcard", "axb.png"),
        ("percent", "a%b.png"),
    ] {
        create_post(
            &state,
            uid,
            "news",
            slug,
            slug,
            &format!("#media(\"{name}\")"),
        )
        .await;
    }
    let uses = get_json(state, &token, "/admin/media/usage/a_b.png").await;
    assert_eq!(uses.as_array().unwrap().len(), 1, "{uses}");
    assert_eq!(uses[0]["slug"], "exact");
}

#[tokio::test]
async fn a_filename_differing_only_in_case_does_not_match() {
    let (_tmp, state, uid, token) = fixture().await;
    create_post(
        &state,
        uid,
        "news",
        "entry",
        "Case",
        "#media(\"Known.png\")",
    )
    .await;
    let control = get_json(state.clone(), &token, "/admin/media/usage/Known.png").await;
    assert_eq!(
        control.as_array().unwrap().len(),
        1,
        "positive control: {control}"
    );
    let uses = get_json(state, &token, "/admin/media/usage/known.png").await;
    assert_eq!(uses, serde_json::json!([]));
}

#[tokio::test]
async fn a_stray_quote_before_a_reference_still_counts_as_use() {
    let (_tmp, state, uid, token) = fixture().await;
    index_media(&state, uid, "a.png").await;
    let post = create_post(
        &state,
        uid,
        "news",
        "entry",
        "Record",
        "No media in the draft.",
    )
    .await;
    publish(&state, uid, &post).await;
    std::fs::write(
        state.project_dir.join("content/news/general/entry.typ"),
        "A 12\" record.\n#media(\"a.png\")",
    )
    .unwrap();

    let uses = get_json(state.clone(), &token, "/admin/media/usage/a.png").await;
    assert_eq!(uses.as_array().unwrap().len(), 1, "{uses}");
    assert_eq!(uses[0]["slug"], "entry");
    assert_eq!(uses[0]["in_draft"], false);
    let listing = get_json(state, &token, "/admin/media").await;
    assert_eq!(listing[0]["filename"], "a.png");
    assert_eq!(listing[0]["used_in"]["count"], 1);
}

#[tokio::test]
async fn a_draft_use_is_hidden_from_a_reader_who_cannot_open_the_draft() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (author_a, token_a) =
        create_test_user(&state.pool, "author-a", sakka_db::users::Role::Admin).await;
    let (reader_b, token_b) =
        create_test_user(&state.pool, "reader-b", sakka_db::users::Role::Admin).await;
    for (uid, role) in [(author_a, "author"), (reader_b, "reader")] {
        grant_space_role(&state.pool, uid, "news", role).await;
    }
    for name in ["a.png", "b.png"] {
        index_media(&state, author_a, name).await;
    }
    let post = create_post(
        &state,
        author_a,
        "news",
        "entry",
        "Entry",
        "#media(\"a.png\")",
    )
    .await;
    publish(&state, author_a, &post).await;
    let actor = sakka_db::test_support::writer(&state.pool, author_a).await;
    let mut draft = post.document.clone();
    draft.body = "#media(\"a.png\")\n#media(\"b.png\")".into();
    store::save_document(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();

    let owner_uses = get_json(state.clone(), &token_a, "/admin/media/usage/b.png").await;
    assert_eq!(owner_uses.as_array().unwrap().len(), 1, "{owner_uses}");
    assert_eq!(owner_uses[0]["slug"], "entry");
    assert_eq!(owner_uses[0]["in_draft"], true);

    let live_uses = get_json(state.clone(), &token_b, "/admin/media/usage/a.png").await;
    assert_eq!(live_uses.as_array().unwrap().len(), 1, "{live_uses}");
    assert_eq!(live_uses[0]["space"], "news");
    assert_eq!(live_uses[0]["category"], "general");
    assert_eq!(live_uses[0]["slug"], "entry");
    assert_eq!(live_uses[0]["in_draft"], false);

    let draft_uses = get_json(state.clone(), &token_b, "/admin/media/usage/b.png").await;
    assert_eq!(draft_uses, serde_json::json!([]));
    let listing = get_json(state, &token_b, "/admin/media?post=news/general/entry").await;
    let names: std::collections::BTreeSet<_> = listing
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["filename"].as_str().unwrap())
        .collect();
    assert_eq!(names, std::collections::BTreeSet::from(["a.png"]));
}
