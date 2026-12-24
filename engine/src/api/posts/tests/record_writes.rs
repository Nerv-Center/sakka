//! Legacy edits exercise live versions, retained drafts and address conflicts.
//! Fixtures promote database export receipts without running the compiler.
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    response::Response,
};
use sakka_content::content::{
    published_inputs::PublishedPostInput, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{self, CreateDocumentRequest, PostDocumentState};
use std::{collections::BTreeSet, sync::Arc};
use tempfile::TempDir;
use tower::ServiceExt;

mod pending;
mod visibility;

async fn create_record(
    state: &AppState,
    owner: i64,
    category: &str,
    slug: &str,
) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    post_documents::create_document(
        &state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: post_documents::SaveMode::default(),
            space: "news".into(),
            category: category.into(),
            slug: Some(slug.into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: SourceEnvelope::parse(
                "---\ntitle='Entry'\ndate='2026-11-13'\nextra_key = \"kept\"\n---\nBody".into(),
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
    std::fs::create_dir_all(
        state
            .project_dir
            .join("content")
            .join(&first.location.space)
            .join(&first.location.category),
    )
    .unwrap();
    std::fs::write(
        state
            .project_dir
            .join("content")
            .join(&first.location.space)
            .join(&first.location.category)
            .join(format!("{}.typ", first.location.slug)),
        input.envelope.raw(),
    )
    .unwrap();
}

async fn fixture(
    tmp: &TempDir,
    visibility: &str,
    published: bool,
) -> (Arc<AppState>, i64, String, PostDocumentState) {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", visibility).await;
    let (owner, token) = create_test_user(&state.pool, "owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, owner, "news", "author").await;
    let first = create_record(&state, owner, "general", "entry").await;
    if published {
        publish_record(&state, owner, &first).await;
    }
    (state, owner, token, first)
}

fn request(
    method: &str,
    token: &str,
    category: &str,
    slug: Option<&str>,
    body: serde_json::Value,
) -> Request<Body> {
    let uri = match slug {
        Some(slug) => format!("/spaces/news/{category}/posts/{slug}"),
        None => format!("/spaces/news/{category}/posts"),
    };
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn json(response: Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

async fn quick_edit(state: &Arc<AppState>, token: &str, payload: serde_json::Value) -> Response {
    crate::api::router(state.clone())
        .oneshot(request("PUT", token, "general", Some("entry"), payload))
        .await
        .unwrap()
}

async fn document(state: &AppState, owner: i64, post: &str) -> PostDocumentState {
    post_documents::get_document(
        &state.pool,
        &post_documents::DocumentReader::new(owner),
        post,
    )
    .await
    .unwrap()
}

async fn save(
    state: &AppState,
    owner: i64,
    first: &PostDocumentState,
    next: sakka_content::content::source_envelope::DocumentDraft,
) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    post_documents::save_document_once(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
        next,
        post_documents::SaveMode {
            kind: post_documents::SaveKind::Explicit,
            edit_session: None,
        },
        None,
    )
    .await
    .unwrap()
}

async fn live(state: &AppState, post: &str) -> (String, String, Option<i64>) {
    sqlx::query_as(
        "SELECT v.raw_post,v.origin,v.published_by FROM post_document_versions v JOIN post_document_heads h ON h.post_id=v.post_id AND h.live_version=v.version WHERE h.post_id=$1",
    )
    .bind(post).fetch_one(&state.pool).await.unwrap()
}

#[tokio::test]
async fn quick_edit_of_a_published_record_changes_the_live_copy() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let response = quick_edit(&state, &token, serde_json::json!({"title":"Edited"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let raw = std::fs::read_to_string(tmp.path().join("content/news/general/entry.typ")).unwrap();
    assert_eq!(
        SourceEnvelope::parse(raw.clone()).unwrap().metadata().title,
        "Edited"
    );
    let newest = live(&state, &first.post_id).await;
    assert_eq!(newest, (raw, "file".into(), Some(owner)));
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
    assert_ne!(head.draft_revision, first.draft_revision);
    let max: i64 =
        sqlx::query_scalar("SELECT MAX(version) FROM post_document_versions WHERE post_id=$1")
            .bind(&first.post_id)
            .fetch_one(&state.pool)
            .await
            .unwrap();
    assert_eq!(head.live_version, Some(max));
}

#[tokio::test]
async fn quick_edit_of_a_published_record_with_unpublished_changes_keeps_the_draft() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let mut next = first.document.clone();
    next.metadata.title = "Draft title".into();
    let saved = save(&state, owner, &first, next).await;
    let response = quick_edit(&state, &token, serde_json::json!({"title":"Edited"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        SourceEnvelope::parse(live(&state, &first.post_id).await.0)
            .unwrap()
            .metadata()
            .title,
        "Edited"
    );
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Draft title");
    assert_eq!(head.draft_revision, saved.draft_revision);
}

#[tokio::test]
async fn quick_edit_to_draft_of_a_published_record_unpublishes_the_live_copy() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, token, first) = fixture(&tmp, "public", true).await;
    let response = quick_edit(&state, &token, serde_json::json!({"draft":true})).await;
    let status = response.status();
    assert_eq!(status, StatusCode::OK, "{}", json(response).await);
    assert!(
        SourceEnvelope::parse(live(&state, &first.post_id).await.0)
            .unwrap()
            .metadata()
            .draft
    );
}

#[tokio::test]
async fn quick_edit_keeps_a_records_table_bindings() {
    use sakka_content::content::table_sources::{
        BindingResolution, CsvDelimiter, TableBindingV1, TableMappingV1, canonicalize_rows,
    };
    use sakka_db::table_sources::candidates::{self, SnapshotRequest, SourceTarget};

    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    grant_space_role(&state.pool, owner, "news", "space-admin").await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let connection = uuid::Uuid::new_v4().to_string();
    sakka_db::table_sources::create(
        &state.pool,
        actor.grant(),
        "news",
        &connection,
        "Source",
        "https://example.com/data.csv",
        &TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: false,
        },
    )
    .await
    .unwrap();
    let now = sakka_content::dates::now_seconds();
    let prepared = candidates::prepare_snapshot(
        &state.pool,
        actor.grant(),
        "news",
        &connection,
        SnapshotRequest {
            target: SourceTarget::Post {
                post_id: first.post_id.clone(),
            },
            binding_id: uuid::Uuid::new_v4().to_string(),
            expected_connection_revision: "1".into(),
            starting_snapshot: None,
        },
        now,
    )
    .await
    .unwrap();
    let candidate = candidates::issue_snapshot(
        &state.pool,
        actor.grant(),
        "news",
        prepared,
        &canonicalize_rows(&[vec!["value".into()]]).unwrap(),
        now,
    )
    .await
    .unwrap();
    let mut next = first.document.clone();
    next.table_sources.push(TableBindingV1 {
        version: 1,
        id: candidate.binding_id,
        connection_id: candidate.connection_id,
        connection_revision: candidate.connection_revision,
        resolution: BindingResolution::Linked,
        snapshot: candidate.snapshot,
    });
    let saved = save(&state, owner, &first, next).await;
    publish_record(&state, owner, &saved).await;
    let before = SourceEnvelope::parse(live(&state, &first.post_id).await.0).unwrap();
    assert_eq!(
        before.table_sources()[0].resolution,
        BindingResolution::Linked
    );
    assert!(before.raw().contains("extra_key = \"kept\""));
    let response = quick_edit(&state, &token, serde_json::json!({"title":"Edited"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = SourceEnvelope::parse(live(&state, &first.post_id).await.0).unwrap();
    assert_eq!(after.metadata().title, "Edited");
    assert_eq!(after.table_sources(), before.table_sources());
    assert!(after.raw().contains("extra_key = \"kept\""));
}

#[tokio::test]
async fn quick_edit_of_a_draft_only_record_saves_a_draft() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    let response = quick_edit(
        &state,
        &token,
        serde_json::json!({"title":"Edited","tags":["a"]}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
    assert_eq!(head.document.metadata.tags, ["a"]);
    assert_ne!(head.draft_revision, first.draft_revision);
    assert_eq!(head.live_version, None);
    assert!(!tmp.path().join("content/news/general/entry.typ").exists());
}

#[tokio::test]
async fn quick_edit_publish_of_a_draft_only_record_queues_a_publication() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    let mut next = first.document.clone();
    next.metadata.draft = true;
    let first = save(&state, owner, &first, next).await;
    assert!(first.document.metadata.draft);
    let response = quick_edit(
        &state,
        &token,
        serde_json::json!({"draft":false,"note":"From the list"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let head = document(&state, owner, &first.post_id).await;
    assert_ne!(head.draft_revision, first.draft_revision);
    assert!(!head.document.metadata.draft);
    // The edit wakes the build worker, which can claim the operation before
    // this read, so its status is not checked here.
    let operations: Vec<(i64, Option<String>)> = sqlx::query_as(
        "SELECT o.revision,c.note FROM publication_operations o JOIN post_publication_claims c ON c.operation_id=o.id WHERE c.post_id=$1",
    ).bind(&first.post_id).fetch_all(&state.pool).await.unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].0.to_string(), head.draft_revision);
    assert_eq!(operations[0].1.as_deref(), Some("From the list"));
}

#[tokio::test]
async fn quick_edit_cannot_change_a_records_slug() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let before = document(&state, owner, &first.post_id).await;
    let before_live = live(&state, &first.post_id).await;
    let path = tmp.path().join("content/news/general/entry.typ");
    let raw = std::fs::read(&path).unwrap();
    let response = quick_edit(&state, &token, serde_json::json!({"slug":"other"})).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json(response).await["error"],
        "Managed post requires the document editor"
    );
    assert_eq!(document(&state, owner, &first.post_id).await, before);
    assert_eq!(live(&state, &first.post_id).await, before_live);
    assert_eq!(std::fs::read(path).unwrap(), raw);
    assert!(!tmp.path().join("content/news/general/other.typ").exists());
}

#[tokio::test]
async fn quick_edit_without_write_access_is_refused() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, _, first) = fixture(&tmp, "public", true).await;
    let draft = create_record(&state, owner, "general", "draft").await;
    let (reader, token) =
        create_test_user(&state.pool, "reader", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, reader, "news", "reader").await;
    let before = document(&state, owner, &first.post_id).await;
    let before_live = live(&state, &first.post_id).await;
    // The published record is readable, so the write is refused; another
    // author's draft answers like a missing post.
    for (slug, status) in [
        ("entry", StatusCode::FORBIDDEN),
        ("draft", StatusCode::NOT_FOUND),
    ] {
        let response = crate::api::router(state.clone())
            .oneshot(request(
                "PUT",
                &token,
                "general",
                Some(slug),
                serde_json::json!({"title":"Unauthorized"}),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{slug}");
    }
    assert_eq!(document(&state, owner, &first.post_id).await, before);
    assert_eq!(document(&state, owner, &draft.post_id).await, draft);
    assert_eq!(live(&state, &first.post_id).await, before_live);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("content/news/general/entry.typ")).unwrap(),
        before_live.0
    );
    assert!(!tmp.path().join("content/news/general/draft.typ").exists());
}

#[tokio::test]
async fn creating_a_post_at_a_record_address_is_refused() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, _) = fixture(&tmp, "public", false).await;
    let first = create_record(&state, owner, "articles", "entry").await;
    let response = crate::api::router(state.clone())
        .oneshot(request(
            "POST",
            &token,
            "articles",
            None,
            serde_json::json!({"title":"Other","slug":"entry","body":"Other text"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["error"], "Post 'entry' already exists");
    assert_eq!(document(&state, owner, &first.post_id).await, first);
    assert!(!tmp.path().join("content/news/articles/entry.typ").exists());
}

async fn audit_actions(state: &AppState) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM audit_log ORDER BY id")
        .fetch_all(&state.pool)
        .await
        .unwrap()
}

async fn publications(state: &AppState) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations")
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn draft_save_of_a_record_without_its_row_keeps_the_old_draft() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    sakka_db::test_support::reject_write(&state.pool, "audit_log", "INSERT").await;
    let response = quick_edit(&state, &token, serde_json::json!({"title":"Edited"})).await;
    // A storage failure answers 503 on this route.
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    sakka_db::test_support::allow_write(&state.pool, "audit_log", "INSERT").await;
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(
        (
            head.draft_revision,
            head.document.metadata.title,
            audit_actions(&state).await
        ),
        (
            first.draft_revision,
            "Entry".to_owned(),
            Vec::<String>::new()
        ),
        "(draft revision, draft title, audit rows)"
    );
}

#[tokio::test]
async fn publishing_a_record_without_its_rows_queues_nothing() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    sakka_db::test_support::reject_write(&state.pool, "audit_log", "INSERT").await;
    let response = quick_edit(
        &state,
        &token,
        serde_json::json!({"title":"Edited","draft":false}),
    )
    .await;
    // A storage failure answers 503 on this route.
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    sakka_db::test_support::allow_write(&state.pool, "audit_log", "INSERT").await;
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(
        (
            head.draft_revision,
            publications(&state).await,
            audit_actions(&state).await
        ),
        (first.draft_revision, 0, Vec::<String>::new()),
        "(draft revision, queued publications, audit rows)"
    );
}

#[tokio::test]
async fn draft_save_of_a_record_commits_its_row() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, token, _first) = fixture(&tmp, "public", false).await;
    let response = quick_edit(&state, &token, serde_json::json!({"title":"Edited"})).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        audit_actions(&state).await,
        [sakka_db::audit::actions::POST_UPDATE]
    );
}

