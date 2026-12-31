//! A seeded instance over `crate::api::router` with one public blog space and
//! three accounts: a site admin without operator rights, an operator and an
//! author of the space. Requests carry a localhost origin, where
//! the network policy admits every session, so each answer comes from the
//! route's own checks.
//!
//! The project holds the scaffold's default theme, so `POST /build` can build
//! the site and the tests can read the served generation.

use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use sakka_db::users::Role;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tower::ServiceExt;

/// The public blog space every account works in.
pub(super) const SPACE: &str = "oe-public";
/// The category posts are created in.
pub(super) const CATEGORY: &str = "general";

/// Who sends a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Actor {
    /// A site admin who is not an operator.
    SiteAdmin,
    /// A site admin with operator rights; runs builds.
    Operator,
    /// An author in [`SPACE`].
    Author,
}

/// A response: status and the whole body.
#[derive(Debug)]
pub(super) struct Reply {
    pub(super) status: StatusCode,
    pub(super) body: Bytes,
}

impl Reply {
    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    pub(super) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub(super) struct Site {
    _directory: TempDir,
    pub(super) state: Arc<AppState>,
    app: Router,
    site_admin: String,
    operator: String,
    author: String,
}

impl Site {
    pub(super) async fn build() -> Self {
        let directory = TempDir::new().expect("project directory");
        crate::commands::restore_default_theme(directory.path()).expect("default theme");
        let state = make_state(directory.path()).await;
        let (_, site_admin) = create_test_user(&state.pool, "oe-site-admin", Role::Admin).await;
        let (operator_id, operator) =
            create_test_user(&state.pool, "oe-operator", Role::Admin).await;
        sakka_db::operators::grant(&state.pool, operator_id)
            .await
            .expect("operator grant");
        let (author_id, author) = create_test_user(&state.pool, "oe-author", Role::User).await;
        seed_space(&state.pool, &state.project_dir, SPACE, "public").await;
        sakka_db::categories::insert(
            &state.pool,
            &sakka_db::categories::CategoryRow {
                space: SPACE.into(),
                slug: CATEGORY.into(),
                name: CATEGORY.into(),
                description: None,
                icon: None,
                color: None,
                sort_order: 0,
            },
        )
        .await
        .expect("category");
        grant_space_role(&state.pool, author_id, SPACE, "author").await;
        let app = crate::api::router(state.clone());
        Self {
            _directory: directory,
            state,
            app,
            site_admin,
            operator,
            author,
        }
    }

    fn session(&self, actor: Actor) -> &str {
        match actor {
            Actor::SiteAdmin => &self.site_admin,
            Actor::Operator => &self.operator,
            Actor::Author => &self.author,
        }
    }

    /// A request from `actor` with a localhost origin.
    pub(super) fn request(
        &self,
        actor: Actor,
        method: Method,
        uri: &str,
        content_type: &str,
        body: Body,
    ) -> Request<Body> {
        let local = std::net::IpAddr::from([127, 0, 0, 1]);
        Request::builder()
            .method(method)
            .uri(uri)
            .extension(crate::api::ClientIp(Some(local.to_string())))
            .extension(sakka_db::admission::Origin::network(local, local))
            .header(
                header::COOKIE,
                format!("sakka_session={}", self.session(actor)),
            )
            .header(header::CONTENT_TYPE, content_type)
            .body(body)
            .expect("request")
    }

    pub(super) async fn send(&self, request: Request<Body>) -> Reply {
        let response = self.app.clone().oneshot(request).await.expect("router");
        let status = response.status();
        let body = tokio::time::timeout(
            sakka_db::test_support::HANG_LIMIT,
            response.into_body().collect(),
        )
        .await
        .expect("response body in time")
        .map(|collected| collected.to_bytes())
        .unwrap_or_default();
        Reply { status, body }
    }

    /// Sends `body` as JSON, or no body, as `actor`.
    pub(super) async fn call(
        &self,
        actor: Actor,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Reply {
        let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
        self.send(self.request(actor, method, uri, "application/json", body))
            .await
    }

    /// A call that must succeed; returns its JSON body.
    pub(super) async fn seed(&self, actor: Actor, method: Method, uri: &str, body: Value) -> Value {
        let reply = self.call(actor, method.clone(), uri, Some(body)).await;
        assert!(
            reply.status.is_success(),
            "{method} {uri} answered {}: {}",
            reply.status,
            reply.text()
        );
        reply.json()
    }

    /// Polls a status route as `actor` until its operation has finished, and
    /// requires it to have succeeded.
    pub(super) async fn wait_until_done(&self, actor: Actor, uri: &str) -> Value {
        for _ in 0..600 {
            let reply = self.call(actor, Method::GET, uri, None).await;
            let status = reply.json()["status"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if matches!(status.as_str(), "succeeded" | "failed" | "interrupted") {
                assert_eq!(status, "succeeded", "{uri}: {}", reply.text());
                return reply.json();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{uri} did not finish in time");
    }

    /// Runs the site build through `POST /build` as the operator and waits
    /// for it.
    pub(super) async fn build_site(&self) {
        let operation = self
            .seed(Actor::Operator, Method::POST, "/build", json!({}))
            .await;
        let id = operation["id"].as_str().expect("build id").to_owned();
        self.wait_until_done(Actor::Operator, &format!("/build/{id}"))
            .await;
    }

    /// The generation the server currently serves.
    pub(super) fn served_generation(&self) -> PathBuf {
        let publication = self.state.output_dir.join(".sakka-public");
        let pointer: Value = serde_json::from_slice(
            &std::fs::read(publication.join("current.json")).expect("current generation pointer"),
        )
        .expect("generation pointer JSON");
        publication
            .join("generations")
            .join(pointer["current"].as_str().expect("current generation"))
    }
}

/// Build a site whose only post has `body`, with `encoded` naming the
/// uploaded videos that have an H.264 encode and whether they have an AV1 one.
/// Returns the post's page.
pub(super) fn built_post(body: &str, encoded: &HashMap<String, bool>) -> String {
    let project = TempDir::new().expect("project directory");
    std::fs::write(
        project.path().join("sakka.toml"),
        "title = \"Post\"\nbase_url = \"https://example.test\"\n",
    )
    .expect("sakka.toml");
    crate::commands::restore_default_theme(project.path()).expect("default theme");
    let category = project.path().join("content/blog/misc");
    std::fs::create_dir_all(&category).expect("category folder");
    std::fs::write(
        category.join("entry.typ"),
        format!(
            "---\ntitle = \"Entry\"\ndate = \"2026-01-01\"\nvisibility = \"public\"\n---\n{body}"
        ),
    )
    .expect("post source");
    let output = project.path().join("public");
    crate::builder::build(
        project.path(),
        &output,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        None,
        encoded,
    )
    .expect("site build");
    let snapshot = crate::publication::Snapshot::open(&output).expect("published generation");
    std::fs::read_to_string(snapshot.path().join("blogs/blog/misc/entry/index.html"))
        .expect("post page")
}

/// The body of `POST /spaces/{space}/post-documents` for `document` at
/// `slug`.
pub(super) fn create_body(slug: &str, document: &Value) -> Value {
    json!({
        "requestId": uuid::Uuid::new_v4().to_string(),
        "draftSessionId": uuid::Uuid::new_v4().to_string(),
        "category": CATEGORY,
        "slug": slug,
        "document": document,
    })
}

/// Whether `status` is a refusal of the value itself: a bad request, a
/// missing file or an unprocessable document. A refusal for any other reason
/// (no session, no role, a stale revision) does not count.
pub(super) fn refuses_value(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY
    )
}
