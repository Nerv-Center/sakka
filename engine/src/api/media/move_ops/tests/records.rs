//! Moving a media file rewrites editor posts and their drafts.

use crate::api::mutation::endpoint_tests::operator;
use crate::api::rbac_http_test::{grant_space_role, post_request, seed_space};
use crate::serve::AppState;
use axum::http::StatusCode;
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{self, DocumentReader, PostDocumentState, VersionOrigin};
use std::{collections::BTreeSet, sync::Arc};
use tempfile::TempDir;
use tower::ServiceExt;

async fn fixture() -> (TempDir, Arc<AppState>, i64, String) {
    let (tmp, state, owner, session) = operator().await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    state
        .backend("local")
        .unwrap()
        .upload("a.png", b"media bytes", "image/png")
        .await
        .unwrap();
    (tmp, state, owner, session)
}

async fn create_record(state: &AppState, owner: i64, space: &str, slug: &str) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    post_documents::create_document(
        &state.pool,
        actor.grant(),
        post_documents::CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: space.into(),
            category: "general".into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-11-13'\n---\n#media(\"a.png\")".into(),
            )
            .unwrap()
            .draft(),
        },
    )
    .await
    .unwrap()
}

async fn publish_record(state: &AppState, owner: i64, first: &PostDocumentState) {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let op = sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&op.snapshot_json).unwrap();
    sakka_db::publications::start(&state.pool, &op.id, &op.id)
        .await
        .unwrap();
    let overlay = sakka_db::publications::posts::list_published_inputs(&state.pool, Some(&input))
        .await
        .unwrap();
    let mut tx = state.pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        &op.id,
        &overlay,
        &BTreeSet::from([first.post_id.clone()]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sakka_db::post_exports::finish(&state.pool, &op.id)
        .await
        .unwrap();
    sakka_db::publications::succeed(&state.pool, &op.id)
        .await
        .unwrap();
    let folder = state
        .project_dir
        .join("content")
        .join(&first.location.space)
        .join(&first.location.category);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join(format!("{}.typ", first.location.slug)),
        input.envelope.raw(),
    )
    .unwrap();
}