#[tokio::test]
async fn publishing_a_record_commits_a_row_with_each_write() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, token, _first) = fixture(&tmp, "public", false).await;
    let response = quick_edit(
        &state,
        &token,
        serde_json::json!({"title":"Edited","draft":false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        audit_actions(&state).await,
        [
            sakka_db::audit::actions::POST_UPDATE,
            sakka_db::audit::actions::POST_PUBLISH
        ]
    );
}

#[tokio::test]
async fn publishing_a_record_whose_publish_row_fails_queues_nothing() {
    let tmp = TempDir::new().unwrap();
    let (state, _owner, token, _first) = fixture(&tmp, "public", false).await;
    let action = sakka_db::audit::actions::POST_PUBLISH;
    sakka_db::test_support::reject_write_when(
        &state.pool,
        "audit_log",
        "INSERT",
        &format!("NEW.action = '{action}'"),
    )
    .await;
    let response = quick_edit(
        &state,
        &token,
        serde_json::json!({"title":"Edited","draft":false}),
    )
    .await;
    // A storage failure answers 503 on this route.
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    sakka_db::test_support::allow_write(&state.pool, "audit_log", "INSERT").await;
    // The draft save commits first, with its own row; the publication and its
    // row commit together or not at all.
    assert_eq!(
        (publications(&state).await, audit_actions(&state).await),
        (0, vec![sakka_db::audit::actions::POST_UPDATE.to_owned()]),
        "(queued publications, audit rows)"
    );
}

/// What reading the post tells its author, or `None` when it is not found.
async fn read_state(state: &Arc<AppState>, token: &str) -> Option<serde_json::Value> {
    let request = request(
        "GET",
        token,
        "general",
        Some("entry"),
        serde_json::json!({}),
    );
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    if response.status() == StatusCode::NOT_FOUND {
        return None;
    }
    assert_eq!(response.status(), StatusCode::OK);
    let post = json(response).await;
    Some(state_in(&post))
}

/// The state that an answer with the post names.
fn state_in(post: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "draft": post["draft"], "publish_at": post["publish_at"],
        "visibility": post["visibility"], "schedule_blocked": post["schedule_blocked"] == true,
    })
}

