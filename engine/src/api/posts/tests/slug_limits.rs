//! Post addresses the site build refuses must be refused when they are written,
//! slugs made from long titles and names are cut to fit, and content stored
//! before these checks is left out of the build instead of stopping it. One
//! accepted long slug used to break every later build and preview.
use super::{create_post_in_db, create_post_on_disk};
use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::log_capture::LogCapture;
use crate::serve::AppState;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sakka_content::{
    config::SiteConfig,
    content::{graph::ContentGraph, source_envelope::SourceEnvelope},
    identifier::InvalidAddress,
    navigation::identity::OwnedSnapshots,
};
use std::sync::Arc;
use tempfile::TempDir;
use tower::ServiceExt;

/// Longer than the 96 bytes the build accepts.
pub(super) const LONG_SLUG_LEN: usize = 135;

/// A title whose slug runs past the limit: sixteen five-letter words take 95
/// bytes, then `last`.
fn long_title(last: &str) -> String {
    format!("{} {last}", ["words"; 16].join(" "))
}

/// The slug every [`long_title`] is cut to.
fn cut_title_slug() -> String {
    ["words"; 16].join("-")
}

pub(super) fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|_| panic!("not JSON: {body}"))
}

pub(super) struct Author {
    pub(super) state: Arc<AppState>,
    pub(super) id: i64,
    pub(super) token: String,
}