async fn rename(state: &Arc<AppState>, session: &str) {
    let response = crate::api::router(state.clone())
        .oneshot(post_request(
            "/admin/media/move",
            Some(session),
            serde_json::json!({"from":"a.png","to":"b.png"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn renaming_an_image_updates_the_live_copy_and_the_draft() {
    let (tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let mut draft = first.document.clone();
    draft.body.push_str("\nUnpublished changes");
    post_documents::save_document(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();
    let reader = DocumentReader::new(owner);
    let before = post_documents::get_document(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(before.status.draft_differs);

    rename(&state, &session).await;

    let sources = post_documents::live_comparison(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(sources.live_source.as_ref().unwrap().contains("\"b.png\""));
    assert!(sources.draft_source.contains("\"b.png\""));
    assert!(sources.draft_source.contains("Unpublished changes"));
    assert!(!sources.live_source.unwrap().contains("Unpublished changes"));
    let after = post_documents::get_document(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(after.status.draft_differs);
    let versions = post_documents::list_versions(&state.pool, &reader, &first.post_id, None, 50)
        .await
        .unwrap();
    assert_eq!(versions.published[0].origin, VersionOrigin::File);
    assert!(
        std::fs::read_to_string(tmp.path().join("content/news/general/entry.typ"))
            .unwrap()
            .contains("\"b.png\"")
    );
}

#[tokio::test]
async fn renaming_an_image_in_a_post_without_draft_changes_moves_the_draft_with_the_live_copy() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let reader = DocumentReader::new(owner);
    let before = post_documents::get_document(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(!before.status.draft_differs);

    rename(&state, &session).await;

    let sources = post_documents::live_comparison(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(sources.draft_source.contains("\"b.png\""));
    assert_eq!(
        sources.live_source.as_deref(),
        Some(sources.draft_source.as_str())
    );
    let after = post_documents::get_document(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert_eq!(
        after.published_revision.as_deref(),
        Some(after.draft_revision.as_str())
    );
    assert!(!after.status.draft_differs);
}

#[tokio::test]
async fn renaming_an_image_in_a_draft_only_post_adds_a_draft_slot() {
    let (tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    assert!(first.live_version.is_none());
    let reader = DocumentReader::new(owner);
    let before = post_documents::list_slots(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();

    rename(&state, &session).await;

    let sources = post_documents::live_comparison(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(sources.draft_source.contains("\"b.png\""));
    assert!(sources.live_source.is_none());
    let after = post_documents::list_slots(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert_eq!(after.len(), before.len() + 1);
    assert!(!after.last().unwrap().kept);
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
}

#[tokio::test]
async fn older_slots_and_versions_keep_the_old_name() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let reader = DocumentReader::new(owner);
    let before = post_documents::list_versions(&state.pool, &reader, &first.post_id, None, 50)
        .await
        .unwrap();
    let slot = before.drafts[0].slot;
    let version = before.published[0].version;

    rename(&state, &session).await;

    let old_slot = post_documents::slot_source(&state.pool, &reader, &first.post_id, slot)
        .await
        .unwrap();
    let old_version =
        post_documents::published_source(&state.pool, &reader, &first.post_id, version)
            .await
            .unwrap();
    assert!(old_slot.source.contains("\"a.png\""));
    assert!(old_version.source.contains("\"a.png\""));
}

#[tokio::test]
async fn one_failing_post_does_not_stop_the_rename() {
    let (_tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "b-good").await;
    let second = create_record(&state, owner, "news", "a-broken").await;
    let broken_revision: i64 = second.draft_revision.parse::<i64>().unwrap() + 1;
    let broken_raw = "#media(\"a.png\")";
    sqlx::query(sakka_db::sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) SELECT post_id,$1,space,category,slug,$2,$3,created_by,created_at FROM post_document_revisions WHERE post_id=$4 AND revision=$5"))
        .bind(broken_revision).bind(broken_raw).bind(post_documents::source_hash(broken_raw))
        .bind(&second.post_id).bind(second.draft_revision.parse::<i64>().unwrap())
        .execute(&state.pool).await.unwrap();
    sqlx::query(sakka_db::sq(
        "UPDATE post_document_heads SET draft_revision=$1,revision_counter=$1 WHERE post_id=$2",
    ))
    .bind(broken_revision)
    .bind(&second.post_id)
    .execute(&state.pool)
    .await
    .unwrap();
    assert!(SourceEnvelope::parse(broken_raw.into()).is_err());

    rename(&state, &session).await;

    let reader = DocumentReader::new(owner);
    let sources = post_documents::live_comparison(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(sources.draft_source.contains("\"b.png\""));
    let unchanged: i64 = sqlx::query_scalar(sakka_db::sq(
        "SELECT draft_revision FROM post_document_heads WHERE post_id=$1",
    ))
    .bind(&second.post_id)
    .fetch_one(&state.pool)
    .await
    .unwrap();
    assert_eq!(unchanged, broken_revision);
}

#[tokio::test]
async fn a_draft_in_a_space_without_write_access_is_left_alone() {
    let (tmp, state, owner, session) = fixture().await;
    seed_space(&state.pool, tmp.path(), "other", "private").await;
    let (other, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "other-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, other, "other", "author").await;
    let first = create_record(&state, other, "other", "entry").await;
    assert!(
        !sakka_db::permissions::list_for_user(&state.pool, owner)
            .await
            .unwrap()
            .iter()
            .any(|p| p.space_slug == "other")
    );

    rename(&state, &session).await;

    let sources =
        post_documents::live_comparison(&state.pool, &DocumentReader::new(other), &first.post_id)
            .await
            .unwrap();
    assert!(sources.draft_source.contains("\"a.png\""));
    let after =
        post_documents::get_document(&state.pool, &DocumentReader::new(other), &first.post_id)
            .await
            .unwrap();
    assert_eq!(after.draft_revision, first.draft_revision);
}

#[tokio::test]
async fn a_published_post_in_a_space_without_write_access_is_left_alone() {
    let (tmp, state, owner, session) = fixture().await;
    seed_space(&state.pool, tmp.path(), "other", "private").await;
    let (other, _) = crate::api::rbac_http_test::create_test_user(
        &state.pool,
        "other-owner",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&state.pool, other, "other", "author").await;
    let first = create_record(&state, other, "other", "entry").await;
    publish_record(&state, other, &first).await;
    assert!(
        !sakka_db::permissions::list_for_user(&state.pool, owner)
            .await
            .unwrap()
            .iter()
            .any(|p| p.space_slug == "other")
    );
    let reader = DocumentReader::new(other);
    let before = post_documents::list_versions(&state.pool, &reader, &first.post_id, None, 50)
        .await
        .unwrap();
    assert_eq!(before.published_total, 1);
    let path = tmp.path().join("content/other/general/entry.typ");
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"a.png\"")
    );

    rename(&state, &session).await;

    let sources = post_documents::live_comparison(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    let live = sources.live_source.unwrap();
    assert!(live.contains("\"a.png\""));
    assert!(!live.contains("\"b.png\""));
    let file = std::fs::read_to_string(path).unwrap();
    assert!(file.contains("\"a.png\""));
    assert!(!file.contains("\"b.png\""));
    let after = post_documents::list_versions(&state.pool, &reader, &first.post_id, None, 50)
        .await
        .unwrap();
    assert_eq!(after.published_total, before.published_total);
    assert_eq!(after.published[0].version, before.published[0].version);
}

#[tokio::test]
async fn moving_two_files_in_one_request_updates_a_post_naming_both() {
    let (tmp, state, owner, session) = fixture().await;
    state
        .backend("local")
        .unwrap()
        .upload("c.png", b"second image", "image/png")
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let mut posts = Vec::new();
    for slug in ["published", "draft-only"] {
        let first = create_record(&state, owner, "news", slug).await;
        let mut draft = first.document;
        draft.body.push_str("\n#media(\"c.png\")");
        let saved = post_documents::save_document(
            &state.pool,
            actor.grant(),
            &first.post_id,
            &first.draft_revision,
            draft,
            None,
        )
        .await
        .unwrap();
        posts.push(saved);
    }
    publish_record(&state, owner, &posts[0]).await;
    assert!(posts[1].live_version.is_none());
    let response = crate::api::router(state.clone())
        .oneshot(post_request(
            "/admin/media/bulk-move",
            Some(&session),
            serde_json::json!({"filenames":["a.png","c.png"],"target_space":"news"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let result: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        result["moved"],
        serde_json::json!([
            {"from":"a.png","to":"news/a.png"},
            {"from":"c.png","to":"news/c.png"},
        ])
    );
    assert!(result["failed"].as_array().unwrap().is_empty(), "{result}");
    assert!(result.get("db_sync_error").is_none(), "{result}");
    let reader = DocumentReader::new(owner);
    let published = post_documents::live_comparison(&state.pool, &reader, &posts[0].post_id)
        .await
        .unwrap();
    let draft_only = post_documents::live_comparison(&state.pool, &reader, &posts[1].post_id)
        .await
        .unwrap();
    let file =
        std::fs::read_to_string(tmp.path().join("content/news/general/published.typ")).unwrap();
    for source in [
        published.live_source.as_ref().unwrap(),
        &published.draft_source,
        &draft_only.draft_source,
        &file,
    ] {
        assert!(source.contains("\"news/a.png\""), "{source}");
        assert!(source.contains("\"news/c.png\""), "{source}");
        assert!(!source.contains("\"a.png\""), "{source}");
        assert!(!source.contains("\"c.png\""), "{source}");
    }
}

/// The queued version still names the old file, and so does the live copy. The
/// working draft names the new one.
#[tokio::test]
async fn renaming_an_image_leaves_the_live_copy_of_a_post_that_is_being_published() {
    let (tmp, state, owner, session) = fixture().await;
    let first = create_record(&state, owner, "news", "entry").await;
    publish_record(&state, owner, &first).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let mut draft = first.document.clone();
    draft.body.push_str("\nNewer text");
    let saved = post_documents::save_document(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        draft,
        None,
    )
    .await
    .unwrap();
    sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &saved.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();

    rename(&state, &session).await;

    let reader = DocumentReader::new(owner);
    let sources = post_documents::live_comparison(&state.pool, &reader, &first.post_id)
        .await
        .unwrap();
    assert!(sources.live_source.unwrap().contains("\"a.png\""));
    assert!(sources.draft_source.contains("\"b.png\""));
    assert!(
        std::fs::read_to_string(tmp.path().join("content/news/general/entry.typ"))
            .unwrap()
            .contains("\"a.png\"")
    );
}