/// The state of a record that was never public. Reading the post finds nothing.
fn never_public() -> serde_json::Value {
    serde_json::json!({"draft": true, "publish_at": null, "visibility": "public"})
}

/// The older editor sends the draft state, the time and the visibility with
/// every save of the text, and names them as the state it knows.
fn text_from_the_older_editor(title: &str, known: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "title": title, "draft": known["draft"], "visibility": known["visibility"],
        "publish_at": known["publish_at"].as_str().unwrap_or_default(),
        "expected_state": known,
    })
}

#[tokio::test]
async fn text_from_the_older_editor_publishes_no_draft_of_a_record() {
    for published in [false, true] {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token, first) = fixture(&tmp, "public", published).await;
        let before = (publications(&state).await, audit_actions(&state).await);
        if published {
            let mut next = first.document.clone();
            next.metadata.title = "Draft title".into();
            save(&state, owner, &first, next).await;
        }
        let known = read_state(&state, &token).await;
        assert_eq!(known.is_some(), published);
        let known = known.unwrap_or_else(never_public);
        let text = text_from_the_older_editor("Edited", &known);
        let response = quick_edit(&state, &token, text).await;
        assert_eq!(response.status(), StatusCode::OK, "published: {published}");
        assert_eq!(publications(&state).await, before.0);
        let mut expected = before.1;
        expected.push(sakka_db::audit::actions::POST_UPDATE.to_owned());
        assert_eq!(audit_actions(&state).await, expected);
        let head = document(&state, owner, &first.post_id).await;
        assert_eq!(head.live_version.is_some(), published);
        assert!(!head.document.metadata.draft);
        let title = if published { "Draft title" } else { "Edited" };
        assert_eq!(head.document.metadata.title, title);
        if published {
            let (raw, _, _) = live(&state, &first.post_id).await;
            assert!(raw.contains("Edited") && !raw.contains("Draft title"));
        }
    }
}

