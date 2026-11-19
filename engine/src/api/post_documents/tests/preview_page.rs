//! Themed draft previews use temporary projects and leave published output intact.
use super::*;
use crate::api::post_documents::contracts::{DraftPreviewRequest, PreviewRequest};
use sakka_content::content::source_envelope::DocumentDraft;
use sakka_db::post_documents::{CreateDocumentRequest, PostDocumentState, SaveMode};
use std::sync::Arc;

struct Fixture {
    tmp: TempDir,
    state: Arc<crate::serve::AppState>,
    router: axum::Router,
    token: String,
    uid: i64,
}

impl Fixture {
    async fn new(visibility: &str) -> Self {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        seed_space(&state.pool, tmp.path(), "news", visibility).await;
        crate::commands::restore_default_theme(tmp.path()).unwrap();
        for category in ["general", "notes"] {
            sakka_db::categories::insert(
                &state.pool,
                &sakka_db::categories::CategoryRow {
                    space: "news".into(),
                    slug: category.into(),
                    name: category.into(),
                    description: None,
                    icon: None,
                    color: None,
                    sort_order: 0,
                },
            )
            .await
            .unwrap();
        }
        let (uid, token) =
            create_test_user(&state.pool, "preview-owner", sakka_db::users::Role::User).await;
        grant_space_role(&state.pool, uid, "news", "author").await;
        let router = crate::api::router(state.clone());
        Self {
            tmp,
            state,
            router,
            token,
            uid,
        }
    }

    async fn save(&self, slug: &str, document: DocumentDraft) -> PostDocumentState {
        let actor = sakka_db::test_support::writer(&self.state.pool, self.uid).await;
        sakka_db::post_documents::create_document(
            &self.state.pool,
            actor.grant(),
            CreateDocumentRequest {
                mode: SaveMode::default(),
                space: "news".into(),
                category: "general".into(),
                slug: Some(slug.into()),
                title_slug: None,
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                document,
            },
        )
        .await
        .unwrap()
    }

