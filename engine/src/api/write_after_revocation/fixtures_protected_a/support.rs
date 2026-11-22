//! Setup helpers shared by the protected-route fixtures.
//!
//! A fixture's request builder is synchronous and only sees the world, so a
//! setup step that creates an object with a server-chosen id records that id
//! here, keyed by the world's project directory, and the builder reads it
//! back. Setup requests go through the real router as a seeded account and
//! panic unless they answer 2xx.

use crate::api::write_after_revocation::world::{Actor, World};
use axum::body::Body;
use axum::http::{Method, Request, header};
use http_body_util::BodyExt;
use sakka_content::content::source_envelope::SourceEnvelope;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{LazyLock, Mutex, PoisonError};
use tower::ServiceExt;

pub(super) type SetupFuture<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

static RECORDED: LazyLock<Mutex<HashMap<(PathBuf, &'static str), String>>> =
    LazyLock::new(Mutex::default);

/// Record `value` under `name` for this world.
pub(super) fn record(world: &World, name: &'static str, value: impl Into<String>) {
    RECORDED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((world.state.project_dir.clone(), name), value.into());
}

/// The value a setup step recorded under `name` for this world.
pub(super) fn recalled(world: &World, name: &'static str) -> String {
    RECORDED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&(world.state.project_dir.clone(), name))
        .cloned()
        .unwrap_or_else(|| panic!("setup recorded no {name}"))
}

pub(super) fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A post source with TOML front matter, as the editor saves it.
pub(super) fn raw_post(title: &str, body: &str) -> String {
    format!("---\ntitle = \"{title}\"\ndate = \"2026-10-27\"\n---\n{body}\n")
}

/// The editor's JSON draft for `raw_post(title, body)`.
pub(super) fn document(title: &str, body: &str) -> Value {
    serde_json::to_value(
        SourceEnvelope::parse(raw_post(title, body))
            .expect("synthetic source")
            .draft(),
    )
    .expect("draft JSON")
}

/// Send one request as `actor`; panic unless it answers 2xx. Returns the
/// JSON body, or `Value::Null` for an empty or non-JSON body.
pub(super) async fn call(
    world: &World,
    actor: Actor,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let builder = Request::builder().method(method.clone()).uri(uri).header(
        header::COOKIE,
        format!("sakka_session={}", world.account(actor).session),
    );
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("setup request");
    send(world, request, &format!("{method} {uri}")).await
}

/// Send a raw-bodied request as `actor`; panic unless it answers 2xx.
pub(super) async fn call_raw(
    world: &World,
    actor: Actor,
    method: Method,
    uri: &str,
    content_type: &str,
    bytes: Vec<u8>,
) -> Value {
    let request = Request::builder()
        .method(method.clone())
        .uri(uri)
        .header(
            header::COOKIE,
            format!("sakka_session={}", world.account(actor).session),
        )
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(bytes))
        .expect("setup request");
    send(world, request, &format!("{method} {uri}")).await
}

async fn send(world: &World, request: Request<Body>, what: &str) -> Value {
    let response = world
        .app
        .clone()
        .oneshot(request)
        .await
        .expect("router");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .map(|body| body.to_bytes())
        .unwrap_or_default();
    assert!(
        status.is_success(),
        "setup {what} returned {status}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// Run the build queue until every queued publication is applied.
pub(super) async fn build(world: &World) {
    world
        .state
        .build_queue
        .build()
        .await
        .expect("setup build");
}

/// Create a post document in `space` as `actor` and record its id as `post`.
pub(super) async fn create_document(world: &World, actor: Actor, space: &str, slug: &str) {
    let created = call(
        world,
        actor,
        Method::POST,
        &format!("/spaces/{space}/post-documents"),
        Some(json!({
            "requestId": request_id(),
            "draftSessionId": request_id(),
            "category": "general",
            "slug": slug,
            "document": document("Synthetic", "First text"),
        })),
    )
    .await;
    let post = created["postId"].as_str().expect("created postId");
    record(world, "post", post);
}

/// A multipart body with one small PDF file and, when given, the `space`
/// field.
pub(super) fn pdf_upload(boundary: &str, space: Option<&str>, filename: &str) -> Vec<u8> {
    let mut body = String::new();
    if let Some(space) = space {
        body.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"space\"\r\n\r\n{space}\r\n"
        ));
    }
    body.push_str(&format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: application/pdf\r\n\r\n%PDF-1.4 synthetic\r\n--{boundary}--\r\n"
    ));
    body.into_bytes()
}