/// The fixture with a published record that was made a draft in its live copy
/// `live`, and whose working draft has the visibility `working`.
async fn withdrawn(
    tmp: &TempDir,
    live: &str,
    working: &str,
) -> (Arc<AppState>, i64, String, PostDocumentState) {
    let (state, owner, token, mut head) = fixture(tmp, "public", false).await;
    for (visibility, publishes) in [(live, true), (working, false)] {
        let mut next = head.document.clone();
        next.metadata.title = visibility.into();
        next.metadata.visibility = visibility.into();
        head = save(&state, owner, &head, next).await;
        if publishes {
            publish_record(&state, owner, &head).await;
            head = document(&state, owner, &head.post_id).await;
        }
    }
    let response = quick_edit(&state, &token, serde_json::json!({"draft": true})).await;
    assert_eq!(response.status(), StatusCode::OK);
    // The edit requests a build, which would take what a test queues next.
    state.build_queue.idle().await;
    let head = document(&state, owner, &head.post_id).await;
    assert_eq!(head.document.metadata.visibility, working);
    (state, owner, token, head)
}

/// The visibility that the newest publication gives the post.
async fn queued_visibility(state: &AppState) -> String {
    let json: String = sqlx::query_scalar(
        "SELECT snapshot_json FROM publication_operations WHERE status='queued'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap();
    let input: PublishedPostInput = serde_json::from_str(&json).unwrap();
    input.envelope.metadata().visibility.clone()
}

async fn assert_changed(response: Response) {
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(json(response).await["code"], "post_changed");
}

/// The answer to somebody whose working draft is not the newest one.
async fn assert_conflict(response: Response) {
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let answer = json(response).await;
    assert_eq!(answer.get("code"), None);
    assert_eq!(answer["error"], "Post changed. Reload and try again.");
}

/// Reading a withdrawn record tells the visibility of its live copy, and its
/// working draft may have another. Neither makes the other wider.
#[tokio::test]
async fn a_withdrawn_record_is_published_with_the_narrower_visibility() {
    for (live, working) in [("private", "public"), ("public", "private")] {
        for sends_visibility in [true, false] {
            let tmp = TempDir::new().unwrap();
            let (state, _, token, _) = withdrawn(&tmp, live, working).await;
            let known = read_state(&state, &token).await.unwrap();
            assert_eq!(known["visibility"], live);
            let mut publish = text_from_the_older_editor("Edited", &known);
            publish["draft"] = false.into();
            if !sends_visibility {
                publish.as_object_mut().unwrap().remove("visibility");
            }
            let response = quick_edit(&state, &token, publish).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(json(response).await["visibility"], "private");
            assert_eq!(queued_visibility(&state).await, "private");
        }
    }
}

/// The text goes to the working draft, whose settings stay, and the answer
/// names those.
#[tokio::test]
async fn text_saved_on_a_withdrawn_record_keeps_the_settings_of_its_working_draft() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "public", "private").await;
    let before = publications(&state).await;
    let known = read_state(&state, &token).await.unwrap();
    let text = text_from_the_older_editor("Edited", &known);
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
    let answer = state_in(&json(response).await);
    assert_eq!(
        (&answer["draft"], &answer["visibility"]),
        (&true.into(), &"private".into())
    );
    assert_eq!(publications(&state).await, before);
    let metadata = document(&state, owner, &first.post_id)
        .await
        .document
        .metadata;
    assert_eq!(metadata.title, "Edited");
    assert_eq!(metadata.visibility, "private");

    let text = text_from_the_older_editor("Edited again", &answer);
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// The editor shows the visibility that the answer to its save names. A record
/// that it showed as private is not published for everybody after a save.
#[tokio::test]
async fn a_record_shown_as_private_stays_private_when_text_is_saved_and_published() {
    for sends_visibility in [true, false] {
        let tmp = TempDir::new().unwrap();
        let (state, _, token, _) = withdrawn(&tmp, "private", "public").await;
        let known = read_state(&state, &token).await.unwrap();
        assert_eq!(known["visibility"], "private");

        let mut text = text_from_the_older_editor("Edited", &known);
        text["body"] = "Edited text".into();
        if !sends_visibility {
            text.as_object_mut().unwrap().remove("visibility");
        }
        let response = quick_edit(&state, &token, text).await;
        assert_eq!(response.status(), StatusCode::OK);
        let shown = state_in(&json(response).await);

        let mut publish = text_from_the_older_editor("Edited", &shown);
        publish["body"] = "Edited text".into();
        publish["draft"] = false.into();
        let response = quick_edit(&state, &token, publish).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(queued_visibility(&state).await, "private");
        assert_eq!(shown["visibility"], "private");
    }
}

