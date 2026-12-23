//! Published pages and previews link each file at the storage that holds it.

use super::*;
use crate::api::rbac_http_test::{get_request, grant_space_role, post_request, seed_space};
use sakka_content::content::source_envelope::{DocumentDraft, SourceEnvelope};
use sakka_db::media::MediaRow;
use sakka_db::post_documents::{CreateDocumentRequest, PostDocumentState, SaveMode};

mod encoded_videos;

const CDN: &str = "https://cdn.example/files";
const S3_DEFAULT: &str = "
[media]
default_upload_backend = 'cold'
[media.backends.local]
type = 'local'
[media.backends.cold]
type = 's3'
public_url = 'https://cdn.example/files'
";

/// A site that uploads to the S3 storage `cold`, with a public space `news`
/// and a private space `vault`.
struct Site {
    _project: tempfile::TempDir,
    state: Arc<AppState>,
    router: axum::Router,
    author: i64,
    session: String,
}

impl Site {
    async fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        let mut state = make_state(project.path()).await;
        let config = save_config(project.path(), S3_DEFAULT);
        start_storage(Arc::get_mut(&mut state).unwrap(), &config);
        crate::commands::restore_default_theme(project.path()).unwrap();
        let (author, session) =
            create_test_user(&state.pool, "page-author", sakka_db::users::Role::User).await;
        for (space, visibility) in [("news", "public"), ("vault", "private")] {
            seed_space(&state.pool, project.path(), space, visibility).await;
            grant_space_role(&state.pool, author, space, "author").await;
        }
        sakka_db::categories::insert(
            &state.pool,
            &sakka_db::categories::CategoryRow {
                space: "news".into(),
                slug: "general".into(),
                name: "General".into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await
        .unwrap();
        sakka_db::settings::set(
            &state.pool,
            sakka_db::settings::MEDIA_UPLOAD_FREE_SPACE_FLOOR_BYTES,
            "0",
        )
        .await
        .unwrap();
        let router = crate::api::router(state.clone());
        Self {
            _project: project,
            state,
            router,
            author,
            session,
        }
    }

    async fn add_file(&self, filename: &str, backend: &str, is_private: bool) {
        let row = MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: format!("sha-{filename}"),
            uploaded_at: 1,
            uploaded_by: Some(self.author),
            backend: backend.into(),
            is_private,
            probe_json: None,
        };
        sakka_db::media::upsert(&self.state.pool, &row)
            .await
            .unwrap();
    }