    async fn publish(&self, post: &PostDocumentState) {
        let actor = sakka_db::test_support::writer(&self.state.pool, self.uid).await;
        sakka_db::publications::posts::enqueue_post(
            &self.state.pool,
            actor.grant(),
            &post.post_id,
            &post.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
        self.state.build_queue.build().await.unwrap();
        let current = sakka_db::post_documents::get_document(
            &self.state.pool,
            &sakka_db::post_documents::DocumentReader::new(self.uid),
            &post.post_id,
        )
        .await
        .unwrap();
        assert_eq!(
            current.published_revision.as_ref(),
            Some(&post.draft_revision)
        );
    }

    async fn preview(&self, target: &str, body: serde_json::Value) -> serde_json::Value {
        let response = self
            .router
            .clone()
            .oneshot(post_request(target, Some(&self.token), body))
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
            .await
            .unwrap();
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn page(&self, preview: &serde_json::Value) -> String {
        let url = preview["pageUrl"].as_str().unwrap();
        assert!(url.starts_with("/api/preview/html/"), "{url}");
        let response = self
            .router
            .clone()
            .oneshot(get_request(url.strip_prefix("/api").unwrap(), None))
            .await
            .unwrap();
        response_text(response).await
    }

    async fn public_page(&self) -> String {
        let response = crate::publication::serve(
            self.state.output_dir.clone(),
            get_request("/blogs/news/general/entry/", None),
        )
        .await;
        response_text(response).await
    }
}

fn document(title: &str, text: &str) -> DocumentDraft {
    let mut draft = draft_titled(title);
    draft.body = text.into();
    draft
}

fn saved_body(document: DocumentDraft, page: bool) -> serde_json::Value {
    let body = serde_json::json!({"document": document, "localRevision": 1, "dependencyKey": "", "page": page});
    let request = serde_json::from_value::<PreviewRequest>(body.clone());
    assert!(
        request.is_ok(),
        "saved preview request rejected: {:?}",
        request.err()
    );
    body
}

fn new_body(document: DocumentDraft, category: &str) -> serde_json::Value {
    let body = serde_json::json!({"draftSessionId": "12345678-1234-4234-8234-123456789abc", "category": category, "document": document, "localRevision": 1, "dependencyKey": "", "page": true});
    let request = serde_json::from_value::<DraftPreviewRequest>(body.clone());
    assert!(
        request.is_ok(),
        "new preview request rejected: {:?}",
        request.err()
    );
    body
}

async fn response_text(response: axum::response::Response) -> String {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn page_preview_shows_the_draft_inside_the_space_theme() {
    let body = saved_body(document("Lantern", "Lantern text"), true);
    let fixture = Fixture::new("public").await;
    let post = fixture
        .save("entry", document("Lantern", "Live text"))
        .await;
    fixture.publish(&post).await;
    let public = fixture.public_page().await;
    let stylesheet = regex::Regex::new(r#"<link\s+rel="stylesheet"\s+href="([^"]+)""#).unwrap();
    let href = stylesheet
        .captures(&public)
        .unwrap()
        .get(1)
        .unwrap()
        .as_str();
    let preview = fixture
        .preview(&format!("/post-documents/{}/preview", post.post_id), body)
        .await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Lantern text"), "{page}");
    assert!(page.contains(href), "missing stylesheet {href}");
}

#[tokio::test]
async fn page_preview_of_an_unsaved_draft_uses_the_chosen_category() {
    let body = new_body(document("Unsaved lantern", "Unsaved lantern text"), "notes");
    let fixture = Fixture::new("public").await;
    let preview = fixture
        .preview("/spaces/news/post-documents/preview", body)
        .await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Unsaved lantern text"), "{page}");
    assert!(
        page.contains("/blogs/news/notes/preview-12345678/"),
        "{page}"
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&fixture.state.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert!(
        !fixture
            .tmp
            .path()
            .join("content/news/notes/preview-12345678.typ")
            .exists()
    );
}

#[tokio::test]
async fn preview_without_page_returns_no_page_url() {
    let body = saved_body(document("Body only", "Body only text"), false);
    let fixture = Fixture::new("public").await;
    let post = fixture
        .save("entry", document("Body only", "Saved text"))
        .await;
    let _permit = fixture
        .state
        .preview_semaphore
        .clone()
        .acquire_many_owned(fixture.state.preview_semaphore.available_permits() as u32)
        .await
        .unwrap();
    let mut omitted = body.clone();
    omitted.as_object_mut().unwrap().remove("page");
    for request in [body, omitted] {
        let preview = fixture
            .preview(
                &format!("/post-documents/{}/preview", post.post_id),
                request,
            )
            .await;
        assert_eq!(preview.get("pageUrl"), Some(&serde_json::Value::Null));
        assert!(preview["html"].as_str().unwrap().contains("Body only text"));
    }
    assert!(fixture.state.preview_store.lock().await.is_empty());
}

#[tokio::test]
async fn page_preview_leaves_the_published_site_unchanged() {
    let body = saved_body(document("Lantern", "Draft lantern text"), true);
    let fixture = Fixture::new("public").await;
    let post = fixture
        .save("entry", document("Lantern", "Live lantern text"))
        .await;
    fixture.publish(&post).await;
    let before = fixture.public_page().await;
    let source = fixture.tmp.path().join("content/news/general/entry.typ");
    let source_before = std::fs::read(&source).unwrap();
    let preview = fixture
        .preview(&format!("/post-documents/{}/preview", post.post_id), body)
        .await;
    assert!(fixture.page(&preview).await.contains("Draft lantern text"));
    let after = fixture.public_page().await;
    assert!(after.contains("Live lantern text"));
    assert!(!after.contains("Draft lantern text"));
    assert_eq!(after, before);
    assert_eq!(std::fs::read(source).unwrap(), source_before);
}

#[tokio::test]
async fn page_preview_leaves_out_other_unpublished_posts() {
    let body = saved_body(document("Lantern", "Visible lantern text"), true);
    let fixture = Fixture::new("public").await;
    let post = fixture
        .save("entry", document("Lantern", "Saved text"))
        .await;
    let (other, _) = create_test_user(
        &fixture.state.pool,
        "other-preview-author",
        sakka_db::users::Role::User,
    )
    .await;
    grant_space_role(&fixture.state.pool, other, "news", "author").await;
    let actor = sakka_db::test_support::writer(&fixture.state.pool, other).await;
    let hidden = sakka_db::post_documents::create_document(
        &fixture.state.pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: SaveMode::default(),
            space: "news".into(),
            category: "general".into(),
            slug: Some("other".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document: document("Other unpublished title", "Hidden text"),
        },
    )
    .await
    .unwrap();
    assert!(hidden.published_revision.is_none());
    let preview = fixture
        .preview(&format!("/post-documents/{}/preview", post.post_id), body)
        .await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Visible lantern text"));
    assert!(!page.contains("Other unpublished title"));
}

#[tokio::test]
async fn two_page_previews_of_one_post_show_their_own_text() {
    let first = saved_body(document("Lantern", "First lantern"), true);
    let second = saved_body(document("Lantern", "Second lantern"), true);
    let fixture = Fixture::new("public").await;
    let post = fixture
        .save("entry", document("Lantern", "Saved text"))
        .await;
    let target = format!("/post-documents/{}/preview", post.post_id);
    let preview = fixture.preview(&target, first).await;
    assert!(fixture.page(&preview).await.contains("First lantern"));
    let preview = fixture.preview(&target, second).await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Second lantern"));
    assert!(!page.contains("First lantern"));
}

#[tokio::test]
async fn page_preview_of_a_private_post_in_a_private_space_renders() {
    let mut draft = document("Private lantern", "Private lantern text");
    draft.metadata.visibility = "private".into();
    let body = saved_body(draft.clone(), true);
    let fixture = Fixture::new("private").await;
    let post = fixture.save("entry", draft).await;
    let mut other = document("Other private title", "Other private text");
    other.metadata.visibility = "private".into();
    fixture.save("other", other).await;
    let preview = fixture
        .preview(&format!("/post-documents/{}/preview", post.post_id), body)
        .await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Private lantern text"));
    assert!(!page.contains("Other private title"));
}

#[tokio::test]
async fn page_preview_of_an_unsaved_draft_in_an_unknown_category_is_refused() {
    let body = new_body(document("Unknown", "Unknown category text"), "missing");
    let fixture = Fixture::new("public").await;
    let response = fixture
        .router
        .clone()
        .oneshot(post_request(
            "/spaces/news/post-documents/preview",
            Some(&fixture.token),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error = json_body(response).await;
    assert_eq!(error["code"], "invalid");
    assert_eq!(error["error"], "Choose a category of this space");
    assert!(fixture.state.preview_store.lock().await.is_empty());
}