#[tokio::test]
async fn a_withdrawn_record_gets_the_visibility_that_its_sender_changed() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "private", "public").await;
    let known = read_state(&state, &token).await.unwrap();
    for visibility in ["unlisted", "public"] {
        let mut text = text_from_the_older_editor("Edited", &known);
        text["visibility"] = visibility.into();
        let response = quick_edit(&state, &token, text).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json(response).await["visibility"], visibility);
        let head = document(&state, owner, &first.post_id).await;
        assert_eq!(head.document.metadata.visibility, visibility);
    }
}

#[tokio::test]
async fn a_save_that_names_no_state_sets_only_the_visibility_it_sends() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "private", "public").await;
    for (save, expected) in [
        (serde_json::json!({"title": "Edited"}), "public"),
        (
            serde_json::json!({"title": "Edited", "draft": true, "visibility": "private"}),
            "private",
        ),
        (
            serde_json::json!({"title": "Edited", "draft": true, "visibility": "public"}),
            "public",
        ),
    ] {
        let response = quick_edit(&state, &token, save).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(json(response).await["visibility"], expected);
        let head = document(&state, owner, &first.post_id).await;
        assert_eq!(head.document.metadata.visibility, expected);
    }
}

#[tokio::test]
async fn a_withdrawn_record_is_not_changed_by_a_sender_that_takes_it_for_public() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = withdrawn(&tmp, "public", "public").await;
    let before = publications(&state).await;
    let mut known = read_state(&state, &token).await.unwrap();
    known["draft"] = false.into();
    let text = text_from_the_older_editor("Edited", &known);
    assert_changed(quick_edit(&state, &token, text).await).await;
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.draft_revision, first.draft_revision);
    assert_eq!(publications(&state).await, before);
}

