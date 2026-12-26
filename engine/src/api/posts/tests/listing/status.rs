//! Status, live metadata and contributors of editor posts in the Posts list.
use super::*;
use crate::api::rbac_http_test::{
    create_test_user, get_request, post_request, put_request, seed_space,
};
use axum::{body::to_bytes, http::StatusCode};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{self as documents, CreateDocumentRequest, PostDocumentState};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use tower::ServiceExt;

mod blocked;
mod withdrawn;

async fn fixture(tmp: &TempDir) -> (Arc<AppState>, i64, String) {
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    (state, owner, token)
}

async fn create_record(state: &AppState, owner: i64, slug: &str) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: documents::SaveMode::default(),
            space: "news".into(),
            category: "general".into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Live title'\ndate='2026-11-13'\nvisibility='public'\n---\nBody".into(),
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
    let path = state
        .project_dir
        .join("content/news/general")
        .join(format!("{}.typ", first.location.slug));
    std::fs::write(path, input.envelope.raw()).unwrap();
}

async fn request(
    state: &Arc<AppState>,
    request: axum::http::Request<axum::body::Body>,
    expected: StatusCode,
) -> Value {
    let response = axum::Router::new()
        .nest("/api", crate::api::router(state.clone()))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(status, expected, "{}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}

async fn listed(state: &Arc<AppState>, token: &str, slug: &str) -> Value {
    let rows = request(
        state,
        get_request("/api/spaces/news/posts", Some(token)),
        StatusCode::OK,
    )
    .await;
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["category"] == "general" && row["slug"] == slug)
        .unwrap_or_else(|| panic!("missing general/{slug}: {rows}"))
        .clone()
}

async fn save(state: &Arc<AppState>, token: &str, first: &PostDocumentState, kind: &str) -> Value {
    let mut document = first.document.clone();
    document.body = "New draft body".into();
    document.metadata.title = "Draft title".into();
    document.metadata.visibility = "private".into();
    request(state, put_request(&format!("/api/post-documents/{}", first.post_id), Some(token), json!({
        "requestId": uuid::Uuid::new_v4().to_string(), "expectedRevision": first.draft_revision,
        "kind": kind, "editSession": "listing-session", "document": document,
    })), StatusCode::OK).await
}

async fn contributor_count(state: &AppState, slug: &str, user: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM post_contributors WHERE space='news' AND category='general' AND slug=$1 AND user_id=$2")
        .bind(slug).bind(user).fetch_one(&state.pool).await.unwrap()
}

#[tokio::test]
async fn a_published_record_is_listed_as_published_after_publish() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let first = create_record(&state, owner, "published").await;
    publish_record(&state, owner, &first).await;
    let entry = listed(&state, &token, "published").await;
    assert_eq!(entry["status"]["state"], "published");
    assert_eq!(entry["status"]["draftDiffers"], false);
    assert_eq!(entry["status"]["live"]["version"], 1);
    assert_eq!(entry["status"]["live"]["publishedBy"]["id"], owner);
}

#[tokio::test]
async fn a_record_with_unpublished_changes_is_listed_with_draft_differs() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let first = create_record(&state, owner, "changed").await;
    publish_record(&state, owner, &first).await;
    save(&state, &token, &first, "explicit").await;
    let entry = listed(&state, &token, "changed").await;
    assert_eq!(entry["status"]["state"], "published");
    assert_eq!(entry["status"]["draftDiffers"], true);
    assert_eq!(entry["status"]["liveChanged"], false);
}

#[tokio::test]
async fn a_record_lists_its_live_visibility_not_its_draft_visibility() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let first = create_record(&state, owner, "metadata").await;
    publish_record(&state, owner, &first).await;
    save(&state, &token, &first, "explicit").await;
    sqlx::query("UPDATE post_document_draft_slots SET saved_at=2000000000 WHERE post_id=$1 AND revision=(SELECT draft_revision FROM post_document_heads WHERE post_id=$2)")
        .bind(&first.post_id)
        .bind(&first.post_id).execute(&state.pool).await.unwrap();
    let newest: i64 =
        sqlx::query_scalar("SELECT MAX(saved_at) FROM post_document_draft_slots WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    let entry = listed(&state, &token, "metadata").await;
    assert_eq!(entry["title"], "Live title");
    assert_eq!(entry["visibility"], "public");
    assert_eq!(entry["modified"], newest * 1000);
}

