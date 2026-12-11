//! Post addresses the site build refuses must be refused when they are written.
//! The build loads every active content reference and stops at the first slug
//! it rejects, so one accepted long slug broke every later build and preview.
use super::{create_post_in_db, create_post_on_disk};
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::{
    config::SiteConfig,
    content::{graph::ContentGraph, source_envelope::SourceEnvelope},
    navigation::identity::OwnedSnapshots,
};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

/// Longer than the 96 bytes the build accepts.
const LONG_SLUG_LEN: usize = 135;

struct Author {
    state: Arc<AppState>,
    id: i64,
    token: String,
}

async fn author(tmp: &TempDir) -> Author {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (id, token) = create_test_user(&state.pool, "author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, id, "news", "author").await;
    Author { state, id, token }
}

impl Author {
    async fn send(&self, method: &str, uri: &str, body: serde_json::Value) -> (StatusCode, String) {
        let response = crate::api::router(self.state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", self.token))
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The content step every build and page preview runs: load the site,
    /// then every active reference from the database.
    async fn load_site(&self) -> anyhow::Result<()> {
        let references = sakka_db::space_exports::references(&self.state.pool).await?;
        let config = SiteConfig::load(&self.state.project_dir)?;
        let mut graph =
            ContentGraph::load(&self.state.project_dir.join("content"), config, false, None)?;
        graph.set_owned_snapshots(OwnedSnapshots {
            portals: vec![],
            pages: vec![],
            navigation: vec![],
            references,
        })
    }

    async fn create_record(&self, slug: &str) -> (StatusCode, String) {
        let document =
            SourceEnvelope::parse("---\ntitle='Entry'\ndate='2026-11-13'\n---\nBody".into())
                .unwrap()
                .draft();
        self.send(
            "POST",
            "/spaces/news/post-documents",
            serde_json::json!({
                "requestId": uuid::Uuid::new_v4().to_string(),
                "draftSessionId": uuid::Uuid::new_v4().to_string(),
                "category": "general",
                "slug": slug,
                "document": document,
            }),
        )
        .await
    }
}

#[tokio::test]
async fn legacy_create_refuses_a_slug_the_build_rejects() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (status, body) = author
        .send(
            "POST",
            "/spaces/news/general/posts",
            serde_json::json!({
                "title": "Entry",
                "slug": "a".repeat(LONG_SLUG_LEN),
                "body": "Body",
            }),
        )
        .await;
    author
        .load_site()
        .await
        .expect("the site still loads after the write");
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("96"), "the error names the limit: {body}");
}

#[tokio::test]
async fn legacy_rename_refuses_a_slug_the_build_rejects() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (status, body) = author
        .send(
            "POST",
            "/spaces/news/general/posts",
            serde_json::json!({"title": "Entry", "slug": "entry", "body": "Body"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = author
        .send(
            "PUT",
            "/spaces/news/general/posts/entry",
            serde_json::json!({"slug": "a".repeat(LONG_SLUG_LEN)}),
        )
        .await;
    author
        .load_site()
        .await
        .expect("the site still loads after the write");
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("96"), "the error names the limit: {body}");
}

#[tokio::test]
async fn legacy_edit_keeps_a_slug_that_predates_the_limit() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let slug = "a".repeat(LONG_SLUG_LEN);
    create_post_on_disk(tmp.path(), "news", "general", &slug);
    create_post_in_db(&author.state.pool, "news", "general", &slug, author.id).await;
    let (status, body) = author
        .send(
            "PUT",
            &format!("/spaces/news/general/posts/{slug}"),
            serde_json::json!({"title": "Edited"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn record_create_refuses_slugs_the_build_rejects() {
    for (slug, reason) in [
        ("a".repeat(LONG_SLUG_LEN), "96"),
        ("v1.0".to_owned(), "letters"),
    ] {
        let tmp = TempDir::new().unwrap();
        let author = author(&tmp).await;
        let (status, body) = author.create_record(&slug).await;
        author
            .load_site()
            .await
            .expect("the site still loads after the write");
        assert_eq!(status, StatusCode::BAD_REQUEST, "{slug}: {body}");
        assert!(
            body.contains(reason),
            "{slug}: the error names the rule: {body}"
        );
    }
}

#[tokio::test]
async fn record_move_refuses_a_slug_the_build_rejects() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let (status, body) = author.create_record("entry").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let created: serde_json::Value = serde_json::from_str(&body).unwrap();
    let (status, body) = author
        .send(
            "PUT",
            &format!(
                "/post-documents/{}/location",
                created["postId"].as_str().unwrap()
            ),
            serde_json::json!({
                "expectedRevision": created["draftRevision"],
                "category": "general",
                "slug": "a".repeat(LONG_SLUG_LEN),
            }),
        )
        .await;
    author
        .load_site()
        .await
        .expect("the site still loads after the write");
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("96"), "the error names the limit: {body}");
}