/// Until the build is done, reading the post finds nothing or its old copy, and
/// the answer to the publish said that it is no draft.
#[tokio::test]
async fn text_saved_while_the_publication_waits_for_its_build_is_stored() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    let operation = sakka_db::publications::posts::enqueue_post(
        &state.pool,
        actor.grant(),
        &first.post_id,
        &first.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let mut known = never_public();
    known["draft"] = false.into();
    for title in ["Queued", "Building"] {
        let text = text_from_the_older_editor(title, &known);
        let response = quick_edit(&state, &token, text).await;
        assert_eq!(response.status(), StatusCode::OK, "{title}");
        assert_eq!(json(response).await["draft"], false);
        let head = document(&state, owner, &first.post_id).await;
        assert_eq!(head.document.metadata.title, title);
        assert_eq!(publications(&state).await, 1);
        if title == "Queued" {
            sakka_db::publications::start(&state.pool, &operation.id, &operation.id)
                .await
                .unwrap();
        }
    }
}

/// Reading the post finds nothing for them, but they may save it as a draft.
#[tokio::test]
async fn an_administrator_saves_the_text_of_a_withdrawn_record_of_another_author() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, _, first) = withdrawn(&tmp, "public", "private").await;
    let (admin, token) = create_test_user(&state.pool, "admin", sakka_db::users::Role::Admin).await;
    grant_space_role(&state.pool, admin, "news", "editor").await;
    let before = publications(&state).await;
    assert_eq!(read_state(&state, &token).await, None);
    let known = never_public();
    let text = text_from_the_older_editor("Edited", &known);
    let response = quick_edit(&state, &token, text).await;
    assert_eq!(response.status(), StatusCode::OK);
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
    assert_eq!(publications(&state).await, before);
}