    async fn upload(&self, space: &str, filename: &str) {
        let body = format!(
            "{}{}--{BOUNDARY}--\r\n",
            text_part("space", space),
            file_part(filename)
        );
        let response = self
            .router
            .clone()
            .oneshot(request(&self.session, Body::from(body)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// Give the space `news` the storage `cold`.
    async fn use_s3_for_news(&self) {
        sqlx::query("UPDATE spaces SET backend_name = 'cold' WHERE slug = 'news'")
            .execute(&self.state.pool)
            .await
            .unwrap();
    }

    /// Publish a post and return it with its built page.
    async fn publish(&self, body: &str) -> (PostDocumentState, String) {
        let pool = &self.state.pool;
        let actor = sakka_db::test_support::writer(pool, self.author).await;
        let post = sakka_db::post_documents::create_document(
            pool,
            actor.grant(),
            CreateDocumentRequest {
                mode: SaveMode::default(),
                space: "news".into(),
                category: "general".into(),
                slug: Some("entry".into()),
                title_slug: None,
                request_id: uuid::Uuid::new_v4().to_string(),
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                document: document(body),
            },
        )
        .await
        .unwrap();
        sakka_db::publications::posts::enqueue_post(
            pool,
            actor.grant(),
            &post.post_id,
            &post.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
        self.state.build_queue.build().await.unwrap();
        let page = crate::publication::serve(
            self.state.output_dir.clone(),
            get_request("/blogs/news/general/entry/", None),
        )
        .await;
        (post, text(page).await)
    }

    /// The document preview and the page preview of `body`.
    async fn previews(&self, post: &PostDocumentState, body: &str) -> [String; 2] {
        let response = self
            .router
            .clone()
            .oneshot(post_request(
                &format!("/post-documents/{}/preview", post.post_id),
                Some(&self.session),
                serde_json::json!({
                    "document": document(body),
                    "localRevision": 1,
                    "dependencyKey": "",
                    "page": true,
                }),
            ))
            .await
            .unwrap();
        let preview: serde_json::Value = serde_json::from_str(&text(response).await).unwrap();
        let url = preview["pageUrl"].as_str().expect("a page preview");
        let page = self
            .router
            .clone()
            .oneshot(get_request(url.strip_prefix("/api").unwrap(), None))
            .await
            .unwrap();
        [
            preview["html"].as_str().unwrap().to_owned(),
            text(page).await,
        ]
    }
}

fn document(body: &str) -> DocumentDraft {
    let raw = "---\ntitle = \"Entry\"\ndate = \"2026-10-27\"\n---\nText\n".to_owned();
    let mut draft = SourceEnvelope::parse(raw).unwrap().draft();
    draft.body = format!("#import \"sakka.typ\": media\n{body}");
    draft
}

async fn text(response: axum::response::Response) -> String {
    let (status, text) = answer(response).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    text
}

async fn answer(response: axum::response::Response) -> (StatusCode, String) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn a_file_uploaded_to_s3_has_its_s3_address_in_pages_and_previews() {
    let site = Site::new().await;
    site.upload("news", "guide.pdf").await;
    let row = sakka_db::media::find(&site.state.pool, "news/guide.pdf")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "cold");

    let body = "#media(\"news/guide.pdf\")";
    let (post, page) = site.publish(body).await;
    let address = format!("src=\"{CDN}/news/guide.pdf\"");
    assert!(page.contains(&address), "{page}");
    for preview in site.previews(&post, body).await {
        assert!(preview.contains(&address), "{preview}");
    }
}

#[tokio::test]
async fn a_local_file_in_a_space_set_to_s3_has_its_local_address() {
    let site = Site::new().await;
    site.use_s3_for_news().await;
    site.add_file("news/disk.png", "local", false).await;

    let body = "#media(\"news/disk.png\")";
    let (post, page) = site.publish(body).await;
    let address = "src=\"/media/news/disk.png\"";
    assert!(page.contains(address), "{page}");
    for preview in site.previews(&post, body).await {
        assert!(preview.contains(address), "{preview}");
    }
}

#[tokio::test]
async fn files_a_visitor_cannot_read_never_get_an_s3_address() {
    let site = Site::new().await;
    site.use_s3_for_news().await;
    site.add_file("news/secret.png", "cold", true).await;
    site.add_file("vault/plan.png", "cold", false).await;

    let body = "#media(\"news/secret.png\")\n\n#media(\"vault/plan.png\")";
    let (post, page) = site.publish(body).await;
    let [document, preview] = site.previews(&post, body).await;
    for html in [page, document, preview] {
        for name in ["news/secret.png", "vault/plan.png"] {
            assert!(html.contains(&format!("src=\"/media/{name}\"")), "{html}");
            assert!(!html.contains(&format!("{CDN}/{name}")), "{html}");
        }
    }
}

#[tokio::test]
async fn names_without_a_row_full_addresses_and_text_stay_as_written() {
    let site = Site::new().await;
    site.add_file("news/a.png", "cold", false).await;

    let body = "#media(\"news/missing.png\")\n\n\
                #media(\"https://other.example/media/news/a.png\")\n\n\
                `see /media/news/a.png here`\n\n#media(\"news/a.png\")";
    let (_, page) = site.publish(body).await;
    for expected in [
        "src=\"/media/news/missing.png\"",
        "src=\"https://other.example/media/news/a.png\"",
        "see /media/news/a.png here",
        "src=\"https://cdn.example/files/news/a.png\"",
    ] {
        assert!(page.contains(expected), "{expected}: {page}");
    }
}

/// The answers of the three preview routes to a page with a private S3 file.
async fn preview_answers(site: &Site, post: &PostDocumentState) -> Vec<(StatusCode, String)> {
    let body = "#media(\"news/secret.png\")";
    let mut answers = Vec::new();
    for (path, request) in [
        (
            "/preview".to_owned(),
            serde_json::json!({ "body": format!("#import \"sakka.typ\": media\n{body}") }),
        ),
        (
            "/preview/html".to_owned(),
            serde_json::json!({ "html": format!("<img src=\"{CDN}/news/secret.png\">") }),
        ),
        (
            format!("/post-documents/{}/preview", post.post_id),
            serde_json::json!({
                "document": document(body),
                "localRevision": 1,
                "dependencyKey": "",
            }),
        ),
    ] {
        let response = site
            .router
            .clone()
            .oneshot(post_request(&path, Some(&site.session), request))
            .await
            .unwrap();
        answers.push(answer(response).await);
    }
    answers
}

#[tokio::test]
async fn a_preview_fails_when_its_files_cannot_be_looked_up() {
    let site = Site::new().await;
    site.use_s3_for_news().await;
    site.add_file("news/secret.png", "cold", true).await;
    let (post, _) = site.publish("Text").await;
    for (status, answer) in preview_answers(&site, &post).await {
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert!(!answer.contains(&format!("{CDN}/")), "{answer}");
    }

    sqlx::query("ALTER TABLE media_metadata RENAME TO media_metadata_unavailable")
        .execute(&site.state.pool)
        .await
        .unwrap();
    for (status, answer) in preview_answers(&site, &post).await {
        assert!(status.is_server_error(), "{status}: {answer}");
        assert!(!answer.contains("secret.png"), "{answer}");
    }
}

#[tokio::test]
async fn a_preview_fails_when_the_configuration_cannot_be_read() {
    let site = Site::new().await;
    site.add_file("news/secret.png", "cold", true).await;
    let (post, _) = site.publish("Text").await;
    std::fs::write(site.state.project_dir.join("sakka.toml"), "title = ").unwrap();
    for (status, answer) in preview_answers(&site, &post).await {
        assert!(!status.is_success(), "{answer}");
        assert!(!answer.contains("secret.png"), "{answer}");
    }
}

#[tokio::test]
async fn a_preview_with_too_many_files_is_refused() {
    let site = Site::new().await;
    let limit = crate::media_read::MAX_PREVIEW_FILES;
    for (count, expected) in [
        (limit, StatusCode::OK),
        (limit + 1, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let html: String = (0..count)
            .map(|index| format!("<img src=\"{CDN}/{index}.png\">"))
            .collect();
        let response = site
            .router
            .clone()
            .oneshot(post_request(
                "/preview/html",
                Some(&site.session),
                serde_json::json!({ "html": html }),
            ))
            .await
            .unwrap();
        let (status, text) = answer(response).await;
        assert_eq!(status, expected);
        assert!(!text.contains(CDN));
    }
}