#[tokio::test]
async fn a_record_whose_file_was_deleted_is_listed_as_draft() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let first = create_record(&state, owner, "removed").await;
    publish_record(&state, owner, &first).await;
    std::fs::remove_file(tmp.path().join("content/news/general/removed.typ")).unwrap();
    let outcome = documents::record_file_removal(&state.pool, &first.location)
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        documents::FileEditOutcome::Removed { .. }
    ));
    let entry = listed(&state, &token, "removed").await;
    assert_eq!(entry["status"]["state"], "draft");
    assert!(!entry["status"]["live"].is_null());
}

#[tokio::test]
async fn an_unpublished_record_lists_its_draft_title_and_visibility() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let first = create_record(&state, owner, "unpublished-title").await;
    publish_record(&state, owner, &first).await;
    save(&state, &token, &first, "explicit").await;
    std::fs::remove_file(
        tmp.path()
            .join("content/news/general/unpublished-title.typ"),
    )
    .unwrap();
    let outcome = documents::record_file_removal(&state.pool, &first.location)
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        documents::FileEditOutcome::Removed { .. }
    ));
    let entry = listed(&state, &token, "unpublished-title").await;
    assert_eq!(entry["status"]["state"], "draft");
    assert_eq!(entry["title"], "Draft title");
    assert_eq!(entry["visibility"], "private");
}

#[tokio::test]
async fn a_file_post_gets_its_status_from_frontmatter() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    for (slug, draft, publish_at, expected) in [
        ("draft", true, None, "draft"),
        ("future", false, Some("2099-01-01T00:00:00Z"), "scheduled"),
        ("live", false, None, "published"),
    ] {
        let (mut fm, _) =
            parse_frontmatter("---\ntitle='File post'\ndate='2026-11-13'\n---\nBody").unwrap();
        fm.title = slug.into();
        fm.draft = draft;
        fm.publish_at = publish_at.map(String::from);
        std::fs::write(
            tmp.path().join(format!("content/news/general/{slug}.typ")),
            fm.serialize_with_body("Body").unwrap(),
        )
        .unwrap();
        sakka_db::posts::upsert(
            &state.pool,
            &sakka_db::posts::PostRow {
                space: "news".into(),
                category: "general".into(),
                slug: slug.into(),
                title: slug.into(),
                date: fm.date,
                summary: None,
                draft,
                sticky: false,
                visibility: PostVisibility::Public,
                publish_at: publish_at.map(String::from),
                content_type: "post".into(),
                parent_category: None,
                parent_slug: None,
                tags: "[]".into(),
                file_mtime: 0,
                author_id: Some(owner),
                license: None,
                cover: None,
            },
        )
        .await
        .unwrap();
        let entry = listed(&state, &token, slug).await;
        assert_eq!(entry["status"]["state"], expected);
        assert_eq!(entry["status"]["scheduledFor"], json!(publish_at));
        assert_eq!(entry["status"]["draftDiffers"], false);
        assert!(entry["status"]["live"].is_null());
    }
}