pub(super) async fn author(tmp: &TempDir) -> Author {
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (id, token) = create_test_user(&state.pool, "author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, id, "news", "author").await;
    Author { state, id, token }
}

impl Author {
    pub(super) async fn send(
        &self,
        method: &str,
        uri: &str,
        body: serde_json::Value,
    ) -> (StatusCode, String) {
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

    /// A site admin who is also space admin of `news`, for space and
    /// category writes.
    pub(super) async fn admin(&self) -> Author {
        let (id, token) =
            create_test_user(&self.state.pool, "admin", sakka_db::users::Role::Admin).await;
        grant_space_role(&self.state.pool, id, "news", "space-admin").await;
        Author {
            state: self.state.clone(),
            id,
            token,
        }
    }

    /// The content step every build and page preview runs: load the site,
    /// then every active reference from the database.
    pub(super) async fn load_graph(&self) -> anyhow::Result<ContentGraph> {
        let references = sakka_db::space_exports::references(&self.state.pool).await?;
        let config = SiteConfig::load(&self.state.project_dir)?;
        let mut graph =
            ContentGraph::load(&self.state.project_dir.join("content"), config, false, None)?;
        graph.set_owned_snapshots(OwnedSnapshots {
            portals: vec![],
            pages: vec![],
            navigation: vec![],
            references,
        })?;
        Ok(graph)
    }

    /// [`Self::load_graph`], failing when a stored address breaks the rule
    /// the build checks: such content would be left out of the site.
    async fn load_site(&self) -> anyhow::Result<()> {
        let references = sakka_db::space_exports::references(&self.state.pool).await?;
        if let Some(stored) = references.iter().find(|r| !r.names_are_identifiers()) {
            anyhow::bail!("Invalid reference slug: {}", stored.slug);
        }
        self.load_graph().await.map(drop)
    }

    pub(super) async fn create_record(&self, slug: &str) -> (StatusCode, String) {
        self.create_record_titled("Entry", Some(slug)).await
    }

    pub(super) async fn create_record_titled(
        &self,
        title: &str,
        slug: Option<&str>,
    ) -> (StatusCode, String) {
        let document = SourceEnvelope::parse(format!(
            "---\ntitle='{title}'\ndate='2026-11-13'\n---\nBody"
        ))
        .unwrap()
        .draft();
        let mut request = serde_json::json!({
            "requestId": uuid::Uuid::new_v4().to_string(),
            "draftSessionId": uuid::Uuid::new_v4().to_string(),
            "category": "general",
            "document": document,
        });
        if let Some(slug) = slug {
            request["slug"] = slug.into();
        }
        self.send("POST", "/spaces/news/post-documents", request)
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

#[tokio::test]
async fn legacy_create_cuts_a_slug_made_from_a_long_title() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    for (title, slug) in [
        (long_title("first"), cut_title_slug()),
        // No hyphen inside the limit: cut at the limit.
        (format!("{} b", "a".repeat(120)), "a".repeat(96)),
    ] {
        let (status, body) = author
            .send(
                "POST",
                "/spaces/news/general/posts",
                serde_json::json!({"title": title, "body": "Body"}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{title}: {body}");
        assert_eq!(json(&body)["slug"], slug.as_str(), "{title}");
    }
    author.load_site().await.expect("the site loads");
}

#[tokio::test]
async fn legacy_titles_cut_to_one_slug_conflict() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let mut statuses = Vec::new();
    for last in ["first", "second"] {
        let (status, body) = author
            .send(
                "POST",
                "/spaces/news/general/posts",
                serde_json::json!({"title": long_title(last), "body": "Body"}),
            )
            .await;
        statuses.push((status, body));
    }
    assert_eq!(statuses[0].0, StatusCode::OK, "{}", statuses[0].1);
    assert_eq!(statuses[1].0, StatusCode::CONFLICT, "{}", statuses[1].1);
}

#[tokio::test]
async fn space_and_category_names_cut_to_one_slug_conflict() {
    let tmp = TempDir::new().unwrap();
    let admin = author(&tmp).await.admin().await;
    for uri in ["/spaces", "/spaces/news/categories"] {
        let (status, body) = admin
            .send(
                "POST",
                uri,
                serde_json::json!({"name": long_title("first")}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        assert_eq!(json(&body)["slug"], cut_title_slug().as_str(), "{uri}");
        let (status, body) = admin
            .send(
                "POST",
                uri,
                serde_json::json!({"name": long_title("second")}),
            )
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{uri}: {body}");
    }
    admin.load_site().await.expect("the site loads");
}

#[tokio::test]
async fn record_titles_cut_to_one_slug_are_numbered() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    let mut slugs = Vec::new();
    for last in ["first", "second"] {
        let (status, body) = author.create_record_titled(&long_title(last), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        slugs.push(json(&body)["location"]["slug"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        slugs,
        [cut_title_slug(), format!("{}-2", ["words"; 15].join("-"))]
    );
    author.load_site().await.expect("the site loads");
}

#[tokio::test]
async fn a_stored_post_the_build_rejects_is_left_out_and_logged() {
    let tmp = TempDir::new().unwrap();
    let author = author(&tmp).await;
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let long = "a".repeat(LONG_SLUG_LEN);
    let other = "b".repeat(LONG_SLUG_LEN);
    for slug in ["kept", long.as_str(), other.as_str()] {
        create_post_on_disk(tmp.path(), "news", "general", slug);
        create_post_in_db(&author.state.pool, "news", "general", slug, author.id).await;
    }
    let address = format!("news/general/{long}");
    let other_address = format!("news/general/{other}");

    let logs = LogCapture::start();
    let report = author
        .state
        .build_queue
        .build()
        .await
        .expect("the site builds");
    let logs = logs.text();
    let reason = "slug must be at most 96 characters";
    assert_eq!(
        report.invalid_addresses,
        [
            InvalidAddress {
                address: address.clone(),
                reason: reason.into(),
            },
            InvalidAddress {
                address: other_address.clone(),
                reason: reason.into(),
            },
        ]
    );
    let warnings: Vec<&str> = logs
        .lines()
        .filter(|l| l.contains("WARN") && l.contains("left out"))
        .collect();
    assert_eq!(
        warnings.len(),
        1,
        "the build logs one line for what it left out: {logs}"
    );
    assert!(
        warnings[0].contains(&address) && warnings[0].contains(&other_address),
        "{logs}"
    );

    let site = crate::publication::Snapshot::open(&tmp.path().join("public")).unwrap();
    let files: Vec<String> = walkdir::WalkDir::new(site.path())
        .into_iter()
        .map(|entry| entry.unwrap().path().to_string_lossy().replace('\\', "/"))
        .collect();
    assert!(
        files
            .iter()
            .any(|file| file.ends_with("/general/kept/index.html")),
        "the other post is published: {files:?}"
    );
    assert!(
        !files.iter().any(|file| file.contains(&long)),
        "the left-out post has no page: {files:?}"
    );
    for file in files
        .iter()
        .filter(|f| f.ends_with(".xml") || f.ends_with(".json"))
    {
        let text = std::fs::read_to_string(file).unwrap();
        assert!(!text.contains(&long), "{file} lists the left-out post");
    }

    // Page and post previews run the same content step.
    let graph = author.load_graph().await.expect("previews load");
    assert_eq!(graph.invalid_addresses().len(), 2);
}