/// Somebody else saves the working draft before this save is stored, or publishes
/// a newer one between that and the publication of this save. A client that reads the
/// state again and repeats its save would overwrite their text.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newer_working_draft_is_a_conflict_whether_or_not_a_state_is_named() {
    for names_state in [false, true] {
        for step in ["record-save", "record-publish"] {
            let tmp = TempDir::new().unwrap();
            let (state, owner, token, first) = fixture(&tmp, "public", false).await;
            let (reached, resume) = crate::api::auth::credential_race_tests::install(step, "owner");
            let mut body = text_from_the_older_editor("Edited", &never_public());
            body["draft"] = false.into();
            if !names_state {
                body.as_object_mut().unwrap().remove("expected_state");
            }
            let edit = tokio::spawn({
                let (state, token) = (state.clone(), token.clone());
                async move { quick_edit(&state, &token, body).await }
            });
            tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reached)
                .await
                .unwrap()
                .unwrap();
            let head = document(&state, owner, &first.post_id).await;
            let mut next = head.document.clone();
            next.metadata.title = "Of somebody else".into();
            let newer = save(&state, owner, &head, next).await;
            let publishes = step == "record-publish";
            if publishes {
                let actor = sakka_db::test_support::writer(&state.pool, owner).await;
                sakka_db::publications::posts::enqueue_post(
                    &state.pool,
                    actor.grant(),
                    &newer.post_id,
                    &newer.draft_revision,
                    &uuid::Uuid::new_v4().to_string(),
                )
                .await
                .unwrap();
            }
            resume.send(()).unwrap();

            assert_conflict(edit.await.unwrap()).await;
            let head = document(&state, owner, &first.post_id).await;
            assert_eq!(head.document.metadata.title, "Of somebody else", "{step}");
            assert_eq!(publications(&state).await, i64::from(publishes));
        }
    }
}

#[tokio::test]
async fn a_public_record_in_another_state_than_expected_is_not_changed() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", true).await;
    let before = document(&state, owner, &first.post_id).await;
    let mut known = read_state(&state, &token).await.unwrap();
    known["visibility"] = "unlisted".into();
    let text = text_from_the_older_editor("Edited", &known);
    assert_changed(quick_edit(&state, &token, text).await).await;
    let after = document(&state, owner, &first.post_id).await;
    assert_eq!(after.draft_revision, before.draft_revision);
    assert_eq!(
        after.document.metadata.title,
        before.document.metadata.title
    );
}

/// A record that was never public is a draft, whatever its own text says: a
/// save that takes it for a published post is refused, and turning the draft
/// off publishes it.
#[tokio::test]
async fn turning_the_draft_off_publishes_a_record_that_was_never_public() {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token, first) = fixture(&tmp, "public", false).await;
    assert!(!first.document.metadata.draft);
    let mut known = never_public();
    known["draft"] = false.into();
    let text = text_from_the_older_editor("Edited", &known);
    assert_changed(quick_edit(&state, &token, text).await).await;
    assert_eq!(publications(&state).await, 0);

    let text = text_from_the_older_editor("Edited", &never_public());
    let answer = json(quick_edit(&state, &token, text).await).await;
    let mut publish = text_from_the_older_editor("Edited", &state_in(&answer));
    publish["draft"] = false.into();
    let response = quick_edit(&state, &token, publish).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(publications(&state).await, 1);
    let head = document(&state, owner, &first.post_id).await;
    assert_eq!(head.document.metadata.title, "Edited");
}
