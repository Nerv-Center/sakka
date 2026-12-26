//! Themed draft previews use temporary projects and leave published output intact.
use super::*;
use crate::api::post_documents::contracts::{DraftPreviewRequest, PreviewRequest};
use sakka_content::content::source_envelope::{DocumentDraft, SourceEnvelope};
use sakka_content::navigation::{Destination, NavigationDraft, NavigationItem};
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

    async fn rendered_page(&self, post: &PostDocumentState, mut draft: DocumentDraft) -> String {
        if draft.metadata.visibility == "private" {
            draft.metadata.visibility = "unlisted".into();
        }
        let envelope = SourceEnvelope::from_draft(&draft)
            .unwrap()
            .without_root_keys(&["draft", "publish_at"])
            .unwrap();
        let sources = Arc::new(
            crate::mutation_store::recovery::read(&self.state.project_dir, &self.state.pool)
                .await
                .unwrap(),
        );
        let user = crate::api::auth::AuthUser {
            id: self.uid,
            username: "preview-owner".into(),
            role: "user".into(),
        };
        let url = crate::api::post_documents::preview_page::render_page(
            &self.state,
            &user,
            sources,
            post.location.clone(),
            post.post_id.clone(),
            envelope,
            format!("<p>{}</p>", draft.body),
            self.state.preview_slots.try_acquire(self.uid).unwrap(),
        )
        .await
        .unwrap();
        self.page(&serde_json::json!({"pageUrl": url})).await
    }

    async fn published_private(&self, slug: &str, title: &str) -> PostDocumentState {
        let mut draft = document(title, "Private published text");
        draft.metadata.visibility = "private".into();
        let post = self.save(slug, draft).await;
        self.publish(&post).await;
        let inputs = sakka_db::publications::posts::list_published_inputs(&self.state.pool, None)
            .await
            .unwrap();
        assert!(
            inputs
                .posts
                .iter()
                .any(|input| input.post_id == post.post_id
                    && input.envelope.metadata().visibility.as_str() == "private")
        );
        post
    }

    async fn published_future(&self) {
        let post = self
            .published_private("future", "Future published title")
            .await;
        let mut draft = document("Future published title", "Future published text");
        draft.metadata.publish_at = Some("2999-01-01T00:00:00Z".into());
        let envelope = SourceEnvelope::from_draft(&draft).unwrap();
        std::fs::write(
            self.tmp.path().join("content/news/general/future.typ"),
            envelope.raw(),
        )
        .unwrap();
        let outcome = sakka_db::post_documents::record_file_edit(
            &self.state.pool,
            &post.location,
            envelope.raw(),
            Some(self.uid),
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            sakka_db::post_documents::FileEditOutcome::Recorded { .. }
        ));
        let inputs = sakka_db::publications::posts::list_published_inputs(&self.state.pool, None)
            .await
            .unwrap();
        assert!(
            inputs
                .posts
                .iter()
                .any(|input| input.post_id == post.post_id
                    && input.envelope.metadata().publish_at.as_deref()
                        == Some("2999-01-01T00:00:00Z"))
        );
    }

    async fn publish_navigation(&self) {
        let draft = NavigationDraft {
            menus: [(
                "header".into(),
                vec![NavigationItem {
                    id: "map".into(),
                    label: "Lantern Map".into(),
                    target: Destination::Url {
                        url: "https://example.com/map".into(),
                    },
                    section_id: None,
                    new_tab: false,
                    icon: None,
                }],
            )]
            .into(),
            ..Default::default()
        };
        let saved = sakka_db::test_support::space_write(&self.state.pool, "news")
            .await
            .save_navigation(&draft, 0)
            .await
            .unwrap()
            .unwrap();
        let operation = sakka_db::test_support::space_write(&self.state.pool, "news")
            .await
            .enqueue_navigation_publication(saved.revision, &uuid::Uuid::new_v4().to_string())
            .await
            .unwrap()
            .unwrap();
        sakka_db::publications::start(
            &self.state.pool,
            &operation.id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
        sakka_db::publications::succeed(&self.state.pool, &operation.id)
            .await
            .unwrap();
        assert_eq!(
            sakka_db::space_navigation::list_published(&self.state.pool)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    async fn use_theme(&self, template: &str) {
        let theme = self.tmp.path().join("themes/lantern");
        std::fs::create_dir(&theme).unwrap();
        std::fs::write(
            theme.join("theme.toml"),
            "name = \"Lantern\"\ninherits = \"vanilla-base\"\n",
        )
        .unwrap();
        std::fs::write(theme.join("post.html"), template).unwrap();
        sakka_db::theme_assignments::set(&self.state.pool, "space.news", "lantern")
            .await
            .unwrap();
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
    let _permits = [1, 1, 2, 2].map(|id| fixture.state.preview_slots.try_acquire(id).unwrap());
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
    fixture
        .published_private("private", "Published private title")
        .await;
    fixture.published_future().await;
    fixture.use_theme("{% extends \"base.html\" %}{% block content %}{{ post.body | safe }}<span data-post-count=\"{{ category.post_count }}\"></span>{% for item in recent_posts %}{{ item.title }}{% endfor %}{% endblock %}").await;
    let rendered = fixture
        .rendered_page(&post, document("Lantern", "Visible lantern text"))
        .await;
    assert!(
        rendered.contains("data-post-count=\"1\""),
        "future post reached the graph: {rendered}"
    );
    assert!(!rendered.contains("Published private title"));
    assert!(!rendered.contains("Future published title"));
    let preview = fixture
        .preview(&format!("/post-documents/{}/preview", post.post_id), body)
        .await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Visible lantern text"));
    assert!(!page.contains("Other unpublished title"));
    assert!(!page.contains("Published private title"));
    assert!(!page.contains("Future published title"));
    assert!(page.contains("data-post-count=\"1\""));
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
    fixture
        .published_private("published-private", "Published private title")
        .await;
    let rendered = fixture.rendered_page(&post, document_private()).await;
    assert!(rendered.contains("Private lantern text"));
    assert!(!rendered.contains("Published private title"));
    let preview = fixture
        .preview(&format!("/post-documents/{}/preview", post.post_id), body)
        .await;
    let page = fixture.page(&preview).await;
    assert!(page.contains("Private lantern text"));
    assert!(!page.contains("Other private title"));
    assert!(!page.contains("Published private title"));
}

fn document_private() -> DocumentDraft {
    let mut draft = document("Private lantern", "Private lantern text");
    draft.metadata.visibility = "private".into();
    draft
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

#[tokio::test]
async fn page_preview_shows_the_space_navigation_menu() {
    let fixture = Fixture::new("public").await;
    fixture.publish_navigation().await;
    let draft = document("Lantern", "Lantern text");
    let post = fixture.save("entry", draft.clone()).await;
    let rendered = fixture.rendered_page(&post, draft.clone()).await;
    assert!(
        rendered.contains("Lantern Map"),
        "published menu missing from preview"
    );
    let preview = fixture
        .preview(
            &format!("/post-documents/{}/preview", post.post_id),
            saved_body(draft, true),
        )
        .await;
    assert!(fixture.page(&preview).await.contains("Lantern Map"));
}

#[tokio::test]
async fn a_busy_page_renderer_still_returns_the_body_preview() {
    let fixture = Fixture::new("public").await;
    let draft = document("Lantern", "Busy lantern text");
    let post = fixture.save("entry", draft.clone()).await;
    let at_account_limit = [fixture.uid; 2];
    let at_server_limit = [101, 101, 102, 102];
    for owners in [at_account_limit.as_slice(), at_server_limit.as_slice()] {
        let _permits: Vec<_> = owners
            .iter()
            .map(|&id| fixture.state.preview_slots.try_acquire(id).unwrap())
            .collect();
        let preview = fixture
            .preview(
                &format!("/post-documents/{}/preview", post.post_id),
                saved_body(draft.clone(), true),
            )
            .await;
        assert!(
            preview["html"]
                .as_str()
                .unwrap()
                .contains("Busy lantern text")
        );
        assert_eq!(preview["pageUrl"], serde_json::Value::Null);
        assert_eq!(preview["pageBusy"], true);
        assert!(fixture.state.preview_store.lock().await.is_empty());
    }
}

#[tokio::test]
async fn only_a_full_renderer_reports_the_page_as_busy() {
    let fixture = Fixture::new("public").await;
    let draft = document("Lantern", "Lantern text");
    let post = fixture.save("entry", draft.clone()).await;
    let target = format!("/post-documents/{}/preview", post.post_id);

    let rendered = fixture
        .preview(&target, saved_body(draft.clone(), true))
        .await;
    assert!(rendered["pageUrl"].is_string());
    assert_eq!(rendered["pageBusy"], false);

    fixture.use_theme("{{ no_such_variable }}").await;
    let failed = fixture
        .preview(&target, saved_body(draft.clone(), true))
        .await;
    assert!(failed["pageUrl"].is_null());
    assert_eq!(failed["pageBusy"], false);

    let _permits = [fixture.uid; 2].map(|id| fixture.state.preview_slots.try_acquire(id).unwrap());
    let body_only = fixture.preview(&target, saved_body(draft, false)).await;
    assert_eq!(body_only["pageBusy"], false);
    let invalid = fixture
        .preview(&target, saved_body(document("Lantern", "#let = ("), true))
        .await;
    assert!(invalid["html"].is_null());
    assert_eq!(invalid["pageBusy"], false);
}

#[tokio::test]
async fn page_preview_with_a_compile_diagnostic_returns_no_page_url() {
    let fixture = Fixture::new("public").await;
    let post = fixture
        .save("entry", document("Lantern", "Saved text"))
        .await;
    let preview = fixture
        .preview(
            &format!("/post-documents/{}/preview", post.post_id),
            saved_body(document("Lantern", "#let = ("), true),
        )
        .await;
    assert!(preview["html"].is_null());
    assert_eq!(preview["pageUrl"], serde_json::Value::Null);
    assert!(!preview["diagnostics"].as_array().unwrap().is_empty());
    assert!(fixture.state.preview_store.lock().await.is_empty());
}

#[tokio::test]
async fn page_preview_of_an_unsaved_draft_without_a_category_is_refused() {
    let fixture = Fixture::new("public").await;
    let mut body = new_body(document("Lantern", "Lantern text"), "general");
    body.as_object_mut().unwrap().remove("category");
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
    assert_eq!(error["error"], "Choose a category for the preview");
    assert!(fixture.state.preview_store.lock().await.is_empty());
}

#[tokio::test]
async fn page_preview_uses_the_space_theme_instead_of_the_site_default() {
    let fixture = Fixture::new("public").await;
    fixture.use_theme("{% extends \"base.html\" %}{% block content %}<main data-lantern-page>Lantern theme only{{ post.body | safe }}</main>{% endblock %}").await;
    assert_eq!(
        crate::site_themes::default_theme(&fixture.state.pool, fixture.tmp.path())
            .await
            .unwrap(),
        "vanilla-base"
    );
    let draft = document("Lantern", "Lantern text");
    let post = fixture.save("entry", draft.clone()).await;
    let rendered = fixture.rendered_page(&post, draft.clone()).await;
    assert!(rendered.contains("data-lantern-page"));
    assert!(rendered.contains("Lantern theme only"));
    let preview = fixture
        .preview(
            &format!("/post-documents/{}/preview", post.post_id),
            saved_body(draft, true),
        )
        .await;
    assert!(fixture.page(&preview).await.contains("data-lantern-page"));
}

#[tokio::test]
async fn page_failure_keeps_the_template_error_cause() {
    let fixture = Fixture::new("public").await;
    fixture.use_theme("{{ no_such_variable }}").await;
    let draft = document("Lantern", "Lantern text");
    let post = fixture.save("entry", draft.clone()).await;
    let envelope = SourceEnvelope::from_draft(&draft)
        .unwrap()
        .without_root_keys(&["draft", "publish_at"])
        .unwrap();
    let sources = Arc::new(
        crate::mutation_store::recovery::read(&fixture.state.project_dir, &fixture.state.pool)
            .await
            .unwrap(),
    );
    let user = crate::api::auth::AuthUser {
        id: fixture.uid,
        username: "preview-owner".into(),
        role: "user".into(),
    };
    let error = crate::api::post_documents::preview_page::render_page(
        &fixture.state,
        &user,
        sources,
        post.location,
        post.post_id,
        envelope,
        "<p>Lantern text</p>".into(),
        fixture
            .state
            .preview_slots
            .try_acquire(fixture.uid)
            .unwrap(),
    )
    .await
    .unwrap_err();
    let _available = [(); 2].map(|()| {
        fixture
            .state
            .preview_slots
            .try_acquire(fixture.uid)
            .unwrap()
    });
    let detail = format!("{error:#}");
    assert!(
        detail.contains("no_such_variable"),
        "template error cause missing: {detail}"
    );
}