#[tokio::test]
async fn listed_record_status_equals_the_document_status() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let mut records = Vec::new();
    for slug in ["never", "published", "changed", "scheduled", "outside"] {
        let first = create_record(&state, owner, slug).await;
        if slug != "never" {
            publish_record(&state, owner, &first).await;
        }
        if slug == "changed" {
            save(&state, &token, &first, "explicit").await;
        }
        if slug == "scheduled" {
            request(&state, put_request(&format!("/api/post-documents/{}/schedule", first.post_id), Some(&token), json!({
                "expectedRevision": first.draft_revision, "expectedScheduleVersion": null,
                "dueAt": "2099-01-01T00:00:00Z", "requestId": uuid::Uuid::new_v4().to_string(),
            })), StatusCode::OK).await;
        }
        if slug == "outside" {
            let raw = "---\ntitle='Outside title'\ndate='2026-11-13'\npublish_at='2099-01-01T00:00:00Z'\n---\nOutside body";
            std::fs::write(tmp.path().join("content/news/general/outside.typ"), raw).unwrap();
            let outcome = documents::record_file_edit(&state.pool, &first.location, raw, None)
                .await
                .unwrap();
            assert!(matches!(
                outcome,
                documents::FileEditOutcome::Recorded { .. }
            ));
        }
        records.push(first);
    }
    for first in records {
        let document = request(
            &state,
            get_request(
                &format!("/api/post-documents/{}", first.post_id),
                Some(&token),
            ),
            StatusCode::OK,
        )
        .await;
        let entry = listed(&state, &token, &first.location.slug).await;
        assert_eq!(
            entry["status"], document["status"],
            "{}",
            first.location.slug
        );
    }
}

#[tokio::test]
async fn explicit_saves_record_a_contributor_and_automatic_saves_do_not() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let first = create_record(&state, owner, "saves").await;
    let automatic = save(&state, &token, &first, "automatic").await;
    assert_eq!(contributor_count(&state, "saves", owner).await, 0);
    let current: PostDocumentState = serde_json::from_value(automatic).unwrap();
    save(&state, &token, &current, "explicit").await;
    assert_eq!(contributor_count(&state, "saves", owner).await, 1);
}

#[tokio::test]
async fn publishing_records_the_publisher_as_contributor() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, _) = fixture(&tmp).await;
    let first = create_record(&state, owner, "publisher").await;
    let (admin, token) =
        create_test_user(&state.pool, "publisher", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, admin, "news", "author").await;
    request(&state, post_request(&format!("/api/post-documents/{}/publish", first.post_id), Some(&token), json!({
        "expectedRevision": first.draft_revision, "requestId": uuid::Uuid::new_v4().to_string(),
    })), StatusCode::ACCEPTED).await;
    assert_eq!(contributor_count(&state, "publisher", admin).await, 1);
}

#[tokio::test]
async fn first_saves_record_contributors_only_when_explicit() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    for file in [false, true] {
        for kind in [None, Some("explicit"), Some("automatic")] {
            let slug = format!(
                "first-{}-{}",
                if file { "file" } else { "new" },
                kind.unwrap_or("default")
            );
            let mut body = json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "editSession": "first-save-session",
            });
            let uri = if file {
                crate::api::rbac_http_test::seed_post_with_file(
                    &state.pool,
                    tmp.path(),
                    "news",
                    "general",
                    &slug,
                    owner,
                    false,
                    "public",
                )
                .await;
                let uri = format!("/api/spaces/news/post-documents/resolve/general/{slug}");
                let opened = request(&state, get_request(&uri, Some(&token)), StatusCode::OK).await;
                body["expectedSourceHash"] = opened["sourceHash"].clone();
                body["document"] = opened["document"].clone();
                uri
            } else {
                let raw = format!("---\ntitle='{slug}'\ndate='2026-11-13'\n---\nBody");
                body["document"] = json!(SourceEnvelope::parse(raw).unwrap().draft());
                body["category"] = json!("general");
                "/api/spaces/news/post-documents".into()
            };
            if let Some(kind) = kind {
                body["kind"] = json!(kind);
            }
            let saved = request(
                &state,
                post_request(&uri, Some(&token), body),
                StatusCode::OK,
            )
            .await;
            let saved_slug = saved["location"]["slug"].as_str().unwrap();
            assert_eq!(
                contributor_count(&state, saved_slug, owner).await,
                i64::from(kind != Some("automatic")),
                "{slug}"
            );
        }
    }
}
